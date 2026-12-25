//! Thumbnails of first pages, kept in a database of their own.

use std::{
    collections::{HashMap, HashSet},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::Mutex,
};

use rusqlite::{OptionalExtension, params};

use crate::{
    Error, Result, batches,
    book::{Kind, OpenOptions, PageSize, kind, open_source},
    db::{BookRow, Db, Stamp},
    error::Cancel,
    image::{Fit, View, encode, layout, resize},
    scan::examine,
    search::{BY_NAME, LISTED},
};

/// Largest size in pixels.
const SIZE: (u32, u32) = (300, 430);
const QUALITY: u8 = 80;

/// The first page as a small JPEG. A solid archive is unpacked no further than that page.
pub fn draw(book: &Path, options: &OpenOptions, cancel: &Cancel) -> Result<Vec<u8>> {
    let source = open_source(book, options)?;
    let fit = |page| {
        let view = View { w: SIZE.0, h: SIZE.1, fit: Fit::Both, allow_upscale: false };
        let at = layout(&[page], view);
        (at.w, at.h)
    };
    // The others ignore the target, and some would unpack the page twice.
    let target = if kind(book)? == Kind::Pdf { fit(source.size(0, cancel)?) } else { SIZE };
    let px = source.read(0, target, cancel)?.into_pixels()?;
    let (w, h) = fit(PageSize::Pixels { w: px.w, h: px.h });
    encode(&resize(px, w, h)?, QUALITY)
}

/// Makes all missing thumbnails in the order of the list. Books in `first` come before the others,
/// and it can change at any time. `progress` gets the number of books done and how many there are to do.
/// Returns whether there was anything to do.
pub fn make(
    db: &Db,
    thumbs: &Db,
    options: &OpenOptions,
    first: &Mutex<Vec<i64>>,
    cancel: &Cancel,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<bool> {
    let books = missing(db, thumbs)?;
    let (total, mut done) = (books.len(), 0);
    let mut order = books.iter().map(|b| b.id).collect::<Vec<_>>().into_iter();
    let mut left: HashMap<i64, BookRow> = books.into_iter().map(|b| (b.id, b)).collect();
    let next = || loop {
        let wanted = first.lock().unwrap().iter().copied().find(|id| left.contains_key(id));
        let id = wanted.or_else(|| order.next())?;
        if let Some(b) = left.remove(&id) {
            return Some(b);
        }
    };
    let work = |b: &BookRow| attempt(b, options, cancel);
    batches::run(next, work, cancel, |batch| {
        thumbs.write(|c| {
            let sql = "INSERT OR REPLACE INTO thumbs (book_id, size, mtime, image) VALUES (?1, ?2, ?3, ?4)";
            let mut q = c.prepare_cached(sql)?;
            for (b, r) in batch {
                if let Some(image) = r {
                    q.execute(params![b.id, b.stamp.size, b.stamp.mtime, image])?;
                }
            }
            Ok(())
        })?;
        done += batch.len();
        progress(done, total);
        Ok(())
    })?;
    Ok(total > 0)
}

/// `Some(None)` when the first page cannot be shown, and `None` when it is worth trying again later.
fn attempt(b: &BookRow, options: &OpenOptions, cancel: &Cancel) -> Option<Option<Vec<u8>>> {
    // An edited file gets its thumbnail after the scan that finds the change.
    if examine(&b.path).ok()? != b.stamp {
        return None;
    }
    match catch_unwind(AssertUnwindSafe(|| draw(&b.path, options, cancel))) {
        Ok(Ok(image)) => Some(Some(image)),
        Ok(Err(Error::Cancelled)) => None,
        Ok(Err(e)) if e.is_temporary() => None,
        _ => Some(None),
    }
}

fn missing(db: &Db, thumbs: &Db) -> Result<Vec<BookRow>> {
    let have: HashSet<(i64, Stamp)> = thumbs.with(|c| {
        let mut q = c.prepare("SELECT book_id, size, mtime FROM thumbs")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, Stamp { size: r.get(1)?, mtime: r.get(2)? })))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })?;
    db.with(|c| {
        let sql = format!(
            "SELECT {} FROM books WHERE {LISTED} AND status = 0 ORDER BY {BY_NAME}",
            BookRow::COLUMNS
        );
        let mut q = c.prepare(&sql)?;
        let rows = q.query_map([], BookRow::read)?;
        Ok(rows
            .filter(|r| !r.as_ref().is_ok_and(|b| have.contains(&(b.id, b.stamp))))
            .collect::<rusqlite::Result<_>>()?)
    })
}

/// What is known about the thumbnail of a book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    /// The first page cannot be shown.
    Broken,
    Missing,
}

/// In the order of `books`.
pub fn states<'a>(thumbs: &Db, books: impl IntoIterator<Item = &'a BookRow>) -> Result<Vec<State>> {
    thumbs.with(|c| {
        let sql = "SELECT image IS NOT NULL FROM thumbs WHERE book_id = ?1 AND size = ?2 AND mtime = ?3";
        let mut q = c.prepare_cached(sql)?;
        books
            .into_iter()
            .map(|b| {
                let found = q.query_row([b.id, b.stamp.size, b.stamp.mtime], |r| r.get(0)).optional()?;
                Ok(found.map_or(State::Missing, |ok| if ok { State::Ready } else { State::Broken }))
            })
            .collect()
    })
}

/// The JPEG and the stamp of the file it was made from.
pub fn read(thumbs: &Db, id: i64) -> Result<Option<(Stamp, Vec<u8>)>> {
    thumbs.with(|c| {
        let sql = "SELECT size, mtime, image FROM thumbs WHERE book_id = ?1 AND image IS NOT NULL";
        let row = |r: &rusqlite::Row| Ok((Stamp { size: r.get(0)?, mtime: r.get(1)? }, r.get(2)?));
        Ok(c.prepare_cached(sql)?.query_row([id], row).optional()?)
    })
}
