//! Books whose file was moved or renamed keep their row, and with it their history and settings.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OptionalExtension, params};

use super::{Job, analyze, sort_key};
use crate::{
    Result,
    db::{Db, Stamp, now},
    error::Cancel,
};

/// A row whose file may be somewhere else now.
pub struct Old {
    pub id: i64,
    pub size: i64,
}

enum Place {
    /// A file that is new, or that replaced the one of a row.
    Job(usize),
    /// A file that got a row of its own before the old file was gone, such as in a move between two disks.
    Row(Job),
}

/// Takes the jobs out of `jobs` whose file is a book of `old`, and returns them with the id of that book.
/// Size and content must match exactly one old book, and only one file may match it.
pub fn find(db: &Db, mut old: Vec<Old>, jobs: &mut Vec<Job>, cancel: &Cancel) -> Result<Vec<(i64, Job)>> {
    old.extend(jobs.iter().filter_map(|j| Some(Old { id: j.id?, size: j.replaced? })));
    if old.is_empty() {
        return Ok(vec![]);
    }
    let size_of: HashMap<i64, i64> = old.iter().map(|o| (o.id, o.size)).collect();
    let sizes: HashSet<i64> = size_of.values().copied().collect();
    let used = db.with(|c| used(c))?;
    let hashes: HashMap<i64, Vec<u8>> = db.with(|c| {
        let mut q = c.prepare("SELECT hash FROM books WHERE id = ?1 AND hash IS NOT NULL")?;
        let mut out = HashMap::new();
        for o in &old {
            if let Some(hash) = q.query_row([o.id], |r| r.get(0)).optional()? {
                out.insert(o.id, hash);
            }
        }
        Ok(out)
    })?;

    let mut places: HashMap<Vec<u8>, Vec<Place>> = HashMap::new();
    let mut in_place = HashSet::new();
    for (i, j) in jobs.iter().enumerate() {
        let is_candidate = j.id.is_none() || j.replaced.is_some();
        if !is_candidate || !sizes.contains(&j.stamp.size) {
            continue;
        }
        cancel.check()?;
        let hash = analyze::hash(&j.path, j.stamp.size).ok();
        match (j.id, hash) {
            (Some(id), None) => _ = in_place.insert(id),
            (Some(id), Some(h)) if hashes.get(&id) == Some(&h) => _ = in_place.insert(id),
            (_, Some(h)) => places.entry(h).or_default().push(Place::Job(i)),
            (None, None) => {}
        }
    }
    let mut by_hash: HashMap<&[u8], Vec<i64>> = HashMap::new();
    for o in old.iter().filter(|o| !in_place.contains(&o.id)) {
        if let Some(h) = hashes.get(&o.id) {
            by_hash.entry(h).or_default().push(o.id);
        }
    }
    let busy: HashSet<i64> = old.iter().map(|o| o.id).chain(jobs.iter().filter_map(|j| j.id)).collect();
    db.with(|c| {
        for (hash, ids) in by_hash.iter().filter(|(_, ids)| ids.iter().any(|id| used.contains(id))) {
            for (id, j) in twins(c, size_of[&ids[0]], hash)? {
                if !ids.contains(&id) && !busy.contains(&id) && !used.contains(&id) {
                    places.entry(hash.to_vec()).or_default().push(Place::Row(j));
                }
            }
        }
        Ok(())
    })?;

    let (mut found, mut taken) = (Vec::new(), Vec::new());
    for (hash, mut here) in places {
        let Some(id) = by_hash.get(&hash[..]).and_then(|ids| only(ids, &used)) else { continue };
        let (Some(place), true) = (here.pop(), here.is_empty()) else { continue };
        match place {
            Place::Row(j) => found.push((id, j)),
            // An edited book keeps its row, unless history shows that the file is another book.
            Place::Job(i) if jobs[i].id.is_none() || used.contains(&id) => taken.push((i, id)),
            Place::Job(_) => {}
        }
    }
    taken.sort_by_key(|t| std::cmp::Reverse(t.0));
    found.extend(taken.into_iter().map(|(i, id)| (id, jobs.swap_remove(i))));
    let moved: HashSet<i64> = found.iter().map(|f| f.0).collect();
    for j in jobs {
        // The row of this path goes with its old file.
        if j.id.is_some_and(|id| moved.contains(&id)) {
            j.id = None;
        }
    }
    Ok(found)
}

/// Of several rows with the same content, the one with history is meant.
fn only(ids: &[i64], used: &HashSet<i64>) -> Option<i64> {
    if let [id] = ids {
        return Some(*id);
    }
    let mut with_history = ids.iter().filter(|id| used.contains(id));
    with_history.next().copied().filter(|_| with_history.next().is_none())
}

/// Books with history or settings of their own.
fn used(c: &Connection) -> Result<HashSet<i64>> {
    let sql = "SELECT book_id FROM sessions UNION SELECT book_id FROM positions UNION SELECT book_id FROM book_settings";
    let mut q = c.prepare(sql)?;
    let ids = q.query_map([], |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// Listed books with the same content.
fn twins(c: &Connection, size: i64, hash: &[u8]) -> Result<Vec<(i64, Job)>> {
    let mut q = c.prepare_cached(
        "SELECT id, path, root_id, folder, size, mtime FROM books
         WHERE size = ?1 AND hash = ?2 AND root_id IS NOT NULL AND missing_since IS NULL",
    )?;
    let rows = q.query_map(params![size, hash], |r| {
        let job = Job {
            path: PathBuf::from(r.get::<_, String>(1)?),
            root_id: r.get(2)?,
            folder: r.get(3)?,
            stamp: Stamp { size: r.get(4)?, mtime: r.get(5)? },
            id: None,
            replaced: None,
        };
        Ok((r.get(0)?, job))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Returns how many other books are missing now, because a moved one has replaced their file.
pub fn store(c: &Connection, moves: &[(i64, Job)]) -> Result<usize> {
    let mut missing = 0;
    // Books can have changed names with each other, and a path belongs to one row only.
    for (id, _) in moves {
        c.execute("UPDATE books SET path = 'moving ' || id WHERE id = ?1", [id])?;
    }
    let used = if moves.is_empty() { HashSet::new() } else { used(c)? };
    for (id, j) in moves {
        let there: Option<(i64, bool)> = c
            .query_row("SELECT id, root_id IS NULL FROM books WHERE path = ?1", [j.path.to_str()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let id = match there {
            Some((there, opened_by_path)) if opened_by_path || !used.contains(&there) => {
                merge(c, *id, there)?;
                there
            }
            Some((there, _)) => {
                let sql = "UPDATE books SET path = path || ' (replaced ' || id || ')',
                    missing_since = IFNULL(missing_since, ?2) WHERE id = ?1";
                c.execute(sql, [there, now()])?;
                missing += 1;
                *id
            }
            None => *id,
        };
        store_one(c, id, j)?;
    }
    Ok(missing)
}

/// Joins the history of `old` to `keep`, whose id a reader may be using at the moment.
fn merge(c: &Connection, old: i64, keep: i64) -> Result<()> {
    const FROM_FILE: &str =
        "size, mtime, hash, pages, title, series, author, tags, status, error, analyzer, added_at";
    let sql = format!(
        "UPDATE books SET ({FROM_FILE}) = (SELECT {FROM_FILE} FROM books WHERE id = ?1),
         last_read_at = NULLIF(MAX(IFNULL(last_read_at, 0),
             (SELECT IFNULL(last_read_at, 0) FROM books WHERE id = ?1)), 0) WHERE id = ?2"
    );
    c.execute(&sql, [old, keep])?;
    for table in ["sessions", "positions", "book_settings", "page_info", "levels"] {
        c.execute(&format!("UPDATE OR IGNORE {table} SET book_id = ?2 WHERE book_id = ?1"), [old, keep])?;
    }
    c.execute("DELETE FROM books WHERE id = ?1", [old])?;
    Ok(())
}

/// The file time can differ after a copy, so derived rows get the new one instead of being made again.
fn store_one(c: &Connection, id: i64, j: &Job) -> Result<()> {
    let old: i64 = c.query_row("SELECT mtime FROM books WHERE id = ?1", [id], |r| r.get(0))?;
    let name = j.path.file_name().unwrap_or_default().to_string_lossy();
    let info: (String, String, String, String) =
        c.query_row("SELECT title, series, author, tags FROM books WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
    let text = analyze::search_text(&j.folder, &name, [&info.0, &info.1, &info.2, &info.3]);
    c.execute(
        "UPDATE books SET root_id = ?2, path = ?3, folder = ?4, name = ?5, sort_key = ?6, search_text = ?7,
         mtime = ?8, missing_since = NULL WHERE id = ?1",
        params![id, j.root_id, j.path.to_str(), j.folder, name, sort_key(&name), text, j.stamp.mtime],
    )?;
    for table in ["page_info", "levels"] {
        let sql = format!("UPDATE {table} SET mtime = ?2 WHERE book_id = ?1 AND mtime = ?3");
        c.execute(&sql, [id, j.stamp.mtime, old])?;
    }
    Ok(())
}

/// For a file that has no row yet: the book that was moved there since the last scan.
pub fn moved_to(c: &Connection, path: &Path, stamp: Stamp) -> Result<Option<i64>> {
    let known: bool =
        c.query_row("SELECT EXISTS (SELECT 1 FROM books WHERE size = ?1)", [stamp.size], |r| r.get(0))?;
    if !known {
        return Ok(None);
    }
    let Ok(hash) = analyze::hash(path, stamp.size) else { return Ok(None) };
    let mut q = c.prepare("SELECT id, path FROM books WHERE size = ?1 AND hash = ?2")?;
    let rows = q.query_map(params![stamp.size, hash], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
    let rows = rows.collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
    let gone: Vec<i64> = rows.into_iter().filter(|r| !Path::new(&r.1).exists()).map(|r| r.0).collect();
    let Some(id) = only(&gone, &used(c)?) else { return Ok(None) };
    let job =
        Job { path: path.into(), root_id: None, folder: String::new(), stamp, id: None, replaced: None };
    store_one(c, id, &job)?;
    Ok(Some(id))
}
