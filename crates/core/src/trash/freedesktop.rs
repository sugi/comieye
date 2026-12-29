//! The trash as the FreeDesktop specification 1.0 describes it.

use std::{
    fs::{self, DirBuilder, File},
    io::{self, ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

use rustix::process::getuid;

use super::{all_or_none, rename};

/// Moves the files of one book, which are in one folder, to the trash `home` or to the one of their drive.
pub fn take_all(home: &Path, files: &[PathBuf], date: &str) -> io::Result<()> {
    let book = files.first().ok_or(ErrorKind::InvalidInput)?;
    Trash::find(book, home)?.take_all(files, date)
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
        let undo = |from: &Path, t: &Taken| {
            rename(&t.file, from)?;
            fs::remove_file(&t.receipt)
        };
        all_or_none(files, |f| self.take(f, date), undo).map(drop)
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
            let moved = file.write_all(text.as_bytes()).and_then(|()| rename(book, &place));
            let Err(e) = moved else { return Ok(Taken { file: place, receipt }) };
            fs::remove_file(&receipt)?;
            if e.kind() != ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
        unreachable!("the names do not end")
    }
}

struct Taken {
    file: PathBuf,
    receipt: PathBuf,
}

#[cfg(target_os = "linux")]
fn mount(path: &Path) -> io::Result<u64> {
    use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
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
}
