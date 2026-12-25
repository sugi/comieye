//! SQLite in WAL mode. Several processes may use the same files.

mod books;

use std::{
    fs,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, ErrorCode, TransactionBehavior, functions::FunctionFlags};

pub use books::{BookRow, Stamp};

use crate::{Error, Result, text::sort_key};

/// Each entry upgrades the database by one version. Never change an entry that was released, add a new one.
const LIBRARY: &[&str] = &[
    include_str!("schema.sql"),
    // Numbers of ten digits and more were not in order.
    "UPDATE books SET sort_key = sort_key(name) WHERE sort_key <> sort_key(name)",
    // Page sizes are stored by page number, and pages with numbers in full width got another order.
    "DELETE FROM page_info",
];

/// Thumbnails can be made again, so they are kept apart from the file that is copied before an upgrade.
const THUMBS: &[&str] = &[
    "CREATE TABLE thumbs (
    book_id INTEGER PRIMARY KEY,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    -- NULL when the first page cannot be shown.
    image BLOB
);",
    // Books that start with a BMP image can be shown now.
    FORGET_BROKEN,
    // Pages that could not be drawn because PDFium did not load were stored as broken.
    FORGET_BROKEN,
    // PDF pages were stretched to 300x430. The size is in the header of the JPEG, for a grey or a colour image.
    "DELETE FROM thumbs WHERE instr(substr(image, 1, 1000), x'ffc0000b0801ae012c')
    OR instr(substr(image, 1, 1000), x'ffc000110801ae012c')",
];

/// Add this to `THUMBS` again when more images can be shown than before.
const FORGET_BROKEN: &str = "DELETE FROM thumbs WHERE image IS NULL";

/// Kept apart because only the owner of the file may read it.
const WEB: &[&str] = &["
CREATE TABLE password (one INTEGER PRIMARY KEY CHECK (one = 1), hash TEXT NOT NULL);
CREATE TABLE sessions (hash BLOB PRIMARY KEY, used_at INTEGER NOT NULL) WITHOUT ROWID;
"];

/// How long to wait for another program.
const BUSY: Duration = Duration::from_secs(10);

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

    /// The password and the logins of browsers.
    pub fn web(data: &Path) -> Result<Self> {
        fs::create_dir_all(data)?;
        // SQLite gives its side files the permissions of this one.
        fs::OpenOptions::new().append(true).create(true).mode(0o600).open(data.join("web.db"))?;
        Self::open(data, "web.db", WEB, false)
    }

    fn open(data: &Path, name: &str, versions: &[&str], keep_copy: bool) -> Result<Self> {
        fs::create_dir_all(data)?;
        let db = Self { path: data.join(name), idle: Mutex::default() };
        let mut c = db.connect()?;
        use_wal(&c)?;
        upgrade(&mut c, &db.path, versions, keep_copy)?;
        db.idle.lock().unwrap().push(c);
        Ok(db)
    }

    fn connect(&self) -> Result<Connection> {
        let c = Connection::open(&self.path)?;
        c.busy_timeout(BUSY)?;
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

/// Only the first program that opens a new file changes something here. SQLite does not wait for the others then.
fn use_wal(c: &Connection) -> Result<()> {
    let start = Instant::now();
    loop {
        match c.pragma_update(None, "journal_mode", "wal") {
            Err(e) if e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) && start.elapsed() < BUSY => {
                std::thread::sleep(Duration::from_millis(5));
            }
            r => return Ok(r?),
        }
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
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    c.create_scalar_function("sort_key", 1, flags, |x| Ok(sort_key(x.get_raw(0).as_str()?)))?;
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
    use crate::{
        book::PageSize,
        image::{Pixels, encode},
    };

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

    fn thumbs_after_upgrade(dir: &Path) -> String {
        let sql = "SELECT group_concat(book_id) FROM thumbs";
        Db::thumbs(dir).unwrap().with(|c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }

    #[test]
    fn several_programs_can_make_the_database_at_once() {
        for _ in 0..20 {
            let dir = tempfile::tempdir().unwrap();
            std::thread::scope(|s| {
                let threads: Vec<_> = (0..8).map(|_| s.spawn(|| Db::library(dir.path()).map(drop))).collect();
                threads.into_iter().for_each(|t| t.join().unwrap().unwrap());
            });
        }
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
    fn the_library_is_copied_before_an_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let old = Db::open(dir.path(), "library.db", &LIBRARY[..1], true).unwrap();
        old.write(|c| Ok(c.execute("INSERT INTO roots (path) VALUES ('/books')", [])?)).unwrap();
        Db::library(dir.path()).unwrap();
        let copy = Connection::open(copies(dir.path()).pop().expect("a copy")).unwrap();
        assert_eq!(version(&copy).unwrap(), 1);
        let root: String = copy.query_row("SELECT path FROM roots", [], |r| r.get(0)).unwrap();
        assert_eq!(root, "/books");
    }

    /// Databases that exist would never get a change to a step that they have behind them.
    /// Add the hash of a new step here. Change one only when its step was never released.
    #[test]
    fn steps_of_an_upgrade_stay_as_they_are() {
        for (steps, known) in [
            (LIBRARY, &["e6b84d2dce4de194", "f6bf9accb63b2c09", "38bef8c1782dbd29"][..]),
            (THUMBS, &["3d3143ece4d9c4d8", "a05ce1c8b3cc0b99", "a05ce1c8b3cc0b99", "10983ae3f356a0f3"]),
            (WEB, &["971aaf62ac834398"]),
        ] {
            let hashes: Vec<_> =
                steps.iter().map(|s| blake3::hash(s.as_bytes()).to_hex()[..16].to_string()).collect();
            assert_eq!(hashes, known);
        }
    }

    #[test]
    fn first_pages_that_could_not_be_shown_are_tried_again_after_an_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let old = Db::open(dir.path(), "thumbs.db", &THUMBS[..1], false).unwrap();
        old.write(|c| Ok(c.execute("INSERT INTO thumbs VALUES (1, 1, 1, NULL), (2, 1, 1, x'ff')", [])?))
            .unwrap();
        assert_eq!(thumbs_after_upgrade(dir.path()), "2");
    }

    #[test]
    fn thumbnails_that_may_be_wrong_are_made_again_after_an_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let old = Db::open(dir.path(), "thumbs.db", &THUMBS[..2], false).unwrap();
        let store = |id: i64, image: Option<Vec<u8>>| {
            old.write(|c| Ok(c.execute("INSERT INTO thumbs VALUES (?1, 1, 1, ?2)", (id, image))?)).unwrap();
        };
        for (id, w, h, channels) in
            [(1, 300, 430, 1), (2, 300, 430, 3), (3, 300, 205, 1), (4, 293, 430, 3), (5, 430, 300, 1)]
        {
            let data = vec![200; (w * h) as usize * channels];
            store(id, Some(encode(&Pixels { w, h, channels, data }, 80).unwrap()));
        }
        // It may have failed only because PDFium could not be loaded.
        store(6, None);
        assert_eq!(thumbs_after_upgrade(dir.path()), "3,4,5");
    }

    #[test]
    fn books_named_by_long_numbers_are_in_order_after_an_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let old = Db::open(dir.path(), "library.db", &LIBRARY[..1], true).unwrap();
        let rows = "INSERT INTO books (path, name, sort_key, size, mtime, added_at) VALUES
            ('/1000000000', '1000000000', '91000000000', 0, 0, 0),
            ('/a 1', 'a 1', 'a 11', 0, 0, 0),
            ('/999999999', '999999999', '9999999999', 0, 0, 0)";
        old.write(|c| Ok(c.execute(rows, [])?)).unwrap();
        let sql = "SELECT group_concat(name) FROM (SELECT name FROM books ORDER BY sort_key)";
        let names: String =
            Db::library(dir.path()).unwrap().with(|c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap();
        assert_eq!(names, "999999999,1000000000,a 1");
    }

    /// They are stored by page number, and the order of the pages has changed.
    #[test]
    fn page_sizes_are_read_again_after_an_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let old = Db::open(dir.path(), "library.db", &LIBRARY[..2], true).unwrap();
        let row = "INSERT INTO books (path, name, sort_key, size, mtime, added_at) VALUES ('/a', 'a', 'a', 0, 0, 0)";
        old.write(|c| Ok(c.execute(row, [])?)).unwrap();
        let stamp = Stamp { size: 0, mtime: 0 };
        old.store_page_sizes(1, stamp, &[PageSize::Pixels { w: 1, h: 2 }]).unwrap();
        assert!(old.page_sizes(1, stamp).unwrap().is_some());
        assert!(Db::library(dir.path()).unwrap().page_sizes(1, stamp).unwrap().is_none());
    }

    #[test]
    fn a_failed_upgrade_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        Db::open(dir.path(), "x.db", &[V1], true).unwrap();
        let broken = "ALTER TABLE t ADD COLUMN c; nonsense";
        assert!(Db::open(dir.path(), "x.db", &[V1, V2, broken], true).is_err());
        let db = Db::open(dir.path(), "x.db", &[V1], true).unwrap();
        let columns = "SELECT group_concat(name) FROM pragma_table_info('t')";
        let columns: String = db.with(|c| Ok(c.query_row(columns, [], |r| r.get(0))?)).unwrap();
        assert_eq!(columns, "a");
    }

    #[test]
    fn a_newer_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        Db::open(dir.path(), "x.db", &[V1, V2], true).unwrap();
        assert!(Db::open(dir.path(), "x.db", &[V1], true).is_err());
    }
}
