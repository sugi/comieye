use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use comieye_core::{
    Error, Result,
    book::{self, MAX_PAGE_BYTES, OpenOptions, PageData, PageSize, PageSource, open_source},
    error::Cancel,
    scan,
};
use testbooks::{Entry, rar, sevenz};

struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap() }
    }

    fn temp(&self) -> PathBuf {
        self.dir.path().join("cache/unpacked")
    }

    fn unpacked(&self) -> Vec<PathBuf> {
        fs::read_dir(self.temp()).map_or(vec![], |d| d.map(|e| e.unwrap().path()).collect())
    }

    fn options(&self) -> OpenOptions {
        OpenOptions { temp: self.temp() }
    }

    fn open(&self, name: &str, bytes: &[u8]) -> Result<Arc<dyn PageSource>> {
        let path = self.dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        open_source(&path, &self.options())
    }
}

/// The same files as each kind of archive: name, whether it is solid, contents.
fn kinds(entries: &[Entry]) -> [(&'static str, bool, Vec<u8>); 4] {
    [
        ("本 plain.rar", false, rar::rar(entries, Default::default())),
        ("本 solid.rar", true, rar::rar(entries, rar::SOLID)),
        ("本 plain.7z", false, sevenz::sevenz(entries, Default::default())),
        ("本 solid.7z", true, sevenz::sevenz(entries, sevenz::SOLID)),
    ]
}

fn read(book: &dyn PageSource, page: usize) -> Result<Vec<u8>> {
    match book.read(page, (1, 1), &Cancel::default())? {
        PageData::Encoded(b) => Ok(b),
        PageData::Pixels(_) => panic!("archives give files"),
    }
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn image(w: usize) -> Vec<u8> {
    testbooks::encode(&vec![200; w * 10], w, 10, 1, testbooks::Format::Png)
}

/// Pages with widths 1, 2, 3 and so on.
fn small_pages(n: usize) -> Vec<Entry> {
    (1..=n).map(|w| (format!("{w}.png"), image(w))).collect()
}

fn widths(book: &dyn PageSource) -> Vec<Option<u32>> {
    let size = |p| match book.size(p, &Cancel::default()) {
        Ok(PageSize::Pixels { w, .. }) => Some(w),
        _ => None,
    };
    (0..book.names().len()).map(size).collect()
}

#[test]
fn pages_are_listed_in_natural_order_and_read_by_name() {
    let info = "<ComicInfo><Title>題</Title></ComicInfo>";
    let entries = [
        ("第1話/10.png", image(10)),
        ("ComicInfo.xml", info.into()),
        ("notes.txt", b"not a page".to_vec()),
        ("第1話/2.png", image(2)),
        ("第1話/empty.txt", vec![]),
        ("../../第1話.png", image(1)),
    ]
    .map(|(n, b)| (n.to_string(), b));
    for (name, solid, bytes) in kinds(&entries) {
        let place = Place::new();
        let book = place.open(name, &bytes).unwrap();
        assert_eq!(book.names(), ["../../第1話.png", "第1話/2.png", "第1話/10.png"], "{name}");
        assert_eq!(book.comic_info().unwrap(), info.as_bytes(), "{name}");
        assert_eq!(book.is_sequential(), solid, "{name}");
        assert!(place.unpacked().is_empty(), "{name} was unpacked without a request for a page");

        assert_eq!(widths(&*book), [Some(1), Some(2), Some(10)], "{name}");
        assert!(read(&*book, 2).unwrap() == entries[0].1, "{name}");
        assert!(matches!(read(&*book, 3), Err(Error::NoSuchPage)));
        assert_eq!(place.unpacked().len(), solid as usize, "{name}");
        // No entry name may become a path.
        assert_eq!(fs::read_dir(place.dir.path()).unwrap().count(), 1 + solid as usize, "{name}");
    }
}

#[test]
fn pages_are_in_the_same_order_as_books_with_these_names() {
    let sorted = ["ｶﾞ 9.png", "ガ 10.png", "第９話/1.png", "第１０話/1.png", "第11話/1.png"];
    let entries: Vec<Entry> = sorted.iter().rev().map(|n| (n.to_string(), image(1))).collect();
    for (name, _, bytes) in kinds(&entries) {
        assert_eq!(Place::new().open(name, &bytes).unwrap().names(), sorted, "{name}");
    }
}

#[test]
fn an_unpacked_book_is_deleted_when_it_is_closed() {
    for (name, solid, bytes) in kinds(&small_pages(30)).into_iter().filter(|k| k.1) {
        let place = Place::new();
        let book = place.open(name, &bytes).unwrap();
        assert!(solid && read(&*book, 0).is_ok());
        assert_eq!(place.unpacked().len(), 1);
        drop(book);
        wait_until("the folder is still there", || place.unpacked().is_empty());
    }
}

#[test]
fn closing_a_book_stops_unpacking_and_waiting_can_be_cancelled() {
    let slow = sevenz::slow();
    let whole = Instant::now();
    assert!(read(&*Place::new().open("slow.7z", &slow).unwrap(), 9).is_ok());
    let whole = whole.elapsed();

    let place = Place::new();
    let book = place.open("slow.7z", &slow).unwrap();
    assert!(read(&*book, 2).is_ok());
    let cancel = Cancel::default();
    std::thread::scope(|s| {
        let waiting = s.spawn(|| book.read(9, (1, 1), &cancel).map(drop));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!waiting.is_finished());
        cancel.cancel();
        assert!(matches!(waiting.join().unwrap(), Err(Error::Cancelled)));
    });
    let folder = place.unpacked().remove(0);
    let stored = fs::read_dir(&folder).unwrap().count();
    assert!(stored < 10, "nothing was left to unpack");
    let closed = Instant::now();
    drop(book);
    wait_until("the folder is still there", || !folder.exists());
    assert!(closed.elapsed() < whole / 2, "{:?} of {whole:?}", closed.elapsed());
}

#[test]
fn encrypted_archives_say_so() {
    let pages = small_pages(2);
    let hidden = sevenz::Options { encrypted: true, encrypted_names: true, solid: false };
    for (name, bytes) in [
        ("files.zip", testbooks::encrypted_zip(&pages)),
        ("files.rar", rar::rar(&pages, rar::Options { encrypted: true, ..Default::default() })),
        ("names.rar", rar::rar_with_encrypted_names()),
        ("files.7z", sevenz::sevenz(&pages, sevenz::Options { encrypted_names: false, ..hidden })),
        ("names.7z", sevenz::sevenz(&pages, hidden)),
    ] {
        let r = Place::new().open(name, &bytes).map(|_| ());
        assert!(matches!(r, Err(Error::Encrypted)), "{name}: {r:?}");
    }
}

#[test]
fn damage_in_one_page() {
    let entries = testbooks::numbered(5, testbooks::SMALL, testbooks::Format::Jpeg, "jpg");
    let zips = [false, true].map(|deflate| ("a.zip", false, testbooks::zip(&entries, deflate)));
    for (name, solid, mut bytes) in kinds(&entries).into_iter().chain(zips) {
        let at = bytes.len() / 2;
        bytes[at..at + 64].fill(0);
        let place = Place::new();
        let book = place.open(name, &bytes).unwrap();
        let good: Vec<bool> = (0..5).map(|p| read(&*book, p).is_ok_and(|b| b == entries[p].1)).collect();
        if solid {
            assert_eq!(good[..2], [true, true], "{name}");
            assert!(!good[2], "{name}");
        } else {
            assert_eq!(good, [true, true, false, true, true], "{name}");
            assert!(read(&*book, 2).is_err(), "{name}");
        }
    }
}

#[test]
fn archives_that_end_early_or_contain_nonsense() {
    let entries = testbooks::numbered(4, testbooks::SMALL, testbooks::Format::Jpeg, "jpg");
    for (name, _, bytes) in kinds(&entries) {
        for cut in [9, 40, 100, bytes.len() / 2, bytes.len() - 10] {
            let place = Place::new();
            if let Ok(book) = place.open(name, &bytes[..cut]) {
                (0..book.names().len()).for_each(|p| drop(read(&*book, p)));
            }
        }
        let mut nonsense = bytes[..8].to_vec();
        nonsense.extend((0..5000u32).map(|i| (i * 37 % 251) as u8));
        assert!(Place::new().open(name, &nonsense).is_err(), "{name}");
    }
    let no_pages = [("notes.txt".into(), b"text".to_vec())];
    for (name, _, bytes) in kinds(&no_pages) {
        assert!(matches!(Place::new().open(name, &bytes), Err(Error::NotABook)), "{name}");
    }
}

#[test]
fn a_zip_file_that_ends_early_and_one_with_a_broken_header() {
    let entries = small_pages(5);
    let mut bytes = testbooks::zip(&entries, false);
    for cut in [9, 100, bytes.len() / 2, bytes.len() - 100, bytes.len() - 1] {
        let r = Place::new().open("a.zip", &bytes[..cut]).map(|_| ());
        assert!(matches!(r, Err(Error::Broken(_))), "{cut} bytes: {r:?}");
    }
    let third = (0..bytes.len()).filter(|&i| bytes[i..].starts_with(b"PK\x03\x04")).nth(2).unwrap();
    bytes[third..third + 30].fill(0);
    let place = Place::new();
    let book = place.open("a.zip", &bytes).unwrap();
    assert_eq!(widths(&*book), [Some(1), Some(2), None, Some(4), Some(5)]);
    assert!(matches!(read(&*book, 2), Err(Error::Broken(_))));
}

#[test]
fn a_rar_file_of_nothing_but_continued_files_does_not_end_the_program() {
    let e = Place::new().open("split.rar", &rar::continued_files(150_000)).err().unwrap();
    assert!(matches!(e, Error::NotABook), "{e}");
}

#[test]
fn a_page_that_is_too_large_is_refused_and_the_others_still_open() {
    let mut entries = small_pages(3);
    entries[1].1 = vec![0; MAX_PAGE_BYTES as usize + 1];
    let bombs = [
        ("plain.7z", sevenz::sevenz(&entries, Default::default())),
        ("solid.7z", sevenz::sevenz(&entries, sevenz::SOLID)),
    ];
    let claim = Some((1, MAX_PAGE_BYTES + 1));
    let liars = [
        ("plain.rar", rar::rar(&small_pages(3), rar::Options { claim, ..Default::default() })),
        ("solid.rar", rar::rar(&small_pages(3), rar::Options { claim, ..rar::SOLID })),
    ];
    for (name, bytes) in bombs.into_iter().chain(liars) {
        let place = Place::new();
        let book = place.open(name, &bytes).unwrap();
        assert_eq!(widths(&*book)[0], Some(1), "{name}");
        assert_eq!(widths(&*book)[2], Some(3), "{name}");
        let e = read(&*book, 1).unwrap_err().to_string();
        assert!(e.contains("too large"), "{name}: {e}");
    }
}

#[test]
fn a_solid_book_that_is_too_large_opens_up_to_the_limit() {
    let claim = Some((3, 9 << 30));
    let place = Place::new();
    let book =
        place.open("huge.rar", &rar::rar(&small_pages(5), rar::Options { claim, ..rar::SOLID })).unwrap();
    assert_eq!(widths(&*book), [Some(1), Some(2), Some(3), None, None]);
    assert!(read(&*book, 4).unwrap_err().to_string().contains("too large"));
}

#[test]
fn comic_info_deep_in_a_solid_book_is_left_out() {
    let mut entries = vec![("a.bin".into(), vec![0; 40 << 20])];
    entries.push(("ComicInfo.xml".into(), b"<ComicInfo/>".to_vec()));
    entries.extend(small_pages(2));
    for (name, solid, bytes) in kinds(&entries) {
        let place = Place::new();
        assert_eq!(place.open(name, &bytes).unwrap().comic_info().is_none(), solid, "{name}");
    }
}

#[test]
fn many_threads_get_the_right_pages() {
    let entries = small_pages(60);
    for (name, _, bytes) in kinds(&entries) {
        let place = Place::new();
        let book = place.open(name, &bytes).unwrap();
        std::thread::scope(|s| {
            for t in 0..8 {
                let (book, entries) = (&book, &entries);
                s.spawn(move || {
                    for p in (t..60).chain(0..t).rev() {
                        assert!(read(&**book, p).unwrap() == entries[p].1, "{name} page {p}");
                    }
                });
            }
        });
    }
}

#[test]
fn only_folders_that_nobody_uses_are_left_behind() {
    let place = Place::new();
    let book = place.open("b.7z", &sevenz::sevenz(&small_pages(3), sevenz::SOLID)).unwrap();
    read(&*book, 0).unwrap();
    let used = place.unpacked();
    let (old, other) = (place.temp().join("book-1-0"), place.temp().join("notes"));
    for d in [&old, &other] {
        fs::create_dir_all(d).unwrap();
        fs::write(d.join("1"), b"").unwrap();
    }
    book::remove_leftovers(&place.temp());
    assert!(!old.exists() && other.exists() && used[0].exists());
    assert!(read(&*book, 2).is_ok());
    book::remove_leftovers(Path::new("/no/such/folder"));
}

#[test]
fn the_estimate_counts_solid_archives() {
    let place = Place::new();
    let library = place.dir.path().join("library");
    fs::create_dir(&library).unwrap();
    for (name, _, bytes) in kinds(&small_pages(3)) {
        fs::write(library.join(name), bytes).unwrap();
    }
    fs::write(library.join("a zip.cbr"), testbooks::zip(&small_pages(3), false)).unwrap();
    fs::write(library.join("names.rar"), rar::rar_with_encrypted_names()).unwrap();
    let e = scan::estimate(&[library], 1, &place.options(), &Cancel::default()).unwrap();
    assert_eq!((e.books, e.archives, e.solid, e.unreadable_archives), (6, 5, 2, 1));
    let failed: Vec<_> = e.failed.iter().map(|(p, _)| p.file_name().unwrap()).collect();
    assert_eq!(failed, ["names.rar"]);
}

#[test]
fn a_rar_book_in_several_volumes_opens_with_the_first_one() {
    let pages = small_pages(6);
    let total: usize = pages.iter().map(|(_, b)| b.len()).sum();
    for solid in [false, true] {
        let place = Place::new();
        let volumes = rar::volumes(&pages, solid, total / 4);
        assert!(volumes.len() >= 4);
        let path = |i: usize| place.dir.path().join(format!("本.part{}.rar", i + 1));
        for (i, v) in volumes.iter().enumerate() {
            fs::write(path(i), v).unwrap();
        }
        let open = |i| open_source(&path(i), &place.options());
        let book = open(0).unwrap();
        assert_eq!(widths(&*book), (1..=6).map(Some).collect::<Vec<_>>());
        for (i, (_, bytes)) in pages.iter().enumerate() {
            assert!(read(&*book, i).unwrap() == *bytes, "page {i}, solid: {solid}");
        }
        assert!(matches!(open(1).err(), Some(Error::NotABook)));
        drop(book);

        fs::remove_file(path(2)).unwrap();
        let e = open(0).err().expect("a volume is missing").to_string();
        assert!(e.contains("part 3"), "{e}");
    }
}

#[test]
fn volumes_with_old_names_are_one_book_too() {
    // Named .rar, .r00, .r01. Made with the `rars` program.
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testbooks/files/old-volumes");
    let place = Place::new();
    for f in fs::read_dir(from).unwrap().map(|f| f.unwrap()) {
        fs::copy(f.path(), place.dir.path().join(f.file_name())).unwrap();
    }
    let first = place.dir.path().join("old-volumes.rar");
    let book = open_source(&first, &place.options()).unwrap();
    assert_eq!(widths(&*book), [20, 40, 60, 80, 100, 120].map(Some));
    assert!((0..6).all(|p| read(&*book, p).is_ok()));
    drop(book);
    fs::remove_file(place.dir.path().join("old-volumes.r01")).unwrap();
    let e = open_source(&first, &place.options()).err().unwrap().to_string();
    assert!(e.contains("part 3"), "{e}");
}
