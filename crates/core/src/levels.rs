//! Paper white and ink black of a book, measured from a few of its pages.

use std::thread;

use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    book::PageSource,
    db::{Db, Stamp},
    error::Cancel,
    image::{Levels, Pixels},
};

const SAMPLES: usize = 8;
/// Page size asked of sources that draw pages themselves.
const SAMPLE_SIZE: (u32, u32) = (800, 1200);
/// More pixels than this do not change the result.
const ENOUGH_PIXELS: usize = 250_000;
/// Share of the darkest and of the brightest pixels that may be dirt, page numbers or the edge of the scanner.
const STRAY: f32 = 0.01;
const MIN_CONTRAST: usize = 50;
/// Yellowed paper has less colour than this.
const COLOURED: u8 = 64;
const COLOUR_PAGE: f32 = 0.05;

/// What one page says about its scan.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageTone {
    pub color: bool,
    /// `None` when the page has little contrast, or is nearly blank or black.
    pub levels: Option<Levels>,
}

impl PageTone {
    pub fn measure(px: &Pixels) -> Self {
        // An odd step does not fall in line with screentones.
        let step = (px.w as usize * px.h as usize / ENOUGH_PIXELS) | 1;
        let mut counts = [0u32; 256];
        let mut coloured = 0;
        if px.channels == 1 {
            px.data.iter().step_by(step).for_each(|&v| counts[v as usize] += 1);
        } else {
            for p in px.data.as_chunks::<3>().0.iter().step_by(step) {
                counts[luma(p) as usize] += 1;
                let (low, high) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
                coloured += (high - low > COLOURED) as u32;
            }
        }
        let total: u32 = counts.iter().sum();
        Self { color: coloured as f32 > total as f32 * COLOUR_PAGE, levels: levels(&counts, total) }
    }
}

pub(crate) fn luma(p: &[u8]) -> u8 {
    ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8
}

/// Black is the most common value in the darkest quarter of the range in use, and white in the brightest.
/// Searching a larger part would find screentones on pages that have more of them than ink.
fn levels(counts: &[u32; 256], total: u32) -> Option<Levels> {
    let stray = (total as f32 * STRAY) as u32;
    let mut passed = 0;
    let darkest = (0..256).find(|&v| {
        passed += counts[v];
        passed > stray
    })?;
    passed = 0;
    let brightest = (0..256).rev().find(|&v| {
        passed += counts[v];
        passed > stray
    })?;
    let range = brightest.saturating_sub(darkest);
    if range < MIN_CONTRAST {
        return None;
    }
    // Neighbours count as well, because noise spreads one tone over several values.
    let weight = |v: usize| -> u32 {
        (-4..=4i32)
            .filter_map(|d| Some(counts.get(v.checked_add_signed(d as isize)?)? * (5 - d.unsigned_abs())))
            .sum()
    };
    let black = (0..=darkest + range / 4).max_by_key(|&v| weight(v))?;
    let white = (brightest - range / 4..256).max_by_key(|&v| weight(v))?;
    Some(Levels { black: black as f32, white: white as f32 })
}

/// Reads pages spread over the book. Pages that cannot be read are left out.
pub fn sample(source: &dyn PageSource, cancel: &Cancel) -> Result<Vec<PageTone>> {
    let count = source.names().len();
    let mut pages: Vec<usize> = (0..SAMPLES).map(|i| (2 * i + 1) * count / (2 * SAMPLES)).collect();
    pages.dedup();
    let measure = |page| Ok(PageTone::measure(&source.read(page, SAMPLE_SIZE, cancel)?.into_pixels()?));
    let tones: Vec<Result<PageTone>> = thread::scope(|s| {
        let threads: Vec<_> = pages.iter().map(|&p| s.spawn(move || measure(p))).collect();
        let lost = |_| Err(Error::Broken("the page could not be measured".into()));
        threads.into_iter().map(|t| t.join().unwrap_or_else(lost)).collect()
    });
    cancel.check()?;
    Ok(tones.into_iter().flatten().collect())
}

/// The medians of the grey pages. Colour pages count only when they may be levelled and there is nothing else.
pub fn book_levels(samples: &[PageTone], color_pages: bool) -> Option<Levels> {
    let of = |color| -> Vec<Levels> {
        samples.iter().filter(|t| t.color == color).filter_map(|t| t.levels).collect()
    };
    let mut found = of(false);
    if found.is_empty() && color_pages {
        found = of(true);
    }
    if found.is_empty() {
        return None;
    }
    let median = |value: fn(&Levels) -> f32| {
        let mut v: Vec<f32> = found.iter().map(value).collect();
        v.sort_by(f32::total_cmp);
        (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.0
    };
    Some(Levels { black: median(|l| l.black), white: median(|l| l.white) })
}

/// The levels to use for one page, or `None` to leave it as it is.
/// `samples` is asked only when they matter. It gives `None` while the book is not measured, and the page is then
/// on its own.
pub fn page_levels<'a>(
    samples: impl FnOnce() -> Option<&'a [PageTone]>,
    page: PageTone,
    page_adapt: f32,
    color_pages: bool,
) -> Option<Levels> {
    if page.color && !color_pages {
        return None;
    }
    let Some(samples) = samples() else { return page.levels };
    let book = book_levels(samples, color_pages)?;
    let Some(own) = page.levels else { return Some(book) };
    let mix = |book: f32, own: f32| book + page_adapt * (own - book);
    Some(Levels { black: mix(book.black, own.black), white: mix(book.white, own.white) })
}

impl Db {
    /// Measured at an earlier opening of the same file.
    pub fn page_tones(&self, id: i64, stamp: Stamp) -> Result<Option<Vec<PageTone>>> {
        let stored = self.derived("levels", "data", id, stamp)?;
        Ok(stored.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn store_page_tones(&self, id: i64, stamp: Stamp, tones: &[PageTone]) -> Result<()> {
        self.store_derived("levels", "data", id, stamp, &serde_json::to_string(tones).expect("plain values"))
    }
}
