//! Generated comic books for tests and benchmarks. The same input always gives the same bytes.

pub mod pdf;
pub mod rar;
pub mod sevenz;

use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};

use anyhow::Result;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub const CODE_CELLS: usize = 16;

#[derive(Clone, Copy)]
pub enum Format {
    Bmp,
    Jpeg,
    Png,
    WebpLossless,
    WebpLossy,
}

#[derive(Clone, Copy)]
pub struct Art {
    pub w: usize,
    pub h: usize,
    pub color: bool,
    pub paper: u8,
    pub ink: u8,
}

impl Art {
    pub const fn new(w: usize, h: usize) -> Self {
        Self { w, h, color: false, paper: 236, ink: 25 }
    }

    pub const fn color(self) -> Self {
        Self { color: true, ..self }
    }

    pub const fn tones(self, paper: u8, ink: u8) -> Self {
        Self { paper, ink, ..self }
    }
}

pub type Entry = (String, Vec<u8>);

/// The page number as black (true) and white cells: a start mark, 12 bits, a parity bit and an end mark.
/// The strip covers the full width and the top 1/40 of the page.
pub fn code(page: usize) -> [bool; CODE_CELLS] {
    let mut c = [false; CODE_CELLS];
    c[0] = true;
    c[15] = true;
    for b in 0..12 {
        c[2 + b] = page >> (11 - b) & 1 == 1;
    }
    c[14] = page.count_ones() % 2 == 1;
    c
}

fn random(seed: usize) -> impl FnMut() -> usize {
    let mut s = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(seed as u64 + 1);
    move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s as usize
    }
}

fn draw(page: usize, a: Art) -> Vec<u8> {
    let Art { w, h, paper, ink, .. } = a;
    let mut rnd = random(page);
    let mut g: Vec<u8> =
        (0..w * h).map(|_| paper.saturating_add((rnd() % 9) as u8).saturating_sub(4)).collect();
    let (cols, rows, gap, line) = (2, 3, w / 30, (w / 600).max(1));
    for r in 0..rows {
        for c in 0..cols {
            let (x0, y0) = (gap + c * (w - gap) / cols, gap * 2 + r * (h - gap * 2) / rows);
            let (x1, y1) = (c * (w - gap) / cols + (w - gap) / cols, y0 + (h - gap * 2) / rows - gap);
            let (tone, dot) = (3 + rnd() % 6, 1 + rnd() % 3);
            let e = line * 2;
            for y in y0..y1 {
                for x in x0..x1 {
                    let edge = x < x0 + e || x >= x1 - e || y < y0 + e || y >= y1 - e;
                    let screen =
                        (x + y) % (tone * 2) < dot + 1 && (x + tone * 2 * y - y) % (tone * 2) < dot + 1;
                    if edge || (y > (y0 + y1) / 2 && screen) {
                        g[y * w + x] = ink;
                    }
                }
            }
            for _ in 0..90 {
                let (mut x, mut y) = ((x0 + rnd() % (x1 - x0)) as f32, (y0 + rnd() % (y1 - y0)) as f32);
                let angle = (rnd() % 628) as f32 / 100.0;
                for _ in 0..rnd() % (w / 5) {
                    x += angle.cos();
                    y += angle.sin();
                    let (xi, yi) = (x as usize, y as usize);
                    if xi > x0 && xi + line < x1 && yi > y0 && yi + line < y1 {
                        for d in 0..line {
                            g[yi * w + xi + d] = ink;
                            g[(yi + d) * w + xi] = ink;
                        }
                    }
                }
            }
        }
    }
    let code = code(page);
    for y in 0..h / 40 {
        for x in 0..w {
            g[y * w + x] = if code[x * CODE_CELLS / w] { ink } else { paper };
        }
    }
    g
}

pub fn encode(px: &[u8], w: usize, h: usize, channels: usize, f: Format) -> Vec<u8> {
    let mut out = Vec::new();
    match f {
        Format::Bmp => {
            let ty =
                if channels == 1 { image::ExtendedColorType::L8 } else { image::ExtendedColorType::Rgb8 };
            image::codecs::bmp::BmpEncoder::new(&mut out).encode(px, w as u32, h as u32, ty).unwrap();
        }
        Format::Jpeg => {
            let ty = if channels == 1 { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Rgb };
            jpeg_encoder::Encoder::new(&mut out, 88).encode(px, w as u16, h as u16, ty).unwrap();
        }
        Format::Png => {
            let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
            e.set_color(if channels == 1 { png::ColorType::Grayscale } else { png::ColorType::Rgb });
            e.write_header().unwrap().write_image_data(px).unwrap();
        }
        Format::WebpLossless | Format::WebpLossy => {
            let rgb = if channels == 1 { px.iter().flat_map(|&v| [v; 3]).collect() } else { px.to_vec() };
            let e = webp::Encoder::from_rgb(&rgb, w as u32, h as u32);
            let quality = 85.0;
            out = if matches!(f, Format::WebpLossless) { e.encode_lossless() } else { e.encode(quality) }
                .to_vec();
        }
    }
    out
}

pub fn page(n: usize, a: Art, f: Format) -> Vec<u8> {
    let g = draw(n, a);
    if !a.color {
        return encode(&g, a.w, a.h, 1, f);
    }
    let rgb: Vec<u8> = g
        .iter()
        .enumerate()
        .flat_map(|(i, &v)| {
            let (x, y) = (i % a.w, i / a.w);
            if y < a.h / 40 { [v; 3] } else { [v, (v as usize * x / a.w) as u8, v / 2] }
        })
        .collect();
    encode(&rgb, a.w, a.h, 3, f)
}

/// Pages in parallel, in order.
pub fn pages(n: usize, make: impl Fn(usize) -> Entry + Sync) -> Vec<Entry> {
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get().min(16));
    let mut all: Vec<(usize, Entry)> = std::thread::scope(|s| {
        let make = &make;
        let hs: Vec<_> = (0..threads)
            .map(|t| s.spawn(move || (t..n).step_by(threads).map(|p| (p, make(p))).collect::<Vec<_>>()))
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

pub fn numbered(n: usize, a: Art, f: Format, ext: &str) -> Vec<Entry> {
    pages(n, |p| (format!("{:03}.{ext}", p + 1), page(p, a, f)))
}

/// Pages just large enough to be read, for tests of the library.
pub fn tiny_pages(count: usize, paper: u8) -> Vec<Entry> {
    numbered(count, Art::new(60, 88).tones(paper, 10), Format::Jpeg, "jpg")
}

pub fn zip(entries: &[Entry], deflate: bool) -> Vec<u8> {
    let method = if deflate { CompressionMethod::Deflated } else { CompressionMethod::Stored };
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        z.start_file(name.as_str(), SimpleFileOptions::default().compression_method(method)).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// Only marks the files as encrypted.
pub fn encrypted_zip(entries: &[Entry]) -> Vec<u8> {
    let mut out = zip(entries, false);
    // The flags are in the header of each file and in the list at the end.
    for (header, flags) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
        for at in (0..out.len()).filter(|&i| out[i..].starts_with(header)).collect::<Vec<_>>() {
            out[at + flags] |= 1;
        }
    }
    out
}

/// A PNG that is only a header, claiming the given size.
pub fn huge_png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Grayscale);
    drop(e.write_header().unwrap());
    out
}

/// Alternating black and white columns in the upper half and rows in the lower half, one pixel each.
pub fn pixel_pattern(w: usize, h: usize) -> Vec<u8> {
    let px: Vec<u8> = (0..w * h)
        .map(|i| if (if i / w < h / 2 { i % w } else { i / w }) % 2 == 0 { 0 } else { 255 })
        .collect();
    encode(&px, w, h, 1, Format::Png)
}

pub const SMALL: Art = Art::new(600, 880);
pub const WIDE: Art = Art::new(1200, 880);

/// Ten pages, the fifth of them wide.
pub fn wide_pages() -> Vec<Entry> {
    pages(10, |p| (format!("{:03}.jpg", p + 1), page(p, if p == 4 { WIDE } else { SMALL }, Format::Jpeg)))
}

/// One small book for every case the reader must handle.
pub fn write_set(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let save = |name: &str, entries: &[Entry], deflate| fs::write(dir.join(name), zip(entries, deflate));
    save("jpeg-grey.zip", &numbered(9, SMALL, Format::Jpeg, "jpg"), false)?;
    save("jpeg-color.cbz", &numbered(8, SMALL.color(), Format::Jpeg, "jpg"), true)?;
    save("png.zip", &numbered(6, SMALL, Format::Png, "png"), false)?;
    save("bmp-grey.zip", &numbered(6, SMALL, Format::Bmp, "bmp"), true)?;
    save("bmp-color.zip", &numbered(6, SMALL.color(), Format::Bmp, "bmp"), true)?;
    save("webp-lossless.zip", &numbered(6, SMALL.color(), Format::WebpLossless, "webp"), false)?;
    save("webp-lossy.zip", &numbered(6, SMALL, Format::WebpLossy, "webp"), false)?;

    let wide = wide_pages();
    save("wide-page.zip", &wide, false)?;
    rar::write_set(dir, &wide)?;
    sevenz::write_set(dir, &wide)?;

    let mut natural = pages(12, |p| (format!("ch1/{}.jpg", p + 1), page(p, SMALL, Format::Jpeg)));
    natural.sort();
    natural.push(("__MACOSX/ch1/._1.jpg".into(), b"not a page".to_vec()));
    natural.push(("ch1/notes.txt".into(), b"not a page".to_vec()));
    save("natural-order.zip", &natural, true)?;

    for (name, paper, ink) in [("faded.zip", 205, 85), ("dark-paper.zip", 160, 8)] {
        save(name, &numbered(9, SMALL.tones(paper, ink), Format::Jpeg, "jpg"), false)?;
    }

    save("wrong-extension.zip", &numbered(3, SMALL, Format::Png, "jpg"), false)?;

    let mut broken = numbered(5, SMALL, Format::Jpeg, "jpg");
    broken[2].1 = b"this is not an image".to_vec();
    save("broken-page.zip", &broken, false)?;

    let mut huge = numbered(3, SMALL, Format::Jpeg, "jpg");
    huge[1] = ("002.png".into(), huge_png(200_000, 200_000));
    save("huge-page.zip", &huge, false)?;

    let mut pattern = numbered(2, SMALL, Format::Png, "png");
    pattern.push(("003.png".into(), pixel_pattern(1000, 1400)));
    save("pixel-pattern.zip", &pattern, false)?;

    let mut swapped = numbered(30, SMALL, Format::Jpeg, "jpg");
    let (a, b) = swapped.split_at_mut(11);
    std::mem::swap(&mut a[10].1, &mut b[0].1);
    save("swapped-pages.zip", &swapped, false)?;

    let long = numbered(200, Art::new(320, 480), Format::Jpeg, "jpg");
    save("long.zip", &long, false)?;
    fs::write(dir.join("long-solid.7z"), sevenz::sevenz(&long, sevenz::SOLID))?;

    fs::write(dir.join("not-a-zip.zip"), b"this is not an archive")?;

    let folder = dir.join("folder book");
    fs::create_dir_all(&folder)?;
    for (name, bytes) in numbered(5, SMALL, Format::Jpeg, "jpg") {
        fs::write(folder.join(name), bytes)?;
    }
    pdf::write_set(dir)
}

/// One page in 25 is in colour, as in the first speed tests.
pub fn bench_pages(count: usize, w: usize, h: usize, f: Format, ext: &str) -> Vec<Entry> {
    let art = Art::new(w, h);
    pages(count, |p| (format!("{p:04}.{ext}"), page(p, if p % 25 == 0 { art.color() } else { art }, f)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_input_gives_the_same_bytes() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write_set(a.path()).unwrap();
        write_set(b.path()).unwrap();
        let mut books = 0;
        for e in fs::read_dir(a.path()).unwrap().flatten().filter(|e| e.path().is_file()) {
            let other = b.path().join(e.file_name());
            assert!(fs::read(e.path()).unwrap() == fs::read(other).unwrap(), "{:?}", e.file_name());
            books += 1;
        }
        assert!(books > 10);
    }
}
