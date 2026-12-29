use std::{
    collections::HashSet,
    fs::{self, Metadata},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use crate::{Error, Result, book::is_page_name, db::Stamp, error::Cancel, os};

const ARCHIVES: [&str; 7] = ["zip", "cbz", "rar", "cbr", "7z", "cb7", "pdf"];

pub fn is_archive_extension(e: &str) -> bool {
    ARCHIVES.iter().any(|a| a.eq_ignore_ascii_case(e))
}

pub struct Found {
    pub path: PathBuf,
    pub stamp: Stamp,
}

#[derive(Default)]
pub struct Walked {
    pub books: Vec<Found>,
    /// False when the library folder itself cannot be read.
    pub readable: bool,
    /// The library folder has nothing in it at all.
    pub is_empty: bool,
    /// Folders below it that cannot be read.
    pub unreadable: Vec<PathBuf>,
    pub skipped: usize,
}

fn stamp(m: &Metadata) -> Stamp {
    let mtime = m.modified().map_or(0, |t| match t.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_nanos() as i64,
        Err(before) => -(before.duration().as_nanos() as i64),
    });
    Stamp { size: m.len() as i64, mtime }
}

/// A folder's own time does not change when a file in it is overwritten, so its pages count too.
fn add_page(folder: &mut Option<Stamp>, page: Stamp, own: Stamp) {
    let f = folder.get_or_insert(Stamp { size: 0, mtime: own.mtime });
    f.size += page.size;
    f.mtime = f.mtime.max(page.mtime);
}

pub fn walk(root: &Path, cancel: &Cancel) -> Result<Walked> {
    let mut out = Walked::default();
    // Links can lead back to a folder above them.
    let mut seen = HashSet::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(dir) = folders.pop() {
        cancel.check()?;
        let (Ok(own), Ok(id), Ok(entries)) = (fs::metadata(&dir), os::file_id(&dir), fs::read_dir(&dir))
        else {
            if dir != root {
                out.unreadable.push(dir);
            }
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        let (mut folder, mut count, mut failed) = (None, 0, false);
        for e in entries {
            let Ok(e) = e else {
                failed = true;
                continue;
            };
            count += 1;
            let path = e.path();
            let Some(name) = e.file_name().to_str().map(String::from) else {
                out.skipped += 1;
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            let is_archive = path.extension().and_then(|e| e.to_str()).is_some_and(is_archive_extension);
            let is_link = e.file_type().is_ok_and(|t| t.is_symlink());
            if is_dir {
                folders.push(path);
            } else if is_archive || is_link || is_page_name(&name) {
                let Ok(m) = fs::metadata(&path) else { continue };
                if m.is_dir() {
                    folders.push(path);
                } else if !m.is_file() {
                    // Reading a pipe would wait for ever.
                    continue;
                } else if is_archive {
                    out.books.push(Found { path, stamp: stamp(&m) });
                } else if is_page_name(&name) {
                    add_page(&mut folder, stamp(&m), stamp(&own));
                }
            }
        }
        if failed {
            out.unreadable.push(dir.clone());
        }
        if dir == root {
            (out.readable, out.is_empty) = (!failed, count == 0);
        }
        if let Some(stamp) = folder {
            out.books.push(Found { path: dir, stamp });
        }
    }
    Ok(out)
}

/// The stamp of one book file or folder.
pub fn examine(path: &Path) -> Result<Stamp> {
    let own = fs::metadata(path)?;
    if !own.is_dir() {
        return Ok(stamp(&own));
    }
    let mut folder = None;
    for e in fs::read_dir(path)?.flatten() {
        if e.file_name().to_str().is_some_and(is_page_name) {
            let Ok(m) = fs::metadata(e.path()) else { continue };
            if m.is_file() {
                add_page(&mut folder, stamp(&m), stamp(&own));
            }
        }
    }
    folder.ok_or(Error::NotABook)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        time::{Duration, UNIX_EPOCH},
    };

    use super::*;

    /// Books would all be read again if the same time gave another number.
    #[test]
    fn the_time_of_a_file_is_stored_in_nanoseconds_since_1970() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let file = File::create(&path).unwrap();
        // Windows counts in steps of 100.
        let far = Duration::new(1_700_000_000, 123_456_700);
        for (time, expected) in [
            (UNIX_EPOCH, 0),
            (UNIX_EPOCH + far, 1_700_000_000_123_456_700),
            (UNIX_EPOCH - Duration::from_millis(1250), -1_250_000_000),
        ] {
            file.set_modified(time).unwrap();
            assert_eq!(examine(&path).unwrap(), Stamp { size: 0, mtime: expected });
        }
    }
}
