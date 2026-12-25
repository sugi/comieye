//! Finds added, changed, moved and missing books in the library folders.

mod analyze;
mod estimate;
mod moves;
mod walk;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

pub use analyze::{Analysis, analyze, normalize, sort_key};
pub use estimate::{Estimate, estimate};
pub(crate) use moves::moved_to;
pub use walk::{examine, is_archive_extension};

use crate::{
    Result, batches,
    book::OpenOptions,
    db::{Db, Stamp, now},
    error::Cancel,
};

/// Raise this when more books can be read than before, so that books that failed are tried again.
const ANALYZER: i64 = 4;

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
    /// `None` for a book outside the library.
    root_id: Option<i64>,
    folder: String,
    stamp: Stamp,
    /// The row to update, or `None` for a new book.
    id: Option<i64>,
    /// The size that the file of this row had before another one took its place.
    replaced: Option<i64>,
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
    // Books of folders that are not mounted or not in the settings any more. They may have moved to another folder.
    let mut absent: Vec<(String, Known)> = Vec::new();

    for (root, root_id) in roots.iter().zip(root_ids) {
        let walked = walk::walk(root, cancel)?;
        let mut here = known.extract_if(|_, k| k.root_id == Some(root_id)).collect::<HashMap<_, _>>();
        // The folder of a disk that is not mounted often exists and is empty.
        if !walked.readable || (walked.is_empty && here.values().any(|k| !k.missing)) {
            sum.unreadable.push(root.display().to_string());
            absent.extend(here);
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
                    root_id: Some(root_id),
                    stamp: f.stamp,
                    id: None,
                    replaced: None,
                });
                continue;
            };
            if k.stamp != f.stamp || k.retry || k.root_id.is_none() {
                jobs.push(Job {
                    folder: folder_of(root, &f.path),
                    path: f.path,
                    root_id: Some(root_id),
                    stamp: f.stamp,
                    id: Some(k.id),
                    replaced: (k.stamp != f.stamp).then_some(k.stamp.size),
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

    absent.extend(known.into_iter().filter(|(_, k)| k.root_id.is_none()));
    absent.retain(|(path, _)| !Path::new(path).exists());
    let old = gone.values().chain(absent.iter().map(|(_, k)| k));
    let old = old.map(|k| moves::Old { id: k.id, size: k.stamp.size }).collect();
    let moves = moves::find(db, old, &mut jobs, cancel)?;
    let moved: HashSet<i64> = moves.iter().map(|(id, _)| *id).collect();
    let missing: Vec<i64> =
        gone.values().filter(|k| !k.missing && !moved.contains(&k.id)).map(|k| k.id).collect();
    (sum.moved, sum.missing, sum.returned) = (moves.len(), missing.len(), returned.len());
    if !(moves.is_empty() && missing.is_empty() && returned.is_empty() && adopted.is_empty()) {
        sum.missing += db.write(|c| {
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
            moves::store(c, &moves)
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

fn analyze_all(
    db: &Db,
    jobs: Vec<Job>,
    options: &OpenOptions,
    cancel: &Cancel,
    sum: &mut Summary,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<()> {
    let (total, mut done) = (jobs.len(), 0);
    // The same for all, so that books added together are listed by name.
    let added_at = now();
    let mut jobs = jobs.into_iter();
    let work = |j: &Job| analyze(&j.path, j.stamp, options);
    batches::run(
        || jobs.next(),
        work,
        cancel,
        |batch| {
            db.write(|c| batch.iter().try_for_each(|(j, a)| store(c, j, a, added_at)))?;
            for (j, _) in batch {
                *(if j.id.is_some() { &mut sum.changed } else { &mut sum.added }) += 1;
            }
            done += batch.len();
            progress(done, total);
            Ok(())
        },
    )
}

fn store(c: &Connection, j: &Job, a: &Analysis, added_at: i64) -> Result<()> {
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
        if a.try_again { 0 } else { ANALYZER },
        added_at,
    ])?;
    Ok(())
}
