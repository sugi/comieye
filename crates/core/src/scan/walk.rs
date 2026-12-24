use std::{
    collections::HashSet,
    fs::{self, Metadata},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use crate::{Error, Result, book::is_page_name, db::Stamp, error::Cancel};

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
    Stamp { size: m.len() as i64, mtime: m.mtime() * 1_000_000_000 + m.mtime_nsec() }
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
        let (Ok(own), Ok(entries)) = (fs::metadata(&dir), fs::read_dir(&dir)) else {
            if dir != root {
                out.unreadable.push(dir);
            }
            continue;
        };
        if !seen.insert((own.dev(), own.ino())) {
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
