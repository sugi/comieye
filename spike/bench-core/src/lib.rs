use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Instant,
};

use anyhow::{anyhow, Result};
use fast_image_resize::{images::Image, FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use zip::ZipArchive;
use zune_core::{colorspace::ColorSpace, options::DecoderOptions};

#[derive(Clone, Copy, PartialEq)]
pub enum Order {
    Rgba,
    Bgra,
}

pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

pub struct Book {
    path: PathBuf,
    pub names: Vec<String>,
}

pub struct Reader(ZipArchive<File>);

impl Book {
    pub fn open(path: &Path) -> Result<Self> {
        let zip = ZipArchive::new(File::open(path)?)?;
        let mut names: Vec<String> = zip
            .file_names()
            .filter(|n| {
                let n = n.to_lowercase();
                n.ends_with(".jpg") || n.ends_with(".jpeg") || n.ends_with(".png")
            })
            .map(String::from)
            .collect();
        names.sort();
        Ok(Self { path: path.into(), names })
    }

    pub fn reader(&self) -> Result<Reader> {
        Ok(Reader(ZipArchive::new(File::open(&self.path)?)?))
    }
}

impl Reader {
    pub fn bytes(&mut self, name: &str) -> Result<Vec<u8>> {
        let mut f = self.0.by_name(name)?;
        let mut v = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut v)?;
        Ok(v)
    }
}

fn decode(bytes: &[u8]) -> Result<(u32, u32, usize, Vec<u8>)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let mut d = png::Decoder::new(bytes);
        d.set_transformations(png::Transformations::normalize_to_color8());
        let mut r = d.read_info()?;
        let mut buf = vec![0; r.output_buffer_size()];
        let i = r.next_frame(&mut buf)?;
        buf.truncate(i.buffer_size());
        let (n, buf) = match i.color_type.samples() {
            2 => (1, buf.chunks_exact(2).map(|p| p[0]).collect()),
            4 => (3, buf.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect()),
            n => (n, buf),
        };
        return Ok((i.width, i.height, n, buf));
    }
    let mut d = zune_jpeg::JpegDecoder::new(bytes);
    d.decode_headers().map_err(|e| anyhow!("{e:?}"))?;
    let gray = d.get_input_colorspace() == Some(ColorSpace::Luma);
    let cs = if gray { ColorSpace::Luma } else { ColorSpace::RGB };
    d.set_options(DecoderOptions::default().jpeg_set_out_colorspace(cs));
    let px = d.decode().map_err(|e| anyhow!("{e:?}"))?;
    let i = d.info().ok_or_else(|| anyhow!("no info"))?;
    Ok((i.width as u32, i.height as u32, if gray { 1 } else { 3 }, px))
}

/// Stand-in for the brightness correction: one table lookup per sample.
fn lut() -> [u8; 256] {
    std::array::from_fn(|i| (((i as f32 - 20.0) / 215.0).clamp(0.0, 1.0).powf(0.95) * 255.0) as u8)
}

fn scaled(bytes: &[u8], max_w: u32, max_h: u32) -> Result<(u32, u32, usize, Vec<u8>)> {
    let (w, h, n, px) = decode(bytes)?;
    let s = (max_w as f64 / w as f64).min(max_h as f64 / h as f64).min(1.0);
    let (dw, dh) = (((w as f64 * s) as u32).max(1), ((h as f64 * s) as u32).max(1));
    let ty = if n == 1 { PixelType::U8 } else { PixelType::U8x3 };
    let mut out = if (dw, dh) == (w, h) {
        px
    } else {
        let src = Image::from_vec_u8(w, h, px, ty)?;
        let mut dst = Image::new(dw, dh, ty);
        Resizer::new().resize(
            &src,
            &mut dst,
            &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom)),
        )?;
        dst.into_vec()
    };
    let t = lut();
    out.iter_mut().for_each(|v| *v = t[*v as usize]);
    Ok((dw, dh, n, out))
}

pub fn render(bytes: &[u8], max_w: u32, max_h: u32, order: Order) -> Result<Frame> {
    let (w, h, n, px) = scaled(bytes, max_w, max_h)?;
    let mut data = vec![255u8; (w * h * 4) as usize];
    if n == 1 {
        for (o, v) in data.chunks_exact_mut(4).zip(&px) {
            o[..3].fill(*v);
        }
    } else {
        for (o, p) in data.chunks_exact_mut(4).zip(px.chunks_exact(3)) {
            let (a, c) = if order == Order::Bgra { (p[2], p[0]) } else { (p[0], p[2]) };
            o[..3].copy_from_slice(&[a, p[1], c]);
        }
    }
    Ok(Frame { w, h, data })
}

pub fn render_jpeg(bytes: &[u8], max_w: u32, max_h: u32) -> Result<Vec<u8>> {
    let (w, h, n, px) = scaled(bytes, max_w, max_h)?;
    let mut out = Vec::new();
    let ty = if n == 1 { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Rgb };
    jpeg_encoder::Encoder::new(&mut out, 90).encode(&px, w as u16, h as u16, ty)?;
    Ok(out)
}

#[derive(Default)]
struct State {
    pos: usize,
    busy: HashSet<usize>,
    ready: HashMap<usize, Arc<Frame>>,
}

/// Decodes a sliding window of pages ahead of the read position.
#[derive(Clone)]
pub struct Prefetch(Arc<(Mutex<State>, Condvar)>);

impl Prefetch {
    pub fn start(book: Arc<Book>, size: (u32, u32), order: Order, workers: usize, ahead: usize) -> Self {
        let shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        for _ in 0..workers {
            let (shared, book) = (shared.clone(), book.clone());
            std::thread::spawn(move || {
                let mut r = book.reader().unwrap();
                loop {
                    let page = {
                        let mut s = shared.0.lock().unwrap();
                        loop {
                            let end = (s.pos + ahead).min(book.names.len());
                            let next = (s.pos..end).find(|i| !s.busy.contains(i) && !s.ready.contains_key(i));
                            if let Some(i) = next {
                                s.busy.insert(i);
                                break i;
                            }
                            s = shared.1.wait(s).unwrap();
                        }
                    };
                    let f = r
                        .bytes(&book.names[page])
                        .and_then(|b| render(&b, size.0, size.1, order))
                        .unwrap_or_else(|e| panic!("page {page}: {e}"));
                    let mut s = shared.0.lock().unwrap();
                    s.busy.remove(&page);
                    s.ready.insert(page, Arc::new(f));
                }
            });
        }
        Self(shared)
    }

    pub fn get(&self, page: usize) -> Option<Arc<Frame>> {
        self.0 .0.lock().unwrap().ready.get(&page).cloned()
    }

    pub fn advance(&self, page: usize) {
        let mut s = self.0 .0.lock().unwrap();
        s.pos = page;
        s.ready.retain(|i, _| *i >= page);
        self.0 .1.notify_all();
    }
}

pub const WORKERS: usize = 8;
pub const AHEAD: usize = 24;

/// CPU seconds and peak-ish RSS (MB) for this process and all its descendants.
pub fn usage() -> (f64, f64) {
    let mut procs = HashMap::new();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
        let Ok(stat) = std::fs::read_to_string(e.path().join("stat")) else { continue };
        let Some((_, rest)) = stat.rsplit_once(") ") else { continue };
        let f: Vec<&str> = rest.split(' ').collect();
        let cpu = (f[11].parse::<f64>().unwrap_or(0.0) + f[12].parse::<f64>().unwrap_or(0.0)) / 100.0;
        // PSS, so that libraries shared by the WebKit processes are not counted twice.
        let pss = std::fs::read_to_string(e.path().join("smaps_rollup"))
            .ok()
            .and_then(|s| {
                s.lines().find(|l| l.starts_with("Pss:"))?.split_whitespace().nth(1)?.parse::<f64>().ok()
            })
            .unwrap_or(0.0);
        procs.insert(pid, (f[1].parse::<u32>().unwrap_or(0), cpu, pss / 1024.0));
    }
    let me = std::process::id();
    procs.keys().fold((0.0, 0.0), |acc, &p| {
        let mut q = p;
        while q != me {
            match procs.get(&q) {
                Some(&(parent, ..)) if parent > 1 => q = parent,
                _ => return acc,
            }
        }
        (acc.0 + procs[&p].1, acc.1 + procs[&p].2)
    })
}

/// Writes one JSON line. `shown[i]` is when page i was handed to the screen, `ticks` are all frame callbacks (ms).
pub fn report(name: &str, mode: &str, view: (u32, u32), renderer: &str, shown: &[f64], ticks: &[f64], cpu0: f64) {
    let (cpu, mem) = usage();
    let mut gaps: Vec<f64> = shown.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_by(f64::total_cmp);
    let mut dt: Vec<f64> = ticks.windows(2).map(|w| w[1] - w[0]).collect();
    dt.sort_by(f64::total_cmp);
    let q = |v: &[f64], p: f64| v.get(((v.len().max(1) - 1) as f64 * p) as usize).copied().unwrap_or(0.0);
    let total = shown.last().copied().unwrap_or(0.0) - shown.first().copied().unwrap_or(0.0);
    let r = |v: f64| (v * 10.0).round() / 10.0;
    let line = serde_json::json!({
        "app": name, "mode": mode, "view": format!("{}x{}", view.0, view.1), "renderer": renderer,
        "pages": shown.len(), "first_ms": r(shown.first().copied().unwrap_or(0.0)), "total_ms": r(total),
        "pages_per_s": r((shown.len().max(1) - 1) as f64 / total * 1000.0),
        "gap_p50": r(q(&gaps, 0.5)), "gap_p95": r(q(&gaps, 0.95)), "gap_max": r(q(&gaps, 1.0)),
        "frame_p50": r(q(&dt, 0.5)), "cpu_s": r(cpu - cpu0), "mem_mb": r(mem),
    })
    .to_string();
    println!("{line}");
    if let Ok(p) = std::env::var("BENCH_OUT") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{line}");
        }
    }
}

pub fn args() -> (Arc<Book>, String, Instant) {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 2 {
        eprintln!("usage: {} BOOK.zip [mode]", a[0]);
        std::process::exit(2);
    }
    let t0 = Instant::now();
    let book = Book::open(Path::new(&a[1])).expect("open book");
    (Arc::new(book), a.get(2).cloned().unwrap_or_default(), t0)
}
