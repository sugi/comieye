//! The library list: folders, sort orders and search.

use std::{collections::BTreeMap, path::Path};

use memchr::memmem::Finder;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    db::{BookRow, Db},
    scan::{normalize, sort_key},
};

/// Books that are gone, were opened by path only, or hold no pages are not in the library.
pub(crate) const LISTED: &str = "root_id IS NOT NULL AND missing_since IS NULL AND status < 2";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Term {
    text: String,
    exclude: bool,
}

/// Terms separated by spaces. `"two words"` is one term, `-term` excludes. A quote inside a word is plain text.
fn terms(search: &str) -> Vec<Term> {
    // Japanese input methods type these in full width.
    let is_quote = |c: char| matches!(c, '"' | '＂');
    let mut out = Vec::new();
    let mut rest = search.trim_start();
    while !rest.is_empty() {
        let after_minus = rest.strip_prefix(['-', '－']);
        let start = after_minus.unwrap_or(rest);
        let (text, after) = match start.strip_prefix(is_quote) {
            // The end of a quote may not be typed yet.
            Some(quoted) => quoted.split_once(is_quote).unwrap_or((quoted, "")),
            None => start.split_at(start.find(char::is_whitespace).unwrap_or(start.len())),
        };
        if !text.is_empty() {
            out.push(Term { text: normalize(text), exclude: after_minus.is_some() });
        }
        rest = after.trim_start();
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Name,
    Added,
    Read,
    Size,
}

impl Sort {
    fn column(self) -> &'static str {
        match self {
            Self::Name => "NULL",
            Self::Added => "added_at",
            Self::Read => "last_read_at",
            Self::Size => "size",
        }
    }
}

/// `books_by_name` holds all of it, so this needs no sorting.
pub(crate) const BY_NAME: &str = "sort_key, folder, id";

/// A folder below a library folder. An empty path is the library folder itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Folder {
    pub root: i64,
    pub path: String,
}

impl Folder {
    /// What the `folder` column of every book in here starts with, once it ends with a slash.
    fn prefix(&self) -> String {
        if self.path.is_empty() { String::new() } else { format!("{}/", self.path) }
    }
}

const IN_FOLDER: &str = "root_id = ?1 AND instr(folder || '/', ?2) = 1";

#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Includes the folders below it.
    pub folder: Option<Folder>,
    pub search: String,
    pub sort: Sort,
    pub descending: bool,
}

/// The rows to return.
#[derive(Clone, Debug, Default)]
pub struct Window {
    pub offset: usize,
    pub limit: usize,
    /// A book and the place where the caller has it. When it is at another place now, the window moves along.
    pub anchor: Option<(i64, usize)>,
}

#[derive(Debug)]
pub struct Entry {
    pub book: BookRow,
    pub folder: String,
    pub pages: i64,
    /// Why the book cannot be read.
    pub error: Option<String>,
    pub added_at: i64,
    pub last_read_at: Option<i64>,
}

#[derive(Debug)]
pub struct Listed {
    pub total: usize,
    /// Place of the first of `books`.
    pub offset: usize,
    /// Place of the anchor now, if it is in the list.
    pub anchor: Option<usize>,
    pub books: Vec<Entry>,
}

/// Ids of the matching books in order. Books with equal values follow each other by name.
/// Books never read come last in both directions.
fn matching(c: &Connection, query: &Query) -> Result<Vec<i64>> {
    let terms = terms(&query.search);
    let terms: Vec<_> = terms.iter().map(|t| (Finder::new(&t.text), !t.exclude)).collect();
    let sql = format!(
        "SELECT id, {}, search_text FROM books WHERE {LISTED} AND (?1 IS NULL OR {IN_FOLDER})",
        query.sort.column()
    );
    let mut q = c.prepare_cached(&sql)?;
    let folder = query.folder.as_ref();
    let mut rows = q.query((folder.map(|f| f.root), folder.map(Folder::prefix)))?;
    // The value to sort by of each matching book, at the place of its id.
    let mut keys: Vec<Option<(bool, i64)>> = Vec::new();
    while let Some(r) = rows.next()? {
        let text = r.get_ref(2)?.as_bytes().map_err(Error::broken)?;
        if terms.iter().all(|(term, wanted)| term.find(text).is_some() == *wanted) {
            let (id, value): (i64, Option<i64>) = (r.get(0)?, r.get(1)?);
            let id = id as usize;
            keys.resize(keys.len().max(id + 1), None);
            keys[id] = Some((value.is_none(), value.map_or(0, |v| if query.descending { -v } else { v })));
        }
    }
    let mut q = c.prepare_cached(&format!("SELECT id FROM books ORDER BY {BY_NAME}"))?;
    let mut rows = q.query([])?;
    let mut found = Vec::new();
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        found.extend(keys.get(id as usize).copied().flatten().map(|key| (key, id)));
    }
    if query.sort == Sort::Name && query.descending {
        found.reverse();
    }
    found.sort_by_key(|(key, _)| *key);
    Ok(found.into_iter().map(|(_, id)| id).collect())
}

pub fn list(db: &Db, query: &Query, window: &Window) -> Result<Listed> {
    db.with(|c| {
        let ids = matching(c, query)?;
        let anchor = window.anchor.and_then(|(id, _)| ids.iter().position(|i| *i == id));
        let moved = match (anchor, window.anchor) {
            (Some(now), Some((_, before))) => now as i64 - before as i64,
            _ => 0,
        };
        let offset = window.offset.saturating_add_signed(moved as isize).min(ids.len());
        let shown = &ids[offset..offset.saturating_add(window.limit).min(ids.len())];
        let sql = format!(
            "SELECT {}, folder, pages, error, added_at, last_read_at FROM books WHERE id = ?1",
            BookRow::COLUMNS
        );
        let mut q = c.prepare_cached(&sql)?;
        let books = shown
            .iter()
            .map(|id| {
                q.query_row([id], |r| {
                    Ok(Entry {
                        book: BookRow::read(r)?,
                        folder: r.get("folder")?,
                        pages: r.get("pages")?,
                        error: r.get("error")?,
                        added_at: r.get("added_at")?,
                        last_read_at: r.get("last_read_at")?,
                    })
                })
            })
            .collect::<rusqlite::Result<_>>()?;
        Ok(Listed { total: ids.len(), offset, anchor, books })
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Root {
    pub id: i64,
    pub name: String,
}

/// Library folders by the last part of their path, or by the whole path when two end alike.
pub fn roots(db: &Db) -> Result<Vec<Root>> {
    let all: Vec<(i64, String)> = db.with(|c| {
        let mut q = c.prepare_cached("SELECT id, path FROM roots ORDER BY path")?;
        Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    })?;
    let last = |path: &str| Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned());
    let name = |path: &str| {
        let alike = all.iter().filter(|(_, p)| last(p) == last(path)).count();
        last(path).filter(|_| alike == 1).unwrap_or(path.into())
    };
    Ok(all.iter().map(|(id, path)| Root { id: *id, name: name(path) }).collect())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Subfolder {
    #[serde(flatten)]
    pub folder: Folder,
    pub name: String,
    /// Includes the folders below it.
    pub books: i64,
}

/// The folders directly inside `at`. Without `at`, the library folders, or what is inside the only one.
pub fn folders(db: &Db, at: Option<&Folder>) -> Result<Vec<Subfolder>> {
    let inside = |f: &Folder| -> Result<Vec<Subfolder>> {
        let prefix = f.prefix();
        let sql =
            format!("SELECT folder, count(*) FROM books WHERE {LISTED} AND {IN_FOLDER} GROUP BY folder");
        let mut found: BTreeMap<(String, String), i64> = BTreeMap::new();
        db.with(|c| {
            let mut q = c.prepare_cached(&sql)?;
            let mut rows = q.query((f.root, &prefix))?;
            while let Some(r) = rows.next()? {
                let folder: String = r.get(0)?;
                let name = folder.get(prefix.len()..).and_then(|rest| rest.split('/').next()).unwrap_or("");
                if !name.is_empty() {
                    *found.entry((sort_key(name), name.into())).or_default() += r.get::<_, i64>(1)?;
                }
            }
            Ok(())
        })?;
        let sub = |((_, name), books): ((String, String), i64)| Subfolder {
            folder: Folder { root: f.root, path: format!("{prefix}{name}") },
            name,
            books,
        };
        Ok(found.into_iter().map(sub).collect())
    };
    if let Some(f) = at {
        return inside(f);
    }
    let whole = |r: &Root| Folder { root: r.id, path: String::new() };
    match &roots(db)?[..] {
        [only] => inside(&whole(only)),
        several => several
            .iter()
            .map(|r| {
                let query = Query { folder: Some(whole(r)), ..Default::default() };
                let books = list(db, &query, &Window::default())?.total as i64;
                Ok(Subfolder { folder: whole(r), name: r.name.clone(), books })
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(search: &str) -> Vec<String> {
        terms(search)
            .into_iter()
            .map(|t| format!("{}{}", if t.exclude { "-" } else { "+" }, t.text))
            .collect()
    }

    #[test]
    fn a_search_is_split_into_terms() {
        for (search, want) in [
            ("", &[][..]),
            ("  a  b ", &["+a", "+b"]),
            ("ＡＢ　ｶﾞ", &["+ab", "+ガ"]),
            (r#""two  words" x"#, &["+two  words", "+x"]),
            (r#"a -"two words" -B"#, &["+a", "-two words", "-b"]),
            (r#""not ended "#, &["+not ended "]),
            (r#"a "" - -"" ""#, &["+a"]),
            (r#"5"disk it's a-b --c"#, &[r#"+5"disk"#, "+it's", "+a-b", "--c"]),
            ("＂全角 引用＂ －除外", &["+全角 引用", "-除外"]),
        ] {
            assert_eq!(parsed(search), want, "{search}");
        }
    }
}
