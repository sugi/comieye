//! Scanning folders, and drawing pages and telling which ones they are.

use std::path::PathBuf;

use comieye_core::{
    Result,
    book::{Book, OpenOptions},
    db::Db,
    error::Cancel,
    image::{Levels, Manual, Pixels, RenderSpec, Rendered, render_unit},
    scan::{self, Summary},
};
use testbooks::{CODE_CELLS, code};

pub fn scan(db: &Db, roots: &[PathBuf]) -> Summary {
    scan::scan(db, roots, &OpenOptions::default(), &Cancel::default(), &mut |_, _| {}).unwrap()
}

/// Draws pages with their brightness as it is.
pub fn draw(book: &Book, unit: &[usize], spec: &RenderSpec) -> Result<Rendered> {
    let sizes = book.wait_for_sizes(book.len(), &Cancel::default())?;
    let none = |_, _: &_| (Levels::NONE, Manual::default());
    render_unit(book, unit, &sizes, spec, &none, &Cancel::default())
}

/// Reads the number of the page that starts at `x` and is `w` wide.
pub fn page_number(px: &Pixels, x: u32, w: u32) -> Option<usize> {
    let y = px.h as usize / 80;
    let at = |i: usize| x as usize + (i * 2 + 1) * w as usize / (CODE_CELLS * 2);
    let cells: Vec<bool> =
        (0..CODE_CELLS).map(|i| px.data[(y * px.w as usize + at(i)) * px.channels] < 128).collect();
    (0..4096).find(|&n| code(n)[..] == cells[..])
}
