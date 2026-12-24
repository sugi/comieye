//! SQLite in WAL mode. Several processes may use the same files.

mod books;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, TransactionBehavior};

pub use books::{BookRow, Stamp};

use crate::{Error, Result};

/// Each entry upgrades the database by one version. Never change an entry that was released, add a new one.
const LIBRARY: &[&str] = &[include_str!("schema.sql")];

/// Thumbnails can be made again, so they are kept apart from the file that is copied before an upgrade.
const THUMBS: &[&str] = &["CREATE TABLE thumbs (
    book_id INTEGER PRIMARY KEY,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    -- NULL when the first page cannot be shown.
    image BLOB
);"];

pub struct Db {
    path: PathBuf,
    idle: Mutex<Vec<Connection>>,
}

impl Db {
    pub fn library(data: &Path) -> Result<Self> {
        Self::open(data, "library.db", LIBRARY, true)
    }

    pub fn thumbs(data: &Path) -> Result<Self> {
        Self::open(data, "thumbs.db", THUMBS, false)
    }

    fn open(data: &Path, name: &str, versions: &[&str], keep_copy: bool) -> Result<Self> {
        fs::create_dir_all(data)?;
        let db = Self { path: data.join(name), idle: Mutex::default() };
        let mut c = db.connect()?;
        c.pragma_update(None, "journal_mode", "wal")?;
        upgrade(&mut c, &db.path, versions, keep_copy)?;
        db.idle.lock().unwrap().push(c);
        Ok(db)
    }

    fn connect(&self) -> Result<Connection> {
        let c = Connection::open(&self.path)?;
        c.busy_timeout(Duration::from_secs(10))?;
        c.pragma_update(None, "foreign_keys", true)?;
        c.pragma_update(None, "synchronous", "normal")?;
        Ok(c)
    }

    /// Runs `f` with a connection of its own. Reads do not wait for writes.
    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let idle = self.idle.lock().unwrap().pop();
        let mut c = idle.map_or_else(|| self.connect(), Ok)?;
        let r = f(&mut c);
        self.idle.lock().unwrap().push(c);
        r
    }

    /// Runs `f` in one transaction. Keep it short, because other processes wait for it.
    pub fn write<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.with(|c| {
            let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let r = f(&t)?;
            t.commit()?;
            Ok(r)
        })
    }
}

fn version(c: &Connection) -> Result<usize> {
    Ok(c.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? as usize)
}

fn upgrade(c: &mut Connection, path: &Path, versions: &[&str], keep_copy: bool) -> Result<()> {
    let found = version(c)?;
    if found == versions.len() {
        return Ok(());
    }
    let newer = |v| Error::Broken(format!("{} was written by a newer comieye (version {v})", path.display()));
    if found > versions.len() {
        return Err(newer(found));
    }
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another process may have upgraded it while this one waited.
    let found = version(&t)?;
    if found > versions.len() {
        return Err(newer(found));
    }
    if found > 0 && found < versions.len() && keep_copy {
        // The lock keeps other writers out, and a second connection can still read the old state.
        let copy = path.with_extension(format!("v{found}.{}.db", now()));
        Connection::open(path)?.execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
    }
    for sql in &versions[found..] {
        t.execute_batch(sql)?;
    }
    t.pragma_update(None, "user_version", versions.len() as u32)?;
    t.commit()?;
    Ok(())
}

/// Milliseconds since 1970.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &str = "CREATE TABLE t (a INTEGER)";
    const V2: &str = "ALTER TABLE t ADD COLUMN b INTEGER NOT NULL DEFAULT 7";

    fn copies(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().contains(".v1."))
            .collect()
    }

    #[test]
    fn an_upgrade_keeps_the_data_and_leaves_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let old = Db::open(dir.path(), "x.db", &[V1], true).unwrap();
        old.write(|c| Ok(c.execute("INSERT INTO t VALUES (1)", [])?)).unwrap();
        assert!(copies(dir.path()).is_empty());
        for _ in 0..2 {
            let new = Db::open(dir.path(), "x.db", &[V1, V2], true).unwrap();
            let row = new
                .with(|c| Ok(c.query_row("SELECT a, b FROM t", [], |r| Ok((r.get(0)?, r.get(1)?)))?))
                .unwrap();
            assert_eq!(row, (1, 7));
        }
        let copies = copies(dir.path());
        assert_eq!(copies.len(), 1);
        let copy = Connection::open(&copies[0]).unwrap();
        assert_eq!(version(&copy).unwrap(), 1);
        assert_eq!(copy.query_row("SELECT a FROM t", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        assert!(copy.prepare("SELECT b FROM t").is_err());
    }

    #[test]
    fn a_failed_upgrade_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        Db::open(dir.path(), "x.db", &[V1], true).unwrap();
        assert!(Db::open(dir.path(), "x.db", &[V1, "ALTER TABLE t ADD COLUMN c; nonsense"], true).is_err());
        assert!(Db::open(dir.path(), "x.db", &[V1], true).is_ok());
    }

    #[test]
    fn a_newer_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        Db::open(dir.path(), "x.db", &[V1, V2], true).unwrap();
        assert!(Db::open(dir.path(), "x.db", &[V1], true).is_err());
    }
}
