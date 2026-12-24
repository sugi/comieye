//! Brightness of the pages of one stream.

use std::sync::{Arc, Once, OnceLock};

use comieye_core::{
    Result,
    book::PageSource,
    db::Db,
    error::Cancel,
    image::{Levels, Manual, Pixels},
    levels::{PageTone, page_levels, sample},
    settings::Enhance,
};

use crate::books::Open;

/// Measured pages of an open book.
pub struct Samples {
    found: OnceLock<Vec<PageTone>>,
    started: Once,
}

impl Samples {
    pub fn new(stored: Option<Vec<PageTone>>) -> Self {
        Self { found: stored.map_or_else(OnceLock::new, OnceLock::from), started: Once::new() }
    }

    /// Measures a few pages in the background, once for each open book.
    fn start(self: &Arc<Self>, open: &Open, db: &Arc<Db>) {
        let (this, db, id, stamp) = (self.clone(), db.clone(), open.id, open.stamp);
        self.started.call_once(|| {
            open.book.in_background(move |source, cancel| {
                if source.is_sequential() {
                    // Waits until every page is unpacked.
                    let _ = source.size(source.names().len() - 1, cancel);
                }
                // When nothing can be read, the next opening tries again.
                let found = sample(source, cancel).unwrap_or_default();
                if !found.is_empty()
                    && let Err(e) = db.store_page_tones(id, stamp, &found)
                {
                    eprintln!("cannot store the brightness of a book: {e}");
                }
                let _ = this.found.set(found);
            })
        });
    }
}

pub struct Correction {
    enhance: Enhance,
    samples: Arc<Samples>,
    /// Pages wait for the samples, so that the first one does not change its brightness later.
    wait: bool,
}

impl Correction {
    /// A book that was never measured is measured now, or once all its pages are unpacked.
    pub fn new(enhance: Enhance, open: &Open, db: &Arc<Db>) -> Self {
        let wait = !open.book.source().is_sequential();
        let correction = Self { enhance, samples: open.samples.clone(), wait };
        if correction.needs_levels() && correction.samples.found.get().is_none() {
            correction.samples.start(open, db);
        }
        correction
    }

    /// For a single page, without storing anything.
    pub fn once(enhance: Enhance, source: &dyn PageSource, cancel: &Cancel) -> Result<Self> {
        let mut correction = Self { enhance, samples: Arc::new(Samples::new(None)), wait: true };
        if correction.needs_levels() {
            correction.samples = Arc::new(Samples::new(Some(sample(source, cancel)?)));
        }
        Ok(correction)
    }

    fn needs_levels(&self) -> bool {
        self.enhance.enabled && self.enhance.auto_level
    }

    /// `px` is the page at its size on screen. Never reads another page.
    pub fn for_page(&self, px: &Pixels) -> (Levels, Manual) {
        let e = &self.enhance;
        if !e.enabled {
            return (Levels::NONE, Manual::default());
        }
        let manual = Manual {
            target: Levels::NONE,
            gamma: e.gamma,
            brightness: e.brightness,
            contrast: e.contrast,
            saturation: e.saturation,
            sharpness: e.sharpness,
        };
        let samples = || {
            let found = &self.samples.found;
            let found = if self.wait { Some(found.wait()) } else { found.get() };
            found.map(Vec::as_slice)
        };
        let levels = || page_levels(samples, PageTone::measure(px), e.page_adapt, e.color_pages);
        match self.needs_levels().then(levels).flatten() {
            Some(from) => {
                let target = Levels { black: e.target_black as f32, white: e.target_white as f32 };
                (from, Manual { target, ..manual })
            }
            None => (Levels::NONE, manual),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering::SeqCst},
        },
        time::{Duration, Instant},
    };

    use comieye_core::{
        book::{Book, PageData, PageSize},
        db::Stamp,
    };

    use super::*;

    const INK: u8 = 40;

    fn paper(page: usize) -> u8 {
        200 + page as u8
    }

    fn pixels(paper: u8) -> Pixels {
        let data = (0..10_000).map(|i| if i % 5 == 0 { INK } else { paper }).collect();
        Pixels { w: 100, h: 100, channels: 1, data }
    }

    /// 20 pages, each on brighter paper than the one before. Pages become available one after another.
    struct Pages {
        names: Vec<String>,
        sequential: bool,
        unpacked: AtomicUsize,
        read: Mutex<Vec<usize>>,
    }

    struct Source(Arc<Pages>);

    impl Source {
        fn wait(&self, page: usize, cancel: &Cancel) -> Result<()> {
            while self.0.unpacked.load(SeqCst) <= page {
                cancel.check()?;
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(())
        }
    }

    impl PageSource for Source {
        fn names(&self) -> &[String] {
            &self.0.names
        }

        fn read(&self, page: usize, _: (u32, u32), cancel: &Cancel) -> Result<PageData> {
            self.wait(page, cancel)?;
            self.0.read.lock().unwrap().push(page);
            Ok(PageData::Pixels(pixels(paper(page))))
        }

        fn size(&self, page: usize, cancel: &Cancel) -> Result<PageSize> {
            self.wait(page, cancel)?;
            Ok(PageSize::Pixels { w: 100, h: 100 })
        }

        fn is_sequential(&self) -> bool {
            self.0.sequential
        }
    }

    const STAMP: Stamp = Stamp { size: 1, mtime: 1 };

    struct Shelf {
        db: Arc<Db>,
        pages: Arc<Pages>,
        _dir: tempfile::TempDir,
    }

    impl Shelf {
        fn new(sequential: bool, unpacked: usize) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Arc::new(Db::library(dir.path()).unwrap());
            let row = "INSERT INTO books (id, path, name, sort_key, size, mtime, added_at) VALUES (1, 'a', 'a', '', 1, 1, 0)";
            db.write(|c| Ok(c.execute(row, [])?)).unwrap();
            let pages = Arc::new(Pages {
                names: vec!["page".into(); 20],
                sequential,
                unpacked: AtomicUsize::new(unpacked),
                read: Mutex::default(),
            });
            Self { db, pages, _dir: dir }
        }

        /// As after a restart of the program.
        fn open(&self) -> Open {
            let samples = Arc::new(Samples::new(self.db.page_tones(1, STAMP).unwrap()));
            let book = Arc::new(Book::new(Arc::new(Source(self.pages.clone())), None, |_| {}));
            Open { id: 1, stamp: STAMP, book, samples }
        }

        fn reads(&self) -> usize {
            self.pages.read.lock().unwrap().len()
        }
    }

    fn white(c: &Correction, page: usize) -> f32 {
        c.for_page(&pixels(paper(page))).0.white
    }

    /// Every page gets the same levels.
    fn whole_book() -> Enhance {
        Enhance { page_adapt: 0.0, ..Enhance::default() }
    }

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_book_is_measured_once_and_pages_need_no_other_page() {
        let shelf = Shelf::new(false, 20);
        let open = shelf.open();
        let first = Correction::new(whole_book(), &open, &shelf.db);
        let level = white(&first, 0);
        assert_eq!(shelf.reads(), 8);
        assert!((205.0..215.0).contains(&level), "{level}");
        assert_eq!(white(&first, 19), level);
        wait_until("the levels are stored", || shelf.db.page_tones(1, STAMP).unwrap().is_some());
        for open in [open, shelf.open()] {
            assert_eq!(white(&Correction::new(whole_book(), &open, &shelf.db), 5), level);
        }
        assert_eq!(shelf.reads(), 8);
    }

    #[test]
    fn nothing_is_measured_while_the_levels_are_off() {
        let shelf = Shelf::new(false, 20);
        for e in [Enhance { enabled: false, ..whole_book() }, Enhance { auto_level: false, ..whole_book() }] {
            let gamma = if e.enabled { 2.0 } else { 1.0 };
            let c = Correction::new(Enhance { gamma: 2.0, ..e }, &shelf.open(), &shelf.db);
            let expected = (Levels::NONE, Manual { gamma, ..Manual::default() });
            assert_eq!(c.for_page(&pixels(200)), expected);
        }
        assert_eq!(shelf.reads(), 0);
    }

    #[test]
    fn a_page_without_levels_gets_no_target_either() {
        let shelf = Shelf::new(false, 20);
        let e = Enhance { target_white: 240, contrast: 1.5, ..whole_book() };
        let open = shelf.open();
        let c = Correction::new(e, &open, &shelf.db);
        let color = Pixels { w: 100, h: 1, channels: 3, data: [250, 20, 20].repeat(100) };
        assert_eq!(c.for_page(&color), (Levels::NONE, Manual { contrast: 1.5, ..Manual::default() }));
        assert_eq!(c.for_page(&pixels(200)).1.target, Levels { black: 0.0, white: 240.0 });
    }

    #[test]
    fn pages_are_on_their_own_until_the_book_is_unpacked() {
        let shelf = Shelf::new(true, 3);
        let open = shelf.open();
        let c = Correction::new(whole_book(), &open, &shelf.db);
        let another = Correction::new(whole_book(), &open, &shelf.db);
        assert_eq!((white(&c, 0), white(&c, 2)), (200.0, 202.0));
        assert_eq!(shelf.reads(), 0);

        shelf.pages.unpacked.store(20, SeqCst);
        wait_until("the book is measured", || white(&c, 0) == white(&c, 19));
        assert_eq!(white(&another, 0), white(&c, 0));
        assert_eq!(shelf.reads(), 8);
        wait_until("the levels are stored", || shelf.db.page_tones(1, STAMP).unwrap().is_some());
    }

    #[test]
    fn a_book_that_is_closed_while_it_unpacks_is_let_go() {
        let shelf = Shelf::new(true, 3);
        let open = shelf.open();
        let _correction = Correction::new(whole_book(), &open, &shelf.db);
        assert!(Arc::strong_count(&shelf.pages) > 1);
        drop(open);
        wait_until("the source is dropped", || Arc::strong_count(&shelf.pages) == 1);
        assert_eq!(shelf.db.page_tones(1, STAMP).unwrap(), None);
    }
}
