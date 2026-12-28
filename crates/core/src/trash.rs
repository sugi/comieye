//! Moves books to the system trash, as the FreeDesktop trash specification 1.0 describes, or on macOS with Finder's.
//!
//! The only thing ever done to a file of a book is a rename that replaces nothing. The `trash` crate is not used:
//! when a rename fails it copies the book to another drive and deletes the original, even page by page.

use std::{
    fs::{self, DirBuilder, File},
    io::{self, ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

use rusqlite::{OptionalExtension, params};
use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    process::getuid,
};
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
    Folder(PathBuf),
    /// The one that Finder shows. The system also chooses it by drive.
    #[cfg(target_os = "macos")]
    Finder,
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
    format!("{}/", path.display())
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
    let date = db.with(|c| {
        Ok(c.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%S', 'now', 'localtime')", [], |r| {
            r.get::<_, String>(0)
        })?)
    })?;
    let mut files = vec![path.clone()];
    files.extend(book::other_files(&path));
    match place {
        Place::Folder(home) => Trash::find(&path, home).and_then(|t| t.take_all(&files, &date)),
        #[cfg(target_os = "macos")]
        Place::Finder => finder::take_all(&files).map(drop),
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

struct Trash {
    dir: PathBuf,
    /// The highest folder of the drive that the trash belongs to. Its receipts hold paths from there.
    /// The trash of the desktop has none, and holds full paths.
    top: Option<PathBuf>,
}

impl Trash {
    /// A rename works only within one mount, so that decides between the trash of the desktop and the one that
    /// belongs to the drive. The device number is not enough: bind mounts of one file system share it.
    fn find(book: &Path, home: &Path) -> io::Result<Self> {
        let folder = book.parent().ok_or(ErrorKind::InvalidInput)?;
        let here = mount(folder)?;
        if home.ancestors().find(|a| a.exists()).is_some_and(|a| mount(a).is_ok_and(|m| m == here)) {
            DirBuilder::new().recursive(true).mode(0o700).create(home)?;
            return Ok(Self { dir: home.into(), top: None });
        }
        let is_here = |a: &&Path| mount(a).is_ok_and(|m| m == here);
        let top = folder.ancestors().take_while(is_here).last().unwrap_or(folder);
        Ok(Self { dir: of_drive(top)?, top: Some(top.into()) })
    }

    /// Moves all files or none.
    fn take_all(&self, files: &[PathBuf], date: &str) -> io::Result<()> {
        let mut taken = Vec::new();
        for f in files {
            match self.take(f, date) {
                Ok(t) => taken.push((f, t)),
                Err(e) => {
                    for (from, t) in taken.iter().rev() {
                        renameat_with(CWD, &t.file, CWD, *from, RenameFlags::NOREPLACE)?;
                        fs::remove_file(&t.receipt)?;
                    }
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    /// The receipt is written first, because creating it reserves the name.
    fn take(&self, book: &Path, date: &str) -> io::Result<Taken> {
        let path =
            self.top.as_ref().map_or(Ok(book), |top| book.strip_prefix(top)).map_err(io::Error::other)?;
        let name = book.file_name().and_then(|n| n.to_str()).ok_or(ErrorKind::InvalidFilename)?;
        let (files, info) = (self.dir.join("files"), self.dir.join("info"));
        for d in [&files, &info] {
            match self.top {
                // Somebody else can have prepared the drive, with links that lead away from it.
                Some(_) => drop(own_folder(d.clone())?),
                None => DirBuilder::new().recursive(true).mode(0o700).create(d)?,
            }
        }
        let text = format!("[Trash Info]\nPath={}\nDeletionDate={date}\n", encode(path));
        for n in 1.. {
            let name = name_in_trash(name, n);
            let (receipt, place) = (info.join(format!("{name}.trashinfo")), files.join(name));
            let mut file = match File::create_new(&receipt) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                r => r?,
            };
            let moved = file
                .write_all(text.as_bytes())
                .and_then(|()| Ok(renameat_with(CWD, book, CWD, &place, RenameFlags::NOREPLACE)?));
            let Err(e) = moved else { return Ok(Taken { file: place, receipt }) };
            fs::remove_file(&receipt)?;
            if e.kind() != ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
        unreachable!("the names do not end")
    }
}

#[cfg(target_os = "macos")]
mod finder {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSFileManager, NSURL};

    use super::*;

    /// Moves all files or none. Returns their places in the trash.
    pub fn take_all(files: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
        let mut taken = Vec::new();
        for f in files {
            match take(f) {
                Ok(place) => taken.push((f, place)),
                Err(e) => {
                    for (from, place) in taken.iter().rev() {
                        renameat_with(CWD, place, CWD, *from, RenameFlags::NOREPLACE)?;
                    }
                    return Err(e);
                }
            }
        }
        Ok(taken.into_iter().map(|(_, place)| place).collect())
    }

    /// Returns the place in the trash.
    fn take(book: &Path) -> io::Result<PathBuf> {
        autoreleasepool(|_| {
            let url = NSURL::from_file_path(book).ok_or(ErrorKind::InvalidFilename)?;
            let mut place = None;
            NSFileManager::defaultManager()
                .trashItemAtURL_resultingItemURL_error(&url, Some(&mut place))
                .map_err(|e| io::Error::other(e.localizedDescription().to_string()))?;
            place
                .and_then(|p| p.to_file_path())
                .ok_or(io::Error::other("it is not known where the book went"))
        })
    }
}

struct Taken {
    file: PathBuf,
    receipt: PathBuf,
}

#[cfg(target_os = "linux")]
fn mount(path: &Path) -> io::Result<u64> {
    use rustix::fs::{AtFlags, StatxFlags, statx};
    Ok(statx(CWD, path, AtFlags::empty(), StatxFlags::MNT_ID)?.stx_mnt_id)
}

#[cfg(not(target_os = "linux"))]
fn mount(path: &Path) -> io::Result<u64> {
    Ok(fs::metadata(path)?.dev())
}

/// The trash of the drive whose highest folder is `top`: `.Trash/UID` if the administrator has prepared `.Trash`,
/// otherwise `.Trash-UID`.
fn of_drive(top: &Path) -> io::Result<PathBuf> {
    let uid = getuid().as_raw();
    let shared = top.join(".Trash");
    let is_prepared = shared.symlink_metadata().is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0);
    if is_prepared && let Ok(own) = own_folder(shared.join(uid.to_string())) {
        return Ok(own);
    }
    own_folder(top.join(format!(".Trash-{uid}"))).map_err(|e| {
        let top = top.display();
        io::Error::new(e.kind(), format!("The drive at {top} has no trash that comieye can use: {e}"))
    })
}

/// Makes a folder if needed. Anybody can write to the top of some drives, so one that is there already can be a trap.
fn own_folder(path: PathBuf) -> io::Result<PathBuf> {
    match DirBuilder::new().mode(0o700).create(&path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        r => r?,
    }
    let m = path.symlink_metadata()?;
    let is_own = m.is_dir() && m.uid() == getuid().as_raw();
    if is_own { Ok(path) } else { Err(io::Error::other("it belongs to somebody else")) }
}

/// Name number `n` to try. The name of the receipt is ten bytes longer, and most file systems allow 255.
fn name_in_trash(name: &str, n: u32) -> String {
    if n == 1 && name.len() <= 245 {
        return name.into();
    }
    format!("{}.{n}", &name[..name.floor_char_boundary(200)])
}

/// As in a web address, but slashes stay.
fn encode(path: &Path) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/-_.~".contains(&b);
    let bytes = path.as_os_str().as_encoded_bytes();
    bytes.iter().map(|&b| if plain(b) { (b as char).into() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    fn mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_drive_has_the_trash_that_the_specification_names() {
        let uid = getuid().as_raw();
        let drive = tempfile::tempdir().unwrap();
        let (top, shared) = (drive.path(), drive.path().join(".Trash"));
        let (own, private) = (shared.join(uid.to_string()), top.join(format!(".Trash-{uid}")));

        assert_eq!(of_drive(top).unwrap(), private);
        assert_eq!(fs::metadata(&private).unwrap().mode() & 0o777, 0o700);
        fs::create_dir(&shared).unwrap();
        mode(&shared, 0o777);
        assert_eq!(of_drive(top).unwrap(), private, "without the sticky bit, others can remove files");
        mode(&shared, 0o1777);
        assert_eq!(of_drive(top).unwrap(), own);
        fs::remove_dir(&own).unwrap();
        symlink("/tmp", &own).unwrap();
        assert_eq!(of_drive(top).unwrap(), private, "somebody else can have made the link");
        fs::rename(&shared, top.join("elsewhere")).unwrap();
        symlink("elsewhere", &shared).unwrap();
        assert_eq!(of_drive(top).unwrap(), private);
        fs::remove_dir(&private).unwrap();
        symlink("elsewhere", &private).unwrap();
        assert!(of_drive(top).is_err());
    }

    #[test]
    fn a_prepared_drive_cannot_lead_the_trash_elsewhere() {
        for link in ["files", "info"] {
            let (drive, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let book = drive.path().join("book.zip");
            fs::write(&book, "book").unwrap();
            let dir = of_drive(drive.path()).unwrap();
            symlink(home.path(), dir.join(link)).unwrap();
            let trash = Trash { dir, top: Some(drive.path().into()) };
            assert!(trash.take_all(std::slice::from_ref(&book), "2026-01-01T00:00:00").is_err());
            assert!(book.exists());
            assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0, "{link}");
        }
    }

    #[test]
    fn a_book_in_several_files_moves_as_a_whole_or_not_at_all() {
        let (here, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let files = ["1", "2", "3"].map(|n| here.path().join(n));
        for f in &files[..2] {
            fs::write(f, "part").unwrap();
        }
        let trash = Trash { dir: home.path().into(), top: None };
        assert!(trash.take_all(&files, "2026-01-01T00:00:00").is_err());
        assert!(files[0].exists() && files[1].exists());
        for d in ["files", "info"] {
            assert_eq!(fs::read_dir(home.path().join(d)).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_book_is_never_copied_to_another_drive() {
        let (here, shm) = (tempfile::tempdir().unwrap(), Path::new("/dev/shm"));
        if !shm.is_dir() || mount(shm).unwrap() == mount(here.path()).unwrap() {
            return eprintln!("not checked: /dev/shm is not another drive");
        }
        let there = tempfile::tempdir_in(shm).unwrap();
        let folder = here.path().join("folder");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("1.jpg"), "page").unwrap();
        fs::write(here.path().join("book.zip"), "book").unwrap();
        let trash = Trash { dir: there.path().into(), top: None };
        for book in [here.path().join("book.zip"), folder.clone()] {
            let e = trash.take_all(&[book], "2026-01-01T00:00:00").unwrap_err();
            assert_eq!(e.kind(), ErrorKind::CrossesDevices);
        }
        assert_eq!(fs::read(folder.join("1.jpg")).unwrap(), b"page");
        assert_eq!(fs::read(here.path().join("book.zip")).unwrap(), b"book");
        for d in ["files", "info"] {
            assert_eq!(fs::read_dir(there.path().join(d)).unwrap().count(), 0);
        }
    }

    /// A link goes alone. When a later file cannot follow, the first ones return, so nothing stays in the real trash.
    #[cfg(target_os = "macos")]
    #[test]
    fn finder_gets_all_files_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        std::fs::write(path("book.zip"), "book").unwrap();
        std::fs::create_dir(path("pages")).unwrap();
        symlink(path("book.zip"), path("link.zip")).unwrap();
        let files = ["link.zip", "book.zip", "pages", "missing.zip"].map(path);
        finder::take_all(&files).unwrap_err();
        assert_eq!(std::fs::read(path("book.zip")).unwrap(), b"book");
        assert!(path("pages").is_dir() && path("link.zip").is_symlink());
    }

    /// Uses the real trash, so the test removes from there what it put in.
    #[cfg(target_os = "macos")]
    #[test]
    fn finder_keeps_the_books_that_it_gets() {
        let dir = tempfile::Builder::new().prefix("comieye-test-").tempdir().unwrap();
        let name = dir.path().file_name().unwrap().to_str().unwrap();
        let files = ["1", "2"].map(|n| dir.path().join(format!("{name}-{n}.zip")));
        for f in &files {
            fs::write(f, "book").unwrap();
        }
        let places = finder::take_all(&files).unwrap();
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
