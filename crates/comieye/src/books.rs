//! Open books.

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use comieye_core::{
    book::{Book, OpenOptions, PageSize, open_source, remove_leftovers},
    db::{BookRow, Db, Stamp},
    scan,
};

use crate::{
    correction::Samples,
    error::{ApiError, ApiResult},
};

const KEEP_OPEN: usize = 3;

#[derive(Clone)]
pub struct Open {
    pub id: i64,
    pub stamp: Stamp,
    pub book: Arc<Book>,
    pub samples: Arc<Samples>,
}

pub struct Books {
    options: OpenOptions,
    /// Most recently used last.
    open: Mutex<Vec<Open>>,
}

pub fn row(db: &Db, id: i64) -> ApiResult<BookRow> {
    db.book(id)?.ok_or(ApiError(StatusCode::NOT_FOUND, "there is no such book".into()))
}

impl Books {
    pub fn new(options: OpenOptions) -> Self {
        // In the background, because a large book takes a moment to delete.
        let temp = options.temp.clone();
        std::thread::spawn(move || remove_leftovers(&temp));
        Self { options, open: Mutex::default() }
    }

    pub fn get(&self, db: &Arc<Db>, id: i64) -> ApiResult<Arc<Book>> {
        Ok(self.open(db, id)?.book)
    }

    /// Reads files, so call it where blocking is fine.
    pub fn open(&self, db: &Arc<Db>, id: i64) -> ApiResult<Open> {
        let row = row(db, id)?;
        let mut open = self.open.lock().unwrap();
        let known = open.iter().position(|o| o.id == id).map(|at| open.remove(at));
        #[cfg(test)]
        if let Some(k) = known.as_ref().filter(|k| k.stamp == Stamp { size: 0, mtime: 0 }) {
            let k = k.clone();
            open.extend(known);
            return Ok(k);
        }
        // The file can have changed since the last scan.
        let stamp = scan::examine(&row.path).map_err(|e| match e {
            comieye_core::Error::Io(e) => {
                ApiError(StatusCode::NOT_FOUND, format!("cannot open {}: {e}", row.path.display()))
            }
            e => e.into(),
        })?;
        let found = match known {
            Some(k) if k.stamp == stamp => k,
            _ => {
                let sizes = db.page_sizes(id, stamp)?;
                let samples = Arc::new(Samples::new(db.page_tones(id, stamp)?));
                let db = db.clone();
                let store = move |sizes: Vec<PageSize>| {
                    if !sizes.contains(&PageSize::Broken)
                        && let Err(e) = db.store_page_sizes(id, stamp, &sizes)
                    {
                        eprintln!("cannot store page sizes: {e}");
                    }
                };
                let book = Arc::new(Book::new(open_source(&row.path, &self.options)?, sizes, store));
                Open { id, stamp, book, samples }
            }
        };
        open.push(found.clone());
        if open.len() > KEEP_OPEN {
            open.remove(0);
        }
        Ok(found)
    }

    /// Unpacked files go too, once no request uses them any more.
    pub fn close(&self, ids: &[i64]) {
        let closed: Vec<Open> = self.open.lock().unwrap().extract_if(.., |o| ids.contains(&o.id)).collect();
        // Deleting unpacked files takes a moment, and other books can be opened meanwhile.
        drop(closed);
    }
}

#[cfg(test)]
impl Books {
    /// A book without a file. Its row must exist too.
    pub fn with_open(book: Book) -> Self {
        let (stamp, samples) = (Stamp { size: 0, mtime: 0 }, Arc::new(Samples::new(None)));
        let open = Open { id: 1, stamp, book: Arc::new(book), samples };
        Self { options: OpenOptions::default(), open: Mutex::new(vec![open]) }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use testbooks::{tiny_pages, zip};

    use super::*;

    fn write(path: &Path, pages: usize) {
        std::fs::write(path, zip(&tiny_pages(pages, 236), false)).unwrap();
    }

    fn library(dir: &Path) -> (Arc<Db>, Books) {
        let books = Books::new(OpenOptions { temp: dir.join("unpacked") });
        (Arc::new(Db::library(&dir.join("data")).unwrap()), books)
    }

    #[test]
    fn a_book_is_opened_again_only_after_its_file_has_changed() {
        let dir = tempfile::tempdir().unwrap();
        let (db, books) = library(dir.path());
        let path = dir.path().join("a.zip");
        write(&path, 3);
        let id = db.book_at(&path).unwrap();
        let first = books.get(&db, id).unwrap();
        assert!(Arc::ptr_eq(&first, &books.get(&db, id).unwrap()));
        write(&path, 5);
        assert_eq!((first.len(), books.get(&db, id).unwrap().len()), (3, 5));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(books.get(&db, id).err().unwrap().0, StatusCode::NOT_FOUND);
    }

    #[test]
    fn the_book_that_was_not_used_for_the_longest_time_is_closed() {
        let dir = tempfile::tempdir().unwrap();
        let (db, books) = library(dir.path());
        let ids: Vec<i64> = (0..=KEEP_OPEN)
            .map(|n| {
                let path = dir.path().join(format!("{n}.zip"));
                write(&path, n + 1);
                db.book_at(&path).unwrap()
            })
            .collect();
        let (last, first) = ids.split_last().unwrap();
        for id in first.iter().chain([&first[0], last]) {
            books.get(&db, *id).unwrap();
        }
        let open: Vec<i64> = books.open.lock().unwrap().iter().map(|o| o.id).collect();
        assert_eq!(open, [&first[2..], &[first[0], *last]].concat());
    }
}
