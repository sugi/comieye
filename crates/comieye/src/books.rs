//! Open books.

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use comieye_core::{
    book::{Book, OpenOptions, PageSize, open_source, remove_leftovers},
    db::{BookRow, Db, Stamp},
    scan,
};

use crate::error::{ApiError, ApiResult};

const KEEP_OPEN: usize = 3;

struct Open {
    id: i64,
    stamp: Stamp,
    book: Arc<Book>,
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

    /// Reads files, so call it where blocking is fine.
    pub fn get(&self, db: &Arc<Db>, id: i64) -> ApiResult<Arc<Book>> {
        let row = row(db, id)?;
        let mut open = self.open.lock().unwrap();
        let known = open.iter().position(|o| o.id == id).map(|at| open.remove(at));
        #[cfg(test)]
        if let Some(k) = known.as_ref().filter(|k| k.stamp == Stamp { size: 0, mtime: 0 }) {
            let book = k.book.clone();
            open.extend(known);
            return Ok(book);
        }
        // The file can have changed since the last scan.
        let stamp = scan::examine(&row.path).map_err(|e| match e {
            comieye_core::Error::Io(e) => {
                ApiError(StatusCode::NOT_FOUND, format!("cannot open {}: {e}", row.path.display()))
            }
            e => e.into(),
        })?;
        let book = match known {
            Some(k) if k.stamp == stamp => k.book,
            _ => {
                let db = db.clone();
                let sizes = db.page_sizes(id, stamp)?;
                let store = move |sizes: Vec<PageSize>| {
                    if !sizes.contains(&PageSize::Broken)
                        && let Err(e) = db.store_page_sizes(id, stamp, &sizes)
                    {
                        eprintln!("cannot store page sizes: {e}");
                    }
                };
                Arc::new(Book::new(open_source(&row.path, &self.options)?, sizes, store))
            }
        };
        open.push(Open { id, stamp, book: book.clone() });
        if open.len() > KEEP_OPEN {
            open.remove(0);
        }
        Ok(book)
    }
}

#[cfg(test)]
impl Books {
    /// A book without a file. Its row must exist too.
    pub fn with_open(book: Book) -> Self {
        let open = Open { id: 1, stamp: Stamp { size: 0, mtime: 0 }, book: Arc::new(book) };
        Self { options: OpenOptions::default(), open: Mutex::new(vec![open]) }
    }
}
