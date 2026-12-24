use std::sync::Mutex;

use comieye_core::{
    Error, Result,
    book::{Book, OpenOptions, PageData, PageSize, PageSource},
    db::{Db, Stamp},
    error::Cancel,
    image::{Levels, Manual, Pixels, adjust, decode, resize},
    levels::{PageTone, book_levels, page_levels, sample},
};
use testbooks::{Art, Format, SMALL};

fn page(n: usize, art: Art) -> Pixels {
    decode(&testbooks::page(n, art, Format::Jpeg)).unwrap()
}

fn grey(data: Vec<u8>) -> Pixels {
    Pixels { w: 100, h: (data.len() / 100) as u32, channels: 1, data }
}

/// A page with the given share of ink.
fn inked(percent: usize, ink: u8, paper: u8) -> Pixels {
    grey((0..100_000).map(|i| if i % 100 < percent { ink } else { paper }).collect())
}

fn tone(black: f32, white: f32) -> PageTone {
    PageTone { color: false, levels: Some(Levels { black, white }) }
}

fn within(off: f32, found: Option<Levels>, ink: u8, paper: u8) -> bool {
    found.is_some_and(|l| (l.black - ink as f32).abs() <= off && (l.white - paper as f32).abs() <= off)
}

#[test]
fn ink_and_paper_of_a_page_are_found_at_every_size() {
    for (paper, ink) in [(236, 25), (250, 10), (200, 90), (150, 5), (225, 60)] {
        for n in 0..4 {
            let px = page(n, SMALL.tones(paper, ink));
            // Shrinking turns thin lines grey, so ink is found less exactly.
            let small = resize(px.clone(), px.w * 2 / 3, px.h * 2 / 3).unwrap();
            for (px, off) in [(px, 2.0), (small, 10.0)] {
                let t = PageTone::measure(&px);
                let found = !t.color && within(off, t.levels, ink, paper);
                assert!(found, "{paper}/{ink}, page {n}, width {}: {t:?}", px.w);
            }
        }
    }
}

#[test]
fn a_clean_page_is_measured_exactly() {
    assert_eq!(PageTone::measure(&inked(20, 0, 255)).levels, Some(Levels::NONE));
}

#[test]
fn a_dark_screentone_is_not_taken_for_ink() {
    let v = |i: usize| match i % 100 {
        0..5 => 20,
        5..60 => 105,
        _ => 235,
    };
    assert!(within(2.0, PageTone::measure(&grey((0..100_000).map(v).collect())).levels, 20, 235));
}

#[test]
fn pages_that_say_nothing_are_skipped() {
    for (what, px) in [
        ("blank", inked(0, 20, 235)),
        ("nearly blank", inked(1, 20, 235)),
        ("nearly black", inked(99, 20, 235)),
        ("black", inked(100, 20, 235)),
        ("low contrast", inked(50, 180, 220)),
    ] {
        assert_eq!(PageTone::measure(&px), PageTone { color: false, levels: None }, "{what}");
    }
    assert!(PageTone::measure(&inked(5, 20, 235)).levels.is_some());
}

#[test]
fn colour_pages_are_told_from_yellowed_paper() {
    assert!(PageTone::measure(&page(1, SMALL.color())).color);
    let px = page(1, SMALL.tones(230, 30));
    let data = px.data.iter().flat_map(|&v| [v, (v as f32 * 0.95) as u8, (v as f32 * 0.8) as u8]).collect();
    let t = PageTone::measure(&Pixels { channels: 3, data, ..px });
    assert!(!t.color && t.levels.is_some(), "{t:?}");
}

#[test]
fn a_book_uses_medians_so_one_odd_page_changes_nothing() {
    let usual = [tone(20.0, 230.0), tone(22.0, 232.0), tone(24.0, 234.0)];
    let with = |t| book_levels(&[usual[0], usual[1], usual[2], t], false);
    assert_eq!(book_levels(&usual, false), Some(Levels { black: 22.0, white: 232.0 }));
    assert_eq!(with(tone(22.0, 120.0)), Some(Levels { black: 22.0, white: 231.0 }));
    assert_eq!(with(PageTone { color: false, levels: None }), book_levels(&usual, false));
}

#[test]
fn colour_pages_decide_only_when_wanted_and_alone() {
    let color = PageTone { color: true, ..tone(50.0, 200.0) };
    assert_eq!(book_levels(&[color], false), None);
    assert_eq!(book_levels(&[color], true), color.levels);
    assert_eq!(book_levels(&[color, tone(20.0, 230.0)], true), tone(20.0, 230.0).levels);
    assert_eq!(book_levels(&[], true), None);
}

#[test]
fn a_page_moves_from_the_book_towards_its_own_levels() {
    let book = [tone(20.0, 200.0)];
    let page = tone(40.0, 240.0);
    for (adapt, black, white) in [(0.0, 20.0, 200.0), (0.3, 26.0, 212.0), (1.0, 40.0, 240.0)] {
        assert_eq!(page_levels(|| Some(&book), page, adapt, false), Some(Levels { black, white }));
    }
}

#[test]
fn which_pages_are_left_alone() {
    let book = [tone(20.0, 200.0)];
    let skipped = PageTone { color: false, levels: None };
    let color = PageTone { color: true, ..tone(50.0, 180.0) };
    let nothing = [skipped, color];
    assert_eq!(page_levels(|| Some(&book), skipped, 0.3, false), book[0].levels);
    assert_eq!(page_levels(|| Some(&book), color, 0.0, false), None);
    assert_eq!(page_levels(|| Some(&book), color, 0.0, true), book[0].levels);
    assert_eq!(page_levels(|| Some(&nothing), book[0], 0.3, false), None);
    assert_eq!(page_levels(|| None, book[0], 0.0, false), book[0].levels);
    assert_eq!(page_levels(|| None, skipped, 0.3, false), None);
}

/// Pages in memory. Remembers which ones were read.
struct Pages {
    names: Vec<String>,
    page: fn(usize) -> Result<Pixels>,
    read: Mutex<Vec<usize>>,
}

impl PageSource for Pages {
    fn names(&self) -> &[String] {
        &self.names
    }

    fn read(&self, page: usize, _: (u32, u32), _: &Cancel) -> Result<PageData> {
        self.read.lock().unwrap().push(page);
        (self.page)(page).map(PageData::Pixels)
    }

    fn size(&self, _: usize, _: &Cancel) -> Result<PageSize> {
        Ok(PageSize::Pixels { w: 100, h: 100 })
    }
}

fn pages(count: usize, page: fn(usize) -> Result<Pixels>) -> Pages {
    Pages { names: vec![String::new(); count], page, read: Mutex::default() }
}

#[test]
fn samples_are_spread_over_the_book() {
    for (count, expected) in [(200, 8), (9, 8), (8, 8), (3, 3), (1, 1)] {
        let book = pages(count, |_| Ok(inked(20, 20, 235)));
        assert_eq!(sample(&book, &Cancel::default()).unwrap().len(), expected);
        let mut read = book.read.into_inner().unwrap();
        read.sort();
        read.dedup();
        assert_eq!(read.len(), expected, "{count} pages");
        for part in 0..expected {
            let (from, to) = (part * count / expected, (part + 1) * count / expected);
            assert!(read.iter().any(|p| (from..=to).contains(p)), "{count} pages, part {part}: {read:?}");
        }
    }
}

#[test]
fn broken_pages_are_left_out_and_a_cancelled_reading_is_no_result() {
    let book = pages(16, |p| if p < 8 { Err(Error::NoSuchPage) } else { Ok(inked(20, 20, 235)) });
    assert_eq!(sample(&book, &Cancel::default()).unwrap(), [tone(20.0, 235.0); 4]);
    let cancel = Cancel::default();
    cancel.cancel();
    assert!(matches!(sample(&book, &cancel), Err(Error::Cancelled)));
}

#[test]
fn books_with_different_tones_look_alike_afterwards() {
    let dir = tempfile::tempdir().unwrap();
    let mut looks = Vec::new();
    for (i, (paper, ink)) in [(236, 25), (190, 80), (150, 8)].into_iter().enumerate() {
        let path = dir.path().join(format!("{i}.zip"));
        let entries = testbooks::numbered(9, SMALL.tones(paper, ink), Format::Jpeg, "jpg");
        std::fs::write(&path, testbooks::zip(&entries, false)).unwrap();
        let book = Book::open(&path, &OpenOptions::default()).unwrap();
        let samples = sample(book.source(), &Cancel::default()).unwrap();
        let mut px = book.pixels(3, (0, 0), &Cancel::default()).unwrap();
        let levels = page_levels(|| Some(&samples), PageTone::measure(&px), 0.3, false).unwrap();
        adjust(&mut px, levels, Manual { target: Levels { black: 10.0, white: 245.0 }, ..Manual::default() });
        looks.push(PageTone::measure(&px).levels);
    }
    assert!(looks.iter().all(|l| within(4.0, *l, 10, 245)), "{looks:?}");
}

#[test]
fn stored_measurements_belong_to_one_state_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.zip");
    std::fs::write(&path, testbooks::zip(&testbooks::numbered(2, SMALL, Format::Jpeg, "jpg"), false))
        .unwrap();
    let db = Db::library(dir.path()).unwrap();
    let id = db.book_at(&path).unwrap();
    let stamp = db.book(id).unwrap().unwrap().stamp;
    let tones = [tone(20.0, 235.0), PageTone { color: true, levels: None }];
    db.store_page_tones(id, stamp, &tones).unwrap();
    assert_eq!(db.page_tones(id, stamp).unwrap().unwrap(), tones);
    assert_eq!(db.page_tones(id, Stamp { mtime: stamp.mtime + 1, ..stamp }).unwrap(), None);
}

fn adjusted(data: &[u8], channels: usize, levels: Levels, manual: Manual) -> Vec<u8> {
    let w = (data.len() / channels) as u32;
    let mut px = Pixels { w, h: 1, channels, data: data.to_vec() };
    adjust(&mut px, levels, manual);
    px.data
}

#[test]
fn ink_and_paper_get_the_target_values() {
    let from = Levels { black: 50.0, white: 200.0 };
    assert_eq!(adjusted(&[0, 50, 125, 200, 255], 1, from, Manual::default()), [0, 0, 128, 255, 255]);
    let target = Manual { target: Levels { black: 20.0, white: 240.0 }, ..Manual::default() };
    assert_eq!(adjusted(&[0, 50, 125, 200, 255], 1, from, target), [20, 20, 130, 240, 240]);
}

#[test]
fn each_manual_value_does_what_its_name_says() {
    let run = |data: &[u8], channels, m| adjusted(data, channels, Levels::NONE, m);
    let d = Manual::default();
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(run(&all, 1, d), all);
    assert_eq!(run(&[0, 64, 255], 1, Manual { gamma: 2.0, ..d }), [0, 128, 255]);
    assert_eq!(run(&[0, 100, 255], 1, Manual { brightness: 0.5, ..d }), [0, 50, 128]);
    assert_eq!(run(&[0, 100, 128, 255], 1, Manual { contrast: 2.0, ..d }), [0, 73, 129, 255]);
    let grey = run(&[200, 100, 50], 3, Manual { saturation: 0.0, ..d });
    assert!(grey[0] == grey[1] && grey[1] == grey[2] && (110..130).contains(&grey[0]), "{grey:?}");
    let strong = run(&[200, 100, 50], 3, Manual { saturation: 1.5, ..d });
    assert!(strong[0] > 200 && strong[1] < 100 && strong[2] < 50, "{strong:?}");
}

#[test]
fn sharpness_changes_edges_and_nothing_else() {
    let step = |x: usize| if x % 100 < 50 { 80 } else { 160 };
    let edge = |sharpness| {
        let mut px = grey((0..10_000).map(step).collect());
        adjust(&mut px, Levels::NONE, Manual { sharpness, ..Manual::default() });
        px.data[5000..5100].to_vec()
    };
    let (soft, same, sharp) = (edge(0.0), edge(1.0), edge(2.0));
    assert!(soft[49] > same[49] && soft[50] < same[50]);
    assert!(sharp[49] < same[49] && sharp[50] > same[50]);
    for row in [soft, sharp] {
        assert_eq!((row[0], row[20], row[80], row[99]), (80, 80, 160, 160));
    }
}
