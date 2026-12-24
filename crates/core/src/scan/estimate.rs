use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use super::{analyze, walk};
use crate::{
    Result,
    book::{self, Book, Kind, OpenOptions, PageSize},
    error::Cancel,
    image::{Fit, View, encode, layout, resize},
};

#[derive(Debug)]
pub struct Estimate {
    pub books: usize,
    pub measured: usize,
    /// Finding all books.
    pub walk: Duration,
    /// Reading the page list and `ComicInfo.xml` of the measured books, one after another.
    pub list: Duration,
    /// Making their thumbnails, one after another.
    pub thumbnails: Duration,
    pub failed: Vec<(PathBuf, String)>,
    /// All RAR and 7z books, not only the measured ones.
    pub archives: usize,
    /// Those of them that must be unpacked from the start.
    pub solid: usize,
    pub unreadable_archives: usize,
}

impl Estimate {
    /// Time for `books` books, with this many read at the same time.
    pub fn for_books(&self, books: usize, step: Duration, at_once: usize) -> Duration {
        step.mul_f64(books as f64 / self.measured.max(1) as f64 / at_once as f64)
    }
}

/// Reads up to `sample` books spread over the library. Nothing is stored.
pub fn estimate(
    roots: &[PathBuf],
    sample: usize,
    options: &OpenOptions,
    cancel: &Cancel,
) -> Result<Estimate> {
    let start = Instant::now();
    let mut found = Vec::new();
    for r in roots {
        found.extend(walk::walk(r, cancel)?.books);
    }
    let mut e = Estimate {
        books: found.len(),
        measured: found.len().min(sample),
        walk: start.elapsed(),
        list: Duration::ZERO,
        thumbnails: Duration::ZERO,
        failed: vec![],
        archives: 0,
        solid: 0,
        unreadable_archives: 0,
    };
    for i in 0..e.measured {
        let f = &found[i * found.len() / e.measured];
        let start = Instant::now();
        let a = analyze(&f.path, f.stamp, options);
        e.list += start.elapsed();
        let start = Instant::now();
        let error = a.error.or_else(|| first_page(&f.path, options, cancel).err().map(|e| e.to_string()));
        e.thumbnails += start.elapsed();
        e.failed.extend(error.map(|m| (f.path.clone(), m)));
    }
    for f in &found {
        cancel.check()?;
        if matches!(book::kind(&f.path), Ok(Kind::Rar | Kind::SevenZ)) {
            e.archives += 1;
            match book::open_source(&f.path, options) {
                Ok(s) => e.solid += s.is_sequential() as usize,
                Err(_) => e.unreadable_archives += 1,
            }
        }
    }
    Ok(e)
}

fn first_page(path: &std::path::Path, options: &OpenOptions, cancel: &Cancel) -> Result<()> {
    let book = Book::open(path, options)?;
    let px = book.pixels(0, (300, 400), cancel)?;
    let view = View { w: 300, h: 400, fit: Fit::Both, allow_upscale: false };
    let at = layout(&[PageSize::Pixels { w: px.w, h: px.h }], view);
    encode(&resize(px, at.w, at.h)?, 80).map(drop)
}
