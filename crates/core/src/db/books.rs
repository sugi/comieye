use std::path::PathBuf;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::Value;

use super::{Db, now};
use crate::{Error, Result, book::PageSize, os, scan, settings::Overrides};

/// Size and time of the file a derived value was made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stamp {
    pub size: i64,
    pub mtime: i64,
}

#[derive(Clone, Debug)]
pub struct BookRow {
    pub id: i64,
    pub path: PathBuf,
    pub name: String,
    pub title: String,
    pub stamp: Stamp,
}

impl BookRow {
    pub(crate) const COLUMNS: &str = "id, path, name, title, size, mtime";

    pub(crate) fn read(r: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            path: r.get::<_, String>(1)?.into(),
            name: r.get(2)?,
            title: r.get(3)?,
            stamp: Stamp { size: r.get(4)?, mtime: r.get(5)? },
        })
    }

    /// The title from `ComicInfo.xml`, otherwise the file name without its extension.
    pub fn display_title(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        let path = std::path::Path::new(&self.name);
        let known = path.extension().and_then(|e| e.to_str()).is_some_and(scan::is_archive_extension);
        if known {
            path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
        } else {
            self.name.clone()
        }
    }
}

impl Db {
    pub fn book(&self, id: i64) -> Result<Option<BookRow>> {
        self.with(|c| {
            let sql = format!("SELECT {} FROM books WHERE id = ?1", BookRow::COLUMNS);
            Ok(c.prepare_cached(&sql)?.query_row([id], BookRow::read).optional()?)
        })
    }

    /// Id of a book opened by path. A book that was renamed since the last scan keeps its row. One outside the library is added without a root.
    pub fn book_at(&self, path: &std::path::Path) -> Result<i64> {
        let path = os::full_path(path)?;
        let found = scan::examine(&path)?;
        let text = path.to_str().ok_or(Error::Unsupported("a file name that is not UTF-8".into()))?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.write(|c| {
            let known = c.query_row("SELECT id FROM books WHERE path = ?1", [text], |r| r.get(0)).optional()?;
            if let Some(id) = known {
                return Ok(id);
            }
            if let Some(id) = scan::moved_to(c, &path, found)? {
                return Ok(id);
            }
            c.execute(
                "INSERT INTO books (path, name, sort_key, size, mtime, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![text, name, scan::sort_key(&name), found.size, found.mtime, now()],
            )?;
            Ok(c.last_insert_rowid())
        })
    }

    /// Sizes stored at an earlier opening of the same file.
    pub fn page_sizes(&self, id: i64, stamp: Stamp) -> Result<Option<Vec<PageSize>>> {
        let stored = self.derived("page_info", "sizes", id, stamp)?;
        Ok(stored.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn store_page_sizes(&self, id: i64, stamp: Stamp, sizes: &[PageSize]) -> Result<()> {
        self.store_derived(
            "page_info",
            "sizes",
            id,
            stamp,
            &serde_json::to_string(sizes).expect("plain values"),
        )
    }

    /// A value made from the book file, or `None` when the file has changed since.
    pub(crate) fn derived(&self, table: &str, column: &str, id: i64, stamp: Stamp) -> Result<Option<String>> {
        let sql = format!("SELECT {column} FROM {table} WHERE book_id = ?1 AND size = ?2 AND mtime = ?3");
        self.with(|c| {
            Ok(c.prepare_cached(&sql)?
                .query_row(params![id, stamp.size, stamp.mtime], |r| r.get(0))
                .optional()?)
        })
    }

    pub(crate) fn store_derived(
        &self,
        table: &str,
        column: &str,
        id: i64,
        stamp: Stamp,
        value: &str,
    ) -> Result<()> {
        let sql = format!(
            "INSERT OR REPLACE INTO {table} (book_id, size, mtime, {column}) VALUES (?1, ?2, ?3, ?4)"
        );
        self.write(|c| {
            c.execute(&sql, params![id, stamp.size, stamp.mtime, value])?;
            Ok(())
        })
    }

    pub fn overrides(&self, id: i64) -> Result<Overrides> {
        self.with(|c| read_overrides(c, id))
    }

    /// `None` goes back to the global value.
    pub fn set_override(&self, id: i64, key: &str, value: Option<&Value>) -> Result<()> {
        self.write(|c| {
            match value {
                Some(v) => c.execute(
                    "INSERT OR REPLACE INTO book_settings (book_id, key, value) VALUES (?1, ?2, ?3)",
                    params![id, key, v.to_string()],
                )?,
                None => {
                    c.execute("DELETE FROM book_settings WHERE book_id = ?1 AND key = ?2", params![id, key])?
                }
            };
            Ok(())
        })
    }
}

fn read_overrides(c: &Connection, id: i64) -> Result<Overrides> {
    let mut q = c.prepare_cached("SELECT key, value FROM book_settings WHERE book_id = ?1")?;
    let rows = q.query_map([id], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
    rows.map(|r| {
        let (key, value) = r?;
        Ok((key, serde_json::from_str(&value).map_err(Error::broken)?))
    })
    .collect()
}
