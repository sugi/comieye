use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["set", dir] => testbooks::write_set(&PathBuf::from(dir)),
        ["bench", dir] => {
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir)?;
            for (name, w, h) in [("standard.zip", 1800, 2600), ("large.zip", 2400, 3467)] {
                if !dir.join(name).exists() {
                    testbooks::write_bench(&dir.join(name), w, h)?;
                }
            }
            Ok(())
        }
        _ => {
            eprintln!(
                "usage: testbooks set DIR     one small book for every case\n       testbooks bench DIR   200-page books for speed checks"
            );
            std::process::exit(2);
        }
    }
}
