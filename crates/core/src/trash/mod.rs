//! Moves books to the system trash, as the FreeDesktop trash specification 1.0 describes, or to the one that Finder or
//! the Explorer shows.
//!
//! The only thing ever done to a file of a book is a rename that replaces nothing. The `trash` crate is not used:
//! when a rename fails it copies the book to another drive and deletes the original, even page by page.

#[cfg(unix)]
mod freedesktop;
#[cfg(target_os = "macos")]
#[path = "finder.rs"]
mod system;
#[cfg(windows)]
#[path = "recycle_bin.rs"]
mod system;

use std::{
    io::{self, ErrorKind},
    path::{MAIN_SEPARATOR, Path, PathBuf},
};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{
    Error, Result, book,
    db::{BookRow, Db, now},
    scan,
    search::LISTED,
};

/// The trash of the desktop.
#[derive(Clone, Debug)]
pub enum Place {
    /// As FreeDesktop describes it, in this folder. Books on another drive go to the trash of that drive.
    /// On Windows only for trials, without receipts and for books on the same drive.
    Folder(PathBuf),
    /// The one that Finder or the Explorer shows. The system also chooses it by drive.
    #[cfg(any(target_os = "macos", windows))]
    System,
}

/// What goes to the trash with a book.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Contents {
    /// The whole folder goes, not only its pages.
    pub folder: bool,
    /// The place of the book is a link. The link goes, and what it leads to stays.
    pub link: bool,
    /// Other books of the library inside the folder.
    pub books: usize,
    /// More than one for an archive in several volumes.
    pub files: usize,
}

/// Starts the path of everything inside a folder.
fn inside(path: &Path) -> String {
    format!("{}{MAIN_SEPARATOR}", path.display())
}

fn listed(db: &Db, id: i64) -> Result<BookRow> {
    let sql = format!("SELECT {} FROM books WHERE id = ?1 AND {LISTED}", BookRow::COLUMNS);
    let row = db.with(|c| Ok(c.query_row(&sql, [id], BookRow::read).optional()?))?;
    row.ok_or(Error::Trash("The book is not in the library any more.".into()))
}

pub fn contents(db: &Db, id: i64) -> Result<Contents> {
    let row = listed(db, id)?;
    let sql = format!("SELECT count(*) FROM books WHERE {LISTED} AND instr(path, ?1) = 1");
    let books: i64 = db.with(|c| Ok(c.query_row(&sql, [inside(&row.path)], |r| r.get(0))?))?;
    Ok(Contents {
        folder: row.path.is_dir(),
        link: row.path.is_symlink(),
        books: books as usize,
        files: 1 + book::other_files(&row.path).len(),
    })
}

/// Moves a book to the trash and marks it as missing. Its history stays.
/// Returns its id and those of the books inside it.
pub fn move_book(db: &Db, id: i64, place: &Place) -> Result<Vec<i64>> {
    let row = listed(db, id)?;
    if scan::examine(&row.path).ok() != Some(row.stamp) {
        let why = "The book has changed or is gone since the last scan, so comieye left it alone. \
                   Scan the library and try again.";
        return Err(Error::Trash(why.into()));
    }
    let path = without_links(&row.path).map_err(refused)?;
    let roots: Vec<String> = db.with(|c| {
        let mut q = c.prepare("SELECT path FROM roots")?;
        Ok(q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    })?;
    if roots
        .iter()
        .map(Path::new)
        .any(|r| r.starts_with(&row.path) || r.canonicalize().is_ok_and(|r| r.starts_with(&path)))
    {
        return Err(Error::Trash("This is a library folder itself, so comieye does not move it.".into()));
    }
    #[cfg(unix)]
    let date = db.with(|c| {
        Ok(c.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%S', 'now', 'localtime')", [], |r| {
            r.get::<_, String>(0)
        })?)
    })?;
    let mut files = vec![path.clone()];
    files.extend(book::other_files(&path));
    match place {
        #[cfg(unix)]
        Place::Folder(home) => freedesktop::take_all(home, &files, &date),
        #[cfg(windows)]
        Place::Folder(home) => system::take_all_to(home, &files),
        #[cfg(any(target_os = "macos", windows))]
        Place::System => system::take_all(&files).map(drop),
    }
    .map_err(refused)?;
    db.write(|c| {
        // A scan can have noticed it already.
        let sql = "UPDATE books SET missing_since = ifnull(missing_since, ?3)
                   WHERE id = ?1 OR instr(path, ?2) = 1 RETURNING id";
        let mut q = c.prepare(sql)?;
        let ids = q.query_map(params![id, inside(&row.path), now()], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    })
}

fn refused(e: io::Error) -> Error {
    let why = match e.kind() {
        ErrorKind::CrossesDevices => "This would mean copying it, which comieye does not do.".into(),
        _ => e.to_string(),
    };
    Error::Trash(format!("The book cannot be moved to the trash, so it stays where it is. {why}"))
}

/// The path with every link on the way resolved, but not the last part.
fn without_links(path: &Path) -> io::Result<PathBuf> {
    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => Ok(folder.canonicalize()?.join(name)),
        _ => Err(ErrorKind::InvalidInput.into()),
    }
}

/// Moves all files or none. `take` moves one and returns its new place, and `undo` gets that when a later one fails.
fn all_or_none<T>(
    files: &[PathBuf],
    take: impl Fn(&Path) -> io::Result<T>,
    undo: impl Fn(&Path, &T) -> io::Result<()>,
) -> io::Result<Vec<T>> {
    let mut taken = Vec::new();
    for f in files {
        match take(f) {
            Ok(place) => taken.push(place),
            Err(e) => {
                for (from, place) in files.iter().zip(&taken).rev() {
                    undo(from, place)?;
                }
                return Err(e);
            }
        }
    }
    Ok(taken)
}

/// Fails when there is something at the new place already, and when that is on another drive.
#[cfg(unix)]
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

/// Fails when there is something at the new place already, and when that is on another drive.
#[cfg(windows)]
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    use windows::{
        Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW},
        core::HSTRING,
    };
    // SAFETY: both names end with a zero. Without flags, nothing is replaced or copied.
    unsafe { MoveFileExW(&HSTRING::from(from), &HSTRING::from(to), MOVE_FILE_FLAGS(0)) }
        .map_err(|_| io::Error::last_os_error())
}
