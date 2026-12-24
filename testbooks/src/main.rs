use std::path::PathBuf;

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
                    testbooks::write_bench(&dir.join(name), count, w, h, format, ext)?;
                }
            }
            testbooks::pdf::write_bench(&dir)
        }
        _ => {
            eprintln!(
                "usage: testbooks set DIR     one small book for every case\n       testbooks bench DIR   large books for speed checks"
            );
            std::process::exit(2);
        }
    }
}
