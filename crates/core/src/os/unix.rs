use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, ErrorKind},
    os::{
        fd::AsFd,
        unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    process::ExitStatus,
};

use rustix::process::{Signal, getpid, kill_process};

/// Reads from this place, whatever other readers of the file do. Can give less than was asked for.
pub fn read_at(file: &File, buf: &mut [u8], at: u64) -> io::Result<usize> {
    file.read_at(buf, at)
}

pub fn read_exact_at(file: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    file.read_exact_at(buf, at)
}

/// The same for all paths that lead to one file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileId(u64, u64);

pub fn file_id(path: &Path) -> io::Result<FileId> {
    fs::metadata(path).map(|m| FileId(m.dev(), m.ino()))
}

/// The path without links and relative parts.
pub fn full_path(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize()
}

/// Makes a file that only its owner can read. One that exists stays as it is.
pub fn create_private_file(path: &Path) -> io::Result<()> {
    OpenOptions::new().append(true).create(true).mode(0o600).open(path).map(drop)
}

/// Makes a folder that only its owner can read, and locks it. `None` when the name is taken.
pub fn create_locked_folder(path: &Path) -> io::Result<Option<File>> {
    match DirBuilder::new().mode(0o700).create(path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(None),
        r => r?,
    }
    // Until the lock is held, another process may take the folder for a leftover and remove it.
    let lock = match File::open(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        r => r?,
    };
    lock.lock()?;
    Ok(path.exists().then_some(lock))
}

/// Removes a folder of [`create_locked_folder`] unless a running process holds its lock.
pub fn remove_unlocked_folder(path: &Path) -> io::Result<()> {
    let folder = File::open(path)?;
    if folder.try_lock().is_ok() { fs::remove_dir_all(path) } else { Ok(()) }
}

/// The file that this process got as standard input.
pub fn standard_input() -> io::Result<File> {
    Ok(File::from(io::stdin().as_fd().try_clone_to_owned()?))
}

/// Ends this process without running any more of its code.
pub fn end_at_once() {
    let _ = kill_process(getpid(), Signal::KILL);
}

/// Whether the process did not end by itself.
pub fn was_ended(status: ExitStatus) -> bool {
    status.code().is_none()
}
