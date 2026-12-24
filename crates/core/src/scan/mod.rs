//! Finds added, changed, moved and missing books in the library folders.

mod analyze;
mod estimate;
mod walk;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

pub use analyze::{Analysis, analyze, normalize, sort_key};
pub use estimate::{Estimate, estimate};
pub use walk::{examine, is_archive_extension};

use crate::{
    Result,
    book::OpenOptions,
    db::{Db, Stamp, now},
    error::Cancel,
};

/// Raise this when more books can be read than before, so that books that failed are tried again.
const ANALYZER: i64 = 1;
const THREADS: usize = 4;
/// Books stored in one transaction. Small, so that a page turn never waits long to store its position.
const BATCH: usize = 50;
const LONGEST_BATCH: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub added: usize,
    pub changed: usize,
    pub moved: usize,
    pub missing: usize,
    pub returned: usize,
    pub unchanged: usize,
    /// Library folders that could not be read. Nothing in them was marked as missing.
    pub unreadable: Vec<String>,
    /// Names that are not UTF-8.
    pub skipped: usize,
}

impl Summary {
    pub fn has_changes(&self) -> bool {
        self.added + self.changed + self.moved + self.missing + self.returned > 0
    }
}

struct Known {
    id: i64,
    root_id: Option<i64>,
    stamp: Stamp,
    missing: bool,
    /// Could not be read by an older version.
    retry: bool,
}

struct Job {
    path: PathBuf,
    root_id: i64,
    folder: String,
    stamp: Stamp,
    /// The row to update, or `None` for a new book.
    id: Option<i64>,
}

/// `progress` gets the number of analysed books and how many there are to analyse.
pub fn scan(
    db: &Db,
    roots: &[PathBuf],
    options: &OpenOptions,
    cancel: &Cancel,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Summary> {
    let mut sum = Summary::default();
    let root_ids = store_roots(db, roots)?;
    let mut known = db.with(|c| read_known(c))?;
    let mut jobs = Vec::new();
    let mut returned = Vec::new();
    let mut adopted = Vec::new();
    // Books that were in the library but are not at their place any more, now or since an earlier scan.
    let mut gone: HashMap<String, Known> = HashMap::new();

    for (root, root_id) in roots.iter().zip(root_ids) {
        let walked = walk::walk(root, cancel)?;
        let mut here = known.extract_if(|_, k| k.root_id == Some(root_id)).collect::<HashMap<_, _>>();
        // The folder of a disk that is not mounted often exists and is empty.
        if !walked.readable || (walked.is_empty && here.values().any(|k| !k.missing)) {
            sum.unreadable.push(root.display().to_string());
            continue;
        }
        sum.skipped += walked.skipped;
        for f in walked.books {
            let path = f.path.to_str().expect("other names are skipped");
            let k = here.remove(path).or_else(|| known.remove(path));
            let Some(k) = k else {
                jobs.push(Job {
                    folder: folder_of(root, &f.path),
                    path: f.path,
                    root_id,
                    stamp: f.stamp,
                    id: None,
                });
                continue;
            };
            if k.stamp != f.stamp || k.retry || k.root_id.is_none() {
                jobs.push(Job {
                    folder: folder_of(root, &f.path),
                    path: f.path,
                    root_id,
                    stamp: f.stamp,
                    id: Some(k.id),
                });
            } else {
                sum.unchanged += 1;
                if k.root_id != Some(root_id) {
                    adopted.push((k.id, root_id, folder_of(root, &f.path)));
                }
            }
            if k.missing {
                returned.push(k.id);
            }
        }
        let unreadable = |p: &str| walked.unreadable.iter().any(|d| Path::new(p).starts_with(d));
        gone.extend(here.into_iter().filter(|(p, _)| !unreadable(p)));
    }
    cancel.check()?;

    let moves = find_moves(db, &gone, &mut jobs, cancel)?;
    let moved: HashSet<i64> = moves.iter().map(|(id, _)| *id).collect();
    let missing: Vec<i64> =
        gone.values().filter(|k| !k.missing && !moved.contains(&k.id)).map(|k| k.id).collect();
    (sum.moved, sum.missing, sum.returned) = (moves.len(), missing.len(), returned.len());
    if !(moves.is_empty() && missing.is_empty() && returned.is_empty() && adopted.is_empty()) {
        db.write(|c| {
            let time = now();
            for id in &missing {
                c.prepare_cached("UPDATE books SET missing_since = ?2 WHERE id = ?1")?
                    .execute([*id, time])?;
            }
            for id in &returned {
                c.prepare_cached("UPDATE books SET missing_since = NULL WHERE id = ?1")?.execute([id])?;
            }
            for (id, root_id, folder) in &adopted {
                c.prepare_cached("UPDATE books SET root_id = ?2, folder = ?3 WHERE id = ?1")?
                    .execute(params![id, root_id, folder])?;
            }
            for (id, j) in &moves {
                store_move(c, *id, j)?;
            }
            Ok(())
        })?;
    }
    analyze_all(db, jobs, options, cancel, &mut sum, progress)?;
    Ok(sum)
}

fn store_roots(db: &Db, roots: &[PathBuf]) -> Result<Vec<i64>> {
    db.write(|c| {
        // Books of a folder that is no longer in the settings file keep their history but are not listed.
        let paths: Vec<_> = roots.iter().map(|r| r.to_string_lossy()).collect();
        let list = serde_json::to_string(&paths).expect("plain values");
        c.execute("DELETE FROM roots WHERE path NOT IN (SELECT value FROM json_each(?1))", [list])?;
        paths
            .iter()
            .map(|p| {
                c.execute("INSERT OR IGNORE INTO roots (path) VALUES (?1)", [p])?;
                Ok(c.query_row("SELECT id FROM roots WHERE path = ?1", [p], |r| r.get(0))?)
            })
            .collect()
    })
}

fn read_known(c: &Connection) -> Result<HashMap<String, Known>> {
    let sql = "SELECT path, id, root_id, size, mtime, missing_since IS NOT NULL, status = 1 AND analyzer < ?1 FROM books";
    let mut q = c.prepare(sql)?;
    let rows = q.query_map([ANALYZER], |r| {
        let stamp = Stamp { size: r.get(3)?, mtime: r.get(4)? };
        Ok((
            r.get(0)?,
            Known { id: r.get(1)?, root_id: r.get(2)?, stamp, missing: r.get(5)?, retry: r.get(6)? },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn folder_of(root: &Path, path: &Path) -> String {
    let folder = path.strip_prefix(root).ok().and_then(Path::parent);
    folder.map_or(String::new(), |f| f.to_string_lossy().into_owned())
}

/// Takes the jobs out of `jobs` whose file is a book that is gone from its old place. Size and content must
/// match exactly one gone book, and only one new file may match it.
fn find_moves(
    db: &Db,
    gone: &HashMap<String, Known>,
    jobs: &mut Vec<Job>,
    cancel: &Cancel,
) -> Result<Vec<(i64, Job)>> {
    if gone.is_empty() || jobs.iter().all(|j| j.id.is_some()) {
        return Ok(vec![]);
    }
    let sizes: HashSet<i64> = gone.values().map(|k| k.stamp.size).collect();
    let mut old: HashMap<Vec<u8>, Vec<i64>> = HashMap::new();
    db.with(|c| {
        let mut q = c.prepare("SELECT hash FROM books WHERE id = ?1 AND hash IS NOT NULL")?;
        for k in gone.values() {
            for hash in q.query_map([k.id], |r| r.get::<_, Vec<u8>>(0))? {
                old.entry(hash?).or_default().push(k.id);
            }
        }
        Ok(())
    })?;
    let mut new: HashMap<Vec<u8>, Vec<usize>> = HashMap::new();
    for (i, j) in jobs.iter().enumerate() {
        if j.id.is_none() && sizes.contains(&j.stamp.size) {
            cancel.check()?;
            if let Ok(hash) = analyze::hash(&j.path, j.stamp.size) {
                new.entry(hash).or_default().push(i);
            }
        }
    }
    let mut pairs: Vec<(usize, i64)> = new
        .into_iter()
        .filter_map(|(hash, files)| match (&files[..], old.get(&hash).map(Vec::as_slice)) {
            ([file], Some([id])) => Some((*file, *id)),
            _ => None,
        })
        .collect();
    pairs.sort_by_key(|p| std::cmp::Reverse(p.0));
    Ok(pairs.into_iter().map(|(i, id)| (id, jobs.swap_remove(i))).collect())
}

/// The file time can differ after a copy, so derived rows get the new one instead of being made again.
fn store_move(c: &Connection, id: i64, j: &Job) -> Result<()> {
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

fn analyze_all(
    db: &Db,
    jobs: Vec<Job>,
    options: &OpenOptions,
    cancel: &Cancel,
    sum: &mut Summary,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<()> {
    let total = jobs.len();
    let queue = std::sync::Mutex::new(jobs.into_iter());
    let (tx, rx) = mpsc::sync_channel(BATCH);
    std::thread::scope(|s| {
        for _ in 0..THREADS.min(total) {
            let (queue, tx) = (&queue, tx.clone());
            s.spawn(move || {
                while !cancel.is_cancelled() {
                    let Some(j) = queue.lock().unwrap().next() else { return };
                    let a = analyze(&j.path, j.stamp, options);
                    if tx.send((j, a)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        let mut done = 0;
        while let Ok(first) = rx.recv() {
            let mut batch = vec![first];
            let until = Instant::now() + LONGEST_BATCH;
            while batch.len() < BATCH
                && let Ok(next) = rx.recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                batch.push(next);
            }
            db.write(|c| batch.iter().try_for_each(|(j, a)| store(c, j, a)))?;
            for (j, _) in &batch {
                *(if j.id.is_some() { &mut sum.changed } else { &mut sum.added }) += 1;
            }
            done += batch.len();
            progress(done, total);
        }
        cancel.check()
    })
}

fn store(c: &Connection, j: &Job, a: &Analysis) -> Result<()> {
    let name = j.path.file_name().unwrap_or_default().to_string_lossy();
    let i = &a.info;
    let text = analyze::search_text(&j.folder, &name, [&i.title, &i.series, &i.author, &i.tags]);
    // A row for the path can exist already when a book was opened by path during the scan.
    c.prepare_cached(
        "INSERT INTO books (path, root_id, folder, name, sort_key, size, mtime, hash, pages, title, series, author,
         tags, search_text, status, error, analyzer, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
         ON CONFLICT (path) DO UPDATE SET root_id = ?2, folder = ?3, size = ?6, mtime = ?7, hash = ?8, pages = ?9,
         title = ?10, series = ?11, author = ?12, tags = ?13, search_text = ?14, status = ?15, error = ?16,
         analyzer = ?17",
    )?
    .execute(params![
        j.path.to_str(),
        j.root_id,
        j.folder,
        name,
        sort_key(&name),
        j.stamp.size,
        j.stamp.mtime,
        a.hash,
        a.pages as i64,
        i.title,
        i.series,
        i.author,
        i.tags,
        text,
        a.status(),
        a.error,
        ANALYZER,
        now(),
    ])?;
    Ok(())
}
