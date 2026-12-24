use std::path::PathBuf;

use testbooks::{rar, sevenz};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["set", dir] => testbooks::write_set(&PathBuf::from(dir)),
        ["bench", dir] => {
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir)?;
            use testbooks::Format::*;
            for (name, count, w, h, format, ext) in [
                ("standard.zip", 200, 1800, 2600, Jpeg, "jpg"),
                ("large.zip", 200, 2400, 3467, Jpeg, "jpg"),
                ("webp.zip", 100, 1800, 2600, WebpLossy, "webp"),
                ("png.zip", 100, 1800, 2600, Png, "png"),
            ] {
                if !dir.join(name).exists() {
                    let pages = testbooks::bench_pages(count, w, h, format, ext);
                    std::fs::write(dir.join(name), testbooks::zip(&pages, false))?;
                }
            }
            let archives = ["plain.rar", "plain.7z", "solid.7z"];
            let missing: Vec<_> = archives.into_iter().filter(|n| !dir.join(n).exists()).collect();
            if !missing.is_empty() {
                let pages = testbooks::bench_pages(200, 1800, 2600, Jpeg, "jpg");
                for name in missing {
                    let bytes = match name {
                        "plain.rar" => rar::rar(&pages, Default::default()),
                        "plain.7z" => sevenz::sevenz(&pages, Default::default()),
                        _ => sevenz::sevenz(&pages, sevenz::SOLID),
                    };
                    std::fs::write(dir.join(name), bytes)?;
                }
            }
            testbooks::pdf::write_bench(&dir)
        }
        ["slow", file] => Ok(std::fs::write(file, sevenz::slow())?),
        _ => {
            eprintln!(
                "usage: testbooks set DIR     one small book for every case\n       testbooks bench DIR   large books for speed checks\n       testbooks slow FILE   a solid 7z book that takes seconds to unpack"
            );
            std::process::exit(2);
        }
    }
}
