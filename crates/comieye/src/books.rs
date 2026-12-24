//! Open books.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::http::StatusCode;
use comieye_core::book::{Book, OpenOptions};

use crate::error::{ApiError, ApiResult};

const KEEP_OPEN: usize = 3;

#[derive(Default)]
pub struct Books {
    paths: Vec<PathBuf>,
    /// Most recently used last.
    open: Mutex<Vec<(u64, Arc<Book>)>>,
}

impl Books {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        Self { paths, open: Mutex::default() }
    }

    pub fn path(&self, id: u64) -> ApiResult<&Path> {
        let index = id.checked_sub(1).and_then(|i| usize::try_from(i).ok());
        let path = index.and_then(|i| self.paths.get(i));
        path.map(PathBuf::as_path).ok_or(ApiError(StatusCode::NOT_FOUND, "there is no such book".into()))
    }

    /// Reads files, so call it where blocking is fine.
    pub fn get(&self, id: u64) -> ApiResult<Arc<Book>> {
        let mut open = self.open.lock().unwrap();
        let book = match open.iter().position(|(i, _)| *i == id) {
            Some(at) => open.remove(at).1,
            None => Arc::new(Book::open(self.path(id)?, &OpenOptions::default())?),
        };
        open.push((id, book.clone()));
        if open.len() > KEEP_OPEN {
            open.remove(0);
        }
        Ok(book)
    }
}

#[cfg(test)]
impl Books {
    pub fn with_open(book: Book) -> Self {
        Self { paths: vec!["test".into()], open: Mutex::new(vec![(1, Arc::new(book))]) }
    }
}
