//! Writes a synthetic manga: gen OUT.zip [PAGES]
use std::{fs::File, io::Write};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).expect("OUT.zip");
    let pages: usize = std::env::args().nth(2).map_or(200, |s| s.parse().unwrap());
    let (w, h) = (1800usize, 2600usize);
    let done: Vec<Vec<u8>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..8)
            .map(|t| s.spawn(move || (t..pages).step_by(8).map(|p| (p, page(p, w, h))).collect::<Vec<_>>()))
            .collect();
        let mut v: Vec<_> = hs.into_iter().flat_map(|h| h.join().unwrap()).collect();
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    });
    let mut z = ZipWriter::new(File::create(&out)?);
    let mut size = 0;
    for (i, j) in done.iter().enumerate() {
        z.start_file(format!("{i:04}.jpg"), SimpleFileOptions::default().compression_method(CompressionMethod::Stored))?;
        z.write_all(j)?;
        size += j.len();
    }
    z.finish()?;
    println!("{pages} pages, {w}x{h}, {} KB/page", size / pages / 1024);
    Ok(())
}

fn page(p: usize, w: usize, h: usize) -> Vec<u8> {
    let mut seed = 0x9E3779B97F4A7C15u64.wrapping_mul(p as u64 + 1);
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let color = p % 25 == 0;
    let mut g = vec![0u8; w * h];
    for v in g.iter_mut() {
        *v = 232 + (rnd() % 9) as u8;
    }
    let (cols, rows) = (2, 3);
    for r in 0..rows {
        for c in 0..cols {
            let (x0, y0) = (60 + c * (w - 60) / cols, 60 + r * (h - 60) / rows);
            let (x1, y1) = (60 + (c + 1) * (w - 60) / cols - 60, 60 + (r + 1) * (h - 60) / rows - 60);
            let tone = 3 + (rnd() % 6) as usize;
            let dot = 1 + (rnd() % 3) as usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    let edge = x < x0 + 6 || x >= x1 - 6 || y < y0 + 6 || y >= y1 - 6;
                    let screen = (x + y) % (tone * 2) < dot + 1 && (x + tone * 2 * y - y) % (tone * 2) < dot + 1;
                    if edge || (y > (y0 + y1) / 2 && screen) {
                        g[y * w + x] = 28;
                    }
                }
            }
            for _ in 0..90 {
                let (mut x, mut y) = ((x0 + rnd() as usize % (x1 - x0)) as f32, (y0 + rnd() as usize % (y1 - y0)) as f32);
                let a = (rnd() % 628) as f32 / 100.0;
                for _ in 0..rnd() % 400 {
                    x += a.cos();
                    y += a.sin();
                    let (xi, yi) = (x as usize, y as usize);
                    if xi > x0 && xi + 3 < x1 && yi > y0 && yi + 3 < y1 {
                        for d in 0..3 {
                            g[yi * w + xi + d] = 25;
                            g[(yi + d) * w + xi] = 25;
                        }
                    }
                }
            }
        }
    }
    // A bar whose length is the page number, so that a wrong or stale page is visible.
    for y in 10..40 {
        for x in 0..(p + 1) * w / 256 {
            g[y * w + x.min(w - 1)] = 0;
        }
    }
    let mut out = Vec::new();
    let e = jpeg_encoder::Encoder::new(&mut out, 88);
    if color {
        let rgb: Vec<u8> = g.iter().enumerate().flat_map(|(i, &v)| [v, (v as usize * (i % w) / w) as u8, v / 2]).collect();
        e.encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).unwrap();
    } else {
        e.encode(&g, w as u16, h as u16, jpeg_encoder::ColorType::Luma).unwrap();
    }
    out
}
