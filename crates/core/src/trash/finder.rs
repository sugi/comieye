//! The trash that Finder shows.

use std::{
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use objc2::rc::autoreleasepool;
use objc2_foundation::{NSFileManager, NSURL};

use super::{all_or_none, rename};

/// Moves all files or none. Returns their places in the trash.
pub fn take_all(files: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    all_or_none(files, take, |from, place| rename(place, from))
}

/// Returns the place in the trash.
fn take(book: &Path) -> io::Result<PathBuf> {
    autoreleasepool(|_| {
        let url = NSURL::from_file_path(book).ok_or(ErrorKind::InvalidFilename)?;
        let mut place = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut place))
            .map_err(|e| io::Error::other(e.localizedDescription().to_string()))?;
        place.and_then(|p| p.to_file_path()).ok_or(io::Error::other("it is not known where the book went"))
    })
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::symlink};

    use super::*;

    /// A link goes alone. When a later file cannot follow, the first ones return, so nothing stays in the real trash.
    #[test]
    fn finder_gets_all_files_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        fs::write(path("book.zip"), "book").unwrap();
        fs::create_dir(path("pages")).unwrap();
        symlink(path("book.zip"), path("link.zip")).unwrap();
        let files = ["link.zip", "book.zip", "pages", "missing.zip"].map(path);
        take_all(&files).unwrap_err();
        assert_eq!(fs::read(path("book.zip")).unwrap(), b"book");
        assert!(path("pages").is_dir() && path("link.zip").is_symlink());
    }

    /// Uses the real trash, so the test removes from there what it put in.
    #[test]
    fn finder_keeps_the_books_that_it_gets() {
        let dir = tempfile::Builder::new().prefix("comieye-test-").tempdir().unwrap();
        let name = dir.path().file_name().unwrap().to_str().unwrap();
        let files = ["1", "2"].map(|n| dir.path().join(format!("{name}-{n}.zip")));
        for f in &files {
            fs::write(f, "book").unwrap();
        }
        let places = take_all(&files).unwrap();
        let kept: Vec<_> = places.iter().map(|p| fs::read(p).unwrap()).collect();
        for p in &places {
            assert!(p.file_name().unwrap().to_str().unwrap().starts_with(name), "{}", p.display());
            assert!(p.parent().unwrap().ends_with(".Trash"), "{}", p.display());
            fs::remove_file(p).unwrap();
        }
        assert_eq!(kept, [b"book", b"book"]);
        assert!(files.iter().all(|f| !f.exists()));
    }
}
