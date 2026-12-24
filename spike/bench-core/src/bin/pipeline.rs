//! Decode + resize + brightness table only, no window: pipeline BOOK.zip
use bench_core::*;
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let (book, _, _) = args();
    for (w, h) in [(1920, 1080), (3840, 2160)] {
        for threads in [1usize, 4, 8, 16] {
            let t = Instant::now();
            std::thread::scope(|s| {
                for k in 0..threads {
                    let book = &book;
                    s.spawn(move || {
                        let mut r = book.reader().unwrap();
                        for n in book.names.iter().skip(k).step_by(threads) {
                            render(&r.bytes(n).unwrap(), w, h, Order::Bgra).unwrap();
                        }
                    });
                }
            });
            let e = t.elapsed().as_secs_f64();
            println!("{w}x{h} threads={threads:2} {:.1} pages/s", book.names.len() as f64 / e);
        }
    }
    Ok(())
}
