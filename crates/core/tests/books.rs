use std::{
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use comieye_core::{
    Error, Result,
    book::{Book, OpenOptions, PageData, PageSize, PageSource},
    error::Cancel,
    image::{Fit, Levels, Manual, Pixels, RenderSpec, Rendered, View, decode, render_unit, size},
    units::{Pairing, units},
};
use testbooks::{CODE_CELLS, SMALL, code};

fn set() -> PathBuf {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let d = tempfile::tempdir().unwrap();
        testbooks::write_set(d.path()).unwrap();
        d
    });
    dir.path().into()
}

fn open(name: &str) -> Result<Book> {
    Book::open(&set().join(name), &OpenOptions { temp: set().join("unpacked") })
}

fn page_number(px: &Pixels, x: u32, w: u32) -> Option<usize> {
    let y = px.h as usize / 80;
    let at = |i: usize| x as usize + (i * 2 + 1) * w as usize / (CODE_CELLS * 2);
    let cells: Vec<bool> =
        (0..CODE_CELLS).map(|i| px.data[(y * px.w as usize + at(i)) * px.channels] < 128).collect();
    (0..4096).find(|&n| code(n)[..] == cells[..])
}

const VIEW: View = View { w: 1600, h: 800, fit: Fit::Both, allow_upscale: false };
const SPEC: RenderSpec = RenderSpec { view: VIEW, rtl: true, quality: 90, scale: 1.0, turns: 0 };

/// Draws pages with their brightness as it is.
fn draw(book: &Book, unit: &[usize], spec: &RenderSpec) -> Result<Rendered> {
    let sizes = book.wait_for_sizes(book.len(), &Cancel::default())?;
    let none = |_, _: &_| (Levels::NONE, Manual::default());
    render_unit(book, unit, &sizes, spec, &none, &Cancel::default())
}

type Shown = (Vec<(usize, Option<String>)>, Pixels);

fn show(book: &Book, unit: &[usize], view: View, rtl: bool) -> Result<Shown> {
    let r = draw(book, unit, &RenderSpec { view, rtl, ..SPEC })?;
    let px = decode(&r.jpeg)?;
    assert_eq!((px.w, px.h), (r.layout.w, r.layout.h));
    for ((page, error), at) in r.pages.iter().zip(&r.layout.pages) {
        if error.is_none() {
            assert_eq!(page_number(&px, at.x, at.w), Some(*page));
        }
    }
    Ok((r.pages, px))
}

#[test]
fn every_page_of_every_kind_is_the_expected_one() {
    for (name, count) in [
        ("jpeg-grey.zip", 9),
        ("jpeg-color.cbz", 8),
        ("png.zip", 6),
        ("bmp-grey.zip", 6),
        ("bmp-color.zip", 6),
        ("webp-lossless.zip", 6),
        ("webp-lossy.zip", 6),
        ("wide-page.zip", 10),
        ("natural-order.zip", 12),
        ("wrong-extension.zip", 3),
        ("folder book", 5),
        ("packed-solid-rar4.rar", 5),
        ("packed-solid-rar5.rar", 5),
    ] {
        let book = open(name).unwrap();
        assert_eq!(book.len(), count, "{name}");
        for p in 0..count {
            let (pages, _) = show(&book, &[p], VIEW, true).unwrap();
            assert_eq!(pages, [(p, None)], "{name}");
        }
    }
}

#[test]
fn the_first_page_of_a_pair_is_on_the_right_in_a_right_to_left_book() {
    let book = open("jpeg-grey.zip").unwrap();
    let order = |rtl| show(&book, &[1, 2], VIEW, rtl).unwrap().0.into_iter().map(|p| p.0).collect::<Vec<_>>();
    assert_eq!(order(true), [2, 1]);
    assert_eq!(order(false), [1, 2]);
}

#[test]
fn a_shorter_page_is_joined_at_half_the_height() {
    let dir = tempfile::tempdir().unwrap();
    // Multiples of 16, so that no block of the JPEG holds two colours.
    let (tall, short) = ((96, 208, vec![60]), (80, 112, vec![200, 40, 90]));
    for (name, (w, h, color)) in [("1.png", &tall), ("2.png", &short)] {
        let png = testbooks::encode(&color.repeat(w * h), *w, *h, color.len(), testbooks::Format::Png);
        std::fs::write(dir.path().join(name), png).unwrap();
    }
    let book = Book::open(dir.path(), &OpenOptions::default()).unwrap();
    let view = View { fit: Fit::Original, ..VIEW };
    for (rtl, tall_at, short_at) in [(false, 0, 96), (true, 80, 0)] {
        let px = decode(&draw(&book, &[0, 1], &RenderSpec { view, rtl, ..SPEC }).unwrap().jpeg).unwrap();
        assert_eq!((px.w, px.h, px.channels), (176, 208, 3));
        for (i, got) in px.data.as_chunks::<3>().0.iter().enumerate() {
            let (x, y) = (i % 176, i / 176);
            let want = match () {
                _ if (tall_at..tall_at + 96).contains(&x) => [60; 3],
                _ if (short_at..short_at + 80).contains(&x) && (48..160).contains(&y) => [200, 40, 90],
                _ => [0; 3],
            };
            assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 6), "{got:?} at {x},{y}, not {want:?}");
        }
    }
}

#[test]
fn a_smaller_image_keeps_the_places_on_screen() {
    let book = open("jpeg-grey.zip").unwrap();
    let at_scale = |scale| draw(&book, &[1, 2], &RenderSpec { quality: 60, scale, ..SPEC }).unwrap();
    let (full, small) = (at_scale(1.0), at_scale(0.5));
    assert_eq!(small.layout, full.layout);
    let px = decode(&small.jpeg).unwrap();
    assert_eq!((px.w, px.h), (full.layout.w.div_ceil(2), full.layout.h / 2));
    for (at, page) in full.layout.pages.iter().zip([2, 1]) {
        assert_eq!(page_number(&px, at.x / 2, at.w / 2), Some(page));
    }
}

#[test]
fn turned_pages_fit_the_window_and_show_the_same_pixels() {
    let book = open("jpeg-grey.zip").unwrap();
    let turned = |view, turns| draw(&book, &[1, 2], &RenderSpec { view, turns, ..SPEC }).unwrap();
    let on_its_side = View { w: VIEW.h, h: VIEW.w, ..VIEW };
    for (view, turns) in [(on_its_side, 1), (VIEW, 2), (on_its_side, 3)] {
        let r = turned(view, turns);
        let mut px = decode(&r.jpeg).unwrap();
        assert_eq!((px.w, px.h), (r.layout.w, r.layout.h));
        assert!(px.w <= view.w && px.h <= view.h);
        for at in &r.layout.pages {
            assert!(at.x + at.w <= px.w && at.y + at.h <= px.h, "{at:?}");
        }
        for _ in 0..turns {
            // A quarter turn back to the left.
            let (w, h) = (px.w as usize, px.h as usize);
            let data =
                (0..w).rev().flat_map(|x| (0..h).map(move |y| y * w + x)).map(|i| px.data[i]).collect();
            px = Pixels { w: px.h, h: px.w, channels: 1, data };
        }
        let upright = turned(VIEW, 0).layout;
        assert_eq!((px.w, px.h), (upright.w, upright.h));
        for (at, page) in upright.pages.iter().zip([2, 1]) {
            assert_eq!(page_number(&px, at.x, at.w), Some(page), "{turns} turns");
        }
    }
    let by_width = turned(View { w: 300, h: 100, fit: Fit::Width, allow_upscale: false }, 1);
    assert_eq!(by_width.layout.w, 300);
}

#[test]
fn a_broken_page_reports_an_error_and_the_others_still_show() {
    let book = open("broken-page.zip").unwrap();
    let (pages, _) = show(&book, &[1, 2], VIEW, true).unwrap();
    assert!(pages[0].1.as_ref().unwrap().contains("not an image"), "{pages:?}");
    assert_eq!(pages[1], (1, None));
    assert!(show(&book, &[2], VIEW, true).unwrap().0[0].1.is_some());
    assert_eq!(show(&book, &[3], VIEW, true).unwrap().0, [(3, None)]);
}

#[test]
fn a_page_that_claims_a_huge_size_is_refused() {
    let book = open("huge-page.zip").unwrap();
    let (pages, _) = show(&book, &[1], VIEW, true).unwrap();
    assert!(pages[0].1.as_ref().unwrap().contains("too large"), "{pages:?}");
    assert_eq!(show(&book, &[2], VIEW, true).unwrap().0, [(2, None)]);
}

#[test]
fn a_page_with_an_extremely_long_side_is_refused() {
    let png = |w: u32, h: u32| {
        let ihdr = [&b"IHDR"[..], &w.to_be_bytes(), &h.to_be_bytes(), &[8, 0, 0, 0, 0]].concat();
        let crc = crc32fast::hash(&ihdr).to_be_bytes();
        [&b"\x89PNG\r\n\x1a\n\0\0\0\x0d"[..], &ihdr, &crc].concat()
    };
    for (w, h) in [(1, 100_000_000), (100_000_000, 1)] {
        assert!(matches!(decode(&png(w, h)), Err(Error::TooLarge(_))), "{w}x{h}");
    }
    // A long strip is a page. This one only lacks its pixels.
    assert!(matches!(decode(&png(800, 120_000)), Err(Error::Broken(_))));
}

#[test]
fn an_archive_that_unpacks_to_a_huge_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bomb.zip");
    let zeros = vec![0; comieye_core::book::MAX_PAGE_BYTES as usize + 1];
    std::fs::write(&path, testbooks::zip(&[("1.jpg".into(), zeros)], true)).unwrap();
    let book = Book::open(&path, &OpenOptions::default()).unwrap();
    let r = book.pixels(0, (1, 1), &Cancel::default());
    assert!(matches!(r, Err(Error::TooLarge(_))));
}

#[test]
fn files_that_are_not_books() {
    assert!(matches!(open("not-a-zip.zip"), Err(Error::NotABook)));
    assert!(matches!(open("missing.zip"), Err(Error::Io(_))));
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(Book::open(dir.path(), &OpenOptions::default()), Err(Error::NotABook)));
}

#[test]
fn sizes_come_from_image_headers() {
    let book = open("wide-page.zip").unwrap();
    let sizes = book.wait_for_sizes(10, &Cancel::default()).unwrap();
    assert_eq!(sizes[4], PageSize::Pixels { w: 1200, h: 880 });
    assert_eq!(sizes[5], PageSize::Pixels { w: SMALL.w as u32, h: SMALL.h as u32 });
}

#[test]
fn the_size_of_a_jpeg_can_come_after_long_metadata() {
    let page = testbooks::page(0, SMALL, testbooks::Format::Jpeg);
    let segment = [&[0xff, 0xe1, 0xff, 0xff][..], &[0; 0xfffd]].concat();
    let page = [&page[..2], &segment.repeat(3), &page[2..]].concat();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.zip");
    std::fs::write(&path, testbooks::zip(&[("1.jpg".into(), page)], false)).unwrap();
    let book = Book::open(&path, &OpenOptions::default()).unwrap();
    let sizes = book.wait_for_sizes(1, &Cancel::default()).unwrap();
    assert_eq!(sizes, [PageSize::Pixels { w: SMALL.w as u32, h: SMALL.h as u32 }]);
}

#[test]
fn original_size_keeps_every_pixel() {
    let book = open("pixel-pattern.zip").unwrap();
    let px = book.pixels(2, (0, 0), &Cancel::default()).unwrap();
    assert_eq!(&px.data[..4], [0, 255, 0, 255]);
    let view = View { fit: Fit::Original, ..VIEW };
    let shown = decode(&draw(&book, &[2], &RenderSpec { view, ..SPEC }).unwrap().jpeg).unwrap();
    assert_eq!((shown.w, shown.h), (1000, 1400));
    let off = shown.data.iter().zip(&px.data).filter(|(a, b)| a.abs_diff(**b) > 60).count();
    assert_eq!(off, 0);
}

#[test]
fn transparent_parts_are_white() {
    let mut bytes = Vec::new();
    let mut e = png::Encoder::new(&mut bytes, 2, 1);
    e.set_color(png::ColorType::GrayscaleAlpha);
    e.write_header().unwrap().write_image_data(&[0, 0, 0, 255]).unwrap();
    let px = decode(&bytes).unwrap();
    assert_eq!((px.channels, px.data), (1, vec![255, 0]));
}

#[test]
fn grey_stored_as_rgb_becomes_one_channel() {
    let encode = |px: &[u8]| testbooks::encode(px, 2, 1, 3, testbooks::Format::Png);
    assert_eq!(decode(&encode(&[9, 10, 11, 200, 201, 199])).unwrap().data, [10, 201]);
    assert_eq!(decode(&encode(&[9, 10, 11, 200, 180, 199])).unwrap().channels, 3);
    let page = testbooks::page(1, SMALL, testbooks::Format::WebpLossy);
    assert_eq!(decode(&page).unwrap().channels, 1);
}

#[test]
fn size_needs_only_the_start_of_a_file() {
    let page = testbooks::page(3, SMALL, testbooks::Format::Jpeg);
    assert_eq!(size(&page[..2000]).unwrap(), (600, 880));
    assert!(size(&page[..10]).is_err());
}

/// Pages become available one at a time, like in a solid archive.
struct Slow {
    names: Vec<String>,
    unpacked: AtomicUsize,
}

impl Slow {
    fn wait(&self, page: usize, cancel: &Cancel) -> Result<()> {
        while self.unpacked.load(Ordering::SeqCst) <= page {
            cancel.check()?;
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
}

impl PageSource for Slow {
    fn names(&self) -> &[String] {
        &self.names
    }

    fn read(&self, page: usize, _: (u32, u32), cancel: &Cancel) -> Result<PageData> {
        self.wait(page, cancel)?;
        Ok(PageData::Encoded(testbooks::page(page, SMALL, testbooks::Format::Jpeg)))
    }

    fn size(&self, page: usize, cancel: &Cancel) -> Result<PageSize> {
        self.wait(page, cancel)?;
        Ok(PageSize::Pixels { w: 600, h: 880 })
    }

    fn is_sequential(&self) -> bool {
        true
    }
}

#[test]
fn a_book_that_is_still_unpacking() {
    let names = (0..6).map(|i| format!("{i}.jpg")).collect();
    let source = Arc::new(Slow { names, unpacked: AtomicUsize::new(3) });
    let book = Book::new(source.clone(), None, |_| {});
    let now = Cancel::default();
    let sizes = book.wait_for_sizes(3, &now).unwrap();
    assert_eq!(sizes.len(), 3);
    let spread = Pairing { spread: true, shift: false };
    let first = units(&sizes, book.len(), spread);
    assert_eq!((first.list.clone(), first.complete), (vec![vec![0], vec![1, 2]], false));

    let cancel = Cancel::default();
    std::thread::scope(|s| {
        let waiting = s.spawn(|| book.pixels(5, (1, 1), &cancel));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!waiting.is_finished());
        cancel.cancel();
        assert!(matches!(waiting.join().unwrap(), Err(Error::Cancelled)));
    });

    source.unpacked.store(6, Ordering::SeqCst);
    let all = units(&book.wait_for_sizes(6, &now).unwrap(), 6, spread);
    assert!(all.complete && all.list.starts_with(&first.list));
    assert!(book.pixels(5, (1, 1), &now).is_ok());
}
