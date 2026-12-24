//! Pages per second with 8 threads, and the time of each step: pipeline BOOK...
use std::time::{Duration, Instant};

use comieye_core::{
    book::{Book, OpenOptions, PageData},
    error::Cancel,
    image::{Fit, Levels, Manual, View, adjust, decode, encode, layout, resize},
};

fn main() -> anyhow::Result<()> {
    let cancel = Cancel::default();
    for path in std::env::args().skip(1) {
        let book = Book::open(path.as_ref(), &OpenOptions::default())?;
        let sizes = book.wait_for_sizes(book.len(), &cancel)?;
        for (w, h) in [(3840, 2160), (2160, 3840)] {
            let view = View { w, h, fit: Fit::Both, allow_upscale: false };
            let start = Instant::now();
            let steps = std::thread::scope(|s| {
                let threads: Vec<_> = (0..8)
                    .map(|t| {
                        let (book, sizes, cancel) = (&book, &sizes, &cancel);
                        s.spawn(move || {
                            let mut steps = [Duration::ZERO; 5];
                            for p in (t..book.len()).step_by(8) {
                                let at = layout(&[sizes[p]], view).pages[0];
                                let mut t = Instant::now();
                                let mut lap = |i: usize| {
                                    steps[i] += std::mem::replace(&mut t, Instant::now()).elapsed()
                                };
                                let data = book.source().read(p, (at.w, at.h), cancel).unwrap();
                                lap(0);
                                let px = match data {
                                    PageData::Encoded(b) => decode(&b).unwrap(),
                                    PageData::Pixels(p) => p,
                                };
                                lap(1);
                                let mut px = resize(px, at.w, at.h).unwrap();
                                lap(2);
                                adjust(&mut px, Levels::FIXED, Manual::default());
                                lap(3);
                                std::hint::black_box(encode(&px, 90).unwrap());
                                lap(4);
                            }
                            steps
                        })
                    })
                    .collect();
                threads.into_iter().map(|t| t.join().unwrap()).fold([Duration::ZERO; 5], |mut a, b| {
                    a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
                    a
                })
            });
            let ms = |i: usize| steps[i].as_secs_f64() * 1000.0 / book.len() as f64;
            println!(
                "{path} {w}x{h}: {:.1} pages/s. Per page: read {:.1} decode {:.1} resize {:.1} adjust {:.1} encode {:.1} ms",
                book.len() as f64 / start.elapsed().as_secs_f64(),
                ms(0),
                ms(1),
                ms(2),
                ms(3),
                ms(4)
            );
        }
    }
    Ok(())
}
