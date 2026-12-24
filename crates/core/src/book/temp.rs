//! Folders for unpacked books. Each stays locked while it is in use, so that another process can tell
//! which ones a crash has left behind.

use std::{
    collections::BTreeSet,
    fs::{self, DirBuilder, File},
    io::{self, ErrorKind},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process,
    sync::{PoisonError, RwLock, RwLockWriteGuard},
};

const PREFIX: &str = "book-";

/// Folders of this process. Files are written with the lock shared, and folders removed with it held alone.
static OWN: RwLock<BTreeSet<PathBuf>> = RwLock::new(BTreeSet::new());

fn own() -> RwLockWriteGuard<'static, BTreeSet<PathBuf>> {
    OWN.write().unwrap_or_else(PoisonError::into_inner)
}

/// Removed when dropped.
pub struct TempFolder {
    path: PathBuf,
    _lock: File,
}

impl TempFolder {
    pub fn new(parent: &Path) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        let mut own = own();
        let mut n = 0;
        loop {
            let path = parent.join(format!("{PREFIX}{}-{n}", process::id()));
            n += 1;
            match DirBuilder::new().mode(0o700).create(&path) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                r => r?,
            }
            // Until the lock is held, another process may take the folder for a leftover and remove it.
            let lock = match File::open(&path) {
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                r => r?,
            };
            lock.lock()?;
            if path.exists() {
                own.insert(path.clone());
                return Ok(Self { path, _lock: lock });
            }
        }
    }

    pub fn file(&self, n: usize) -> PathBuf {
        self.path.join(n.to_string())
    }

    pub fn write(&self, n: usize, bytes: &[u8]) -> io::Result<()> {
        let _shared = OWN.read().unwrap_or_else(PoisonError::into_inner);
        fs::write(self.file(n), bytes)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let mut own = own();
        own.remove(&self.path);
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Removes unpacked books that no running process uses. Call it when the program starts.
pub fn remove_leftovers(parent: &Path) {
    for e in fs::read_dir(parent).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(PREFIX)
            && e.file_type().is_ok_and(|t| t.is_dir())
            && let Ok(f) = File::open(e.path())
            && f.try_lock().is_ok()
        {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

/// Removes all unpacked books of this process. Unpacking stops for good, so call it only when the process ends.
pub fn remove_own() {
    let own = own();
    for path in own.iter() {
        let _ = fs::remove_dir_all(path);
    }
    std::mem::forget(own);
}
