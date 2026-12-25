use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use comieye_core::{
    book::OpenOptions,
    db::Db,
    error::Cancel,
    image::{decode, size},
    scan::{self, Summary},
    search::{self, Folder, Query, Sort, Window},
    thumbs::{self, State},
};
use testbooks::{Art, Entry, Format, numbered, rar};

struct Lib {
    dir: tempfile::TempDir,
    roots: Vec<PathBuf>,
    db: Db,
    thumbs: Db,
}

fn pages(tone: u8) -> Vec<Entry> {
    numbered(1, Art::new(60, 88).tones(tone, 10), Format::Jpeg, "jpg")
}

impl Lib {
    fn new(roots: &[&str], books: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let roots: Vec<_> = roots.iter().map(|r| dir.path().join(r)).collect();
        roots.iter().for_each(|r| fs::create_dir_all(r).unwrap());
        let l = Self { db: Db::library(&data).unwrap(), thumbs: Db::thumbs(&data).unwrap(), dir, roots };
        for (i, b) in books.iter().enumerate() {
            l.write(b, &pages(100 + (i % 100) as u8));
        }
        l.scan();
        l
    }

    fn write(&self, book: &str, entries: &[Entry]) {
        self.write_bytes(book, &testbooks::zip(entries, false));
    }

    fn write_bytes(&self, book: &str, bytes: &[u8]) {
        let path = self.dir.path().join(book);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn scan(&self) -> Summary {
        let options = OpenOptions::default();
        scan::scan(&self.db, &self.roots, &options, &Cancel::default(), &mut |_, _| {}).unwrap()
    }

    fn sql(&self, sql: &str) {
        self.db.write(|c| Ok(c.execute_batch(sql)?)).unwrap();
    }

    fn list(&self, query: &Query, window: &Window) -> search::Listed {
        search::list(&self.db, query, window).unwrap()
    }

    fn names(&self, query: &Query) -> Vec<String> {
        let all = self.list(query, &Window { limit: 1000, ..Default::default() });
        assert_eq!(all.total, all.books.len());
        all.books.into_iter().map(|b| b.book.name.trim_end_matches(".zip").to_string()).collect()
    }

    fn found(&self, search: &str) -> Vec<String> {
        self.names(&Query { search: search.into(), ..Default::default() })
    }

    fn id(&self, name: &str) -> i64 {
        let all = self.list(&Query::default(), &Window { limit: 1000, ..Default::default() });
        all.books.iter().find(|b| b.book.name == format!("{name}.zip")).unwrap().book.id
    }

    fn folders(&self, at: Option<&Folder>) -> Vec<(String, i64)> {
        search::folders(&self.db, at).unwrap().into_iter().map(|f| (f.name, f.books)).collect()
    }

    fn make_thumbs(&self, first: &[i64], cancel: &Cancel, progress: &mut dyn FnMut(usize, usize)) -> bool {
        let first = Mutex::new(first.to_vec());
        thumbs::make(&self.db, &self.thumbs, &OpenOptions::default(), &first, cancel, progress)
            .unwrap_or(false)
    }

    fn states(&self) -> Vec<(String, State)> {
        let all = self.list(&Query::default(), &Window { limit: 1000, ..Default::default() });
        let states = thumbs::states(&self.thumbs, all.books.iter().map(|b| &b.book)).unwrap();
        all.books.into_iter().map(|b| b.book.name.trim_end_matches(".zip").to_string()).zip(states).collect()
    }
}

fn comic_info(title: &str, series: &str, writer: &str, tags: &str) -> Entry {
    let xml = format!(
        "<ComicInfo><Title>{title}</Title><Series>{series}</Series><Writer>{writer}</Writer><Tags>{tags}</Tags></ComicInfo>"
    );
    ("ComicInfo.xml".into(), xml.into_bytes())
}

#[test]
fn search_finds_every_term_in_path_and_comic_info() {
    let l = Lib::new(
        &["books"],
        &["books/海辺の図書館/第1巻.zip", "books/海辺の図書館/第2巻.zip", "books/ＡＢＣ ｶﾞｰﾃﾞﾝ.zip"],
    );
    let mut with_info = pages(50);
    with_info.push(comic_info("Harbour", "Night Train", "Mori Ken", "mystery, 日常"));
    l.write("books/x.zip", &with_info);
    l.scan();
    let sea = ["第1巻", "第2巻"];
    for (search, want) in [
        ("図書", &sea[..]),
        ("図書 2巻", &sea[1..]),
        ("図書館/第1", &sea[..1]),
        ("図書 -1巻", &sea[1..]),
        ("abc", &["ＡＢＣ ｶﾞｰﾃﾞﾝ"]),
        ("ａｂｃ　ガーデン", &["ＡＢＣ ｶﾞｰﾃﾞﾝ"]),
        ("ガー", &["ＡＢＣ ｶﾞｰﾃﾞﾝ"]),
        (r#""abc ガ"#, &["ＡＢＣ ｶﾞｰﾃﾞﾝ"]),
        (r#""ガ abc""#, &[]),
        ("harbour NIGHT ken 日常", &["x"]),
        (r#""night train" -"mori ken""#, &[]),
        // Two fields are not one text.
        (r#""harbour night""#, &[]),
        ("zip -図書 -abc", &["x"]),
        ("nothing", &[]),
    ] {
        assert_eq!(l.found(search), want, "{search}");
    }
}

#[test]
fn every_character_of_a_search_is_plain_text() {
    let names = ["100% a", "100 b", "under_score", "underscore", r#"it's 5"disk"#, r"back\slash", "star*"];
    let l = Lib::new(&["books"], &names.map(|n| format!("books/{n}.zip")).each_ref().map(String::as_str));
    for (search, want) in [
        ("%", "100% a"),
        ("0% a", "100% a"),
        ("_", "under_score"),
        ("it's", r#"it's 5"disk"#),
        (r#"5"d"#, r#"it's 5"disk"#),
        (r"\", r"back\slash"),
        ("*", "star*"),
        ("' OR 1=1", ""),
    ] {
        assert_eq!(l.found(search).join(","), want, "{search}");
    }
}

#[test]
fn sorted_in_every_order() {
    let l = Lib::new(&["books"], &["books/b.zip", "books/a 10.zip", "books/a 2.zip", "books/c.zip"]);
    for (name, added, read, size) in
        [("b", 3, "7", 100), ("a 10", 1, "NULL", 300), ("a 2", 2, "9", 200), ("c", 3, "NULL", 100)]
    {
        let sql = "UPDATE books SET added_at =";
        l.sql(&format!("{sql} {added}, last_read_at = {read}, size = {size} WHERE name = '{name}.zip'"));
    }
    for (sort, up, down) in [
        (Sort::Name, "a 2,a 10,b,c", "c,b,a 10,a 2"),
        (Sort::Added, "a 10,a 2,b,c", "b,c,a 2,a 10"),
        (Sort::Read, "b,a 2,a 10,c", "a 2,b,a 10,c"),
        (Sort::Size, "b,c,a 2,a 10", "a 10,a 2,b,c"),
    ] {
        let names = |descending| l.names(&Query { sort, descending, ..Default::default() }).join(",");
        assert_eq!((names(false).as_str(), names(true).as_str()), (up, down), "{sort:?}");
    }
}

#[test]
fn books_added_by_one_scan_follow_each_other_by_name() {
    let names: Vec<_> = (1..=60).map(|i| format!("books/{i}.zip")).collect();
    let l = Lib::new(&["books"], &names.iter().map(String::as_str).collect::<Vec<_>>());
    std::thread::sleep(std::time::Duration::from_millis(2));
    l.write("books/later.zip", &pages(50));
    l.scan();
    let mut want: Vec<_> = (1..=60).map(|i| i.to_string()).collect();
    want.insert(0, "later".into());
    assert_eq!(l.names(&Query { sort: Sort::Added, descending: true, ..Default::default() }), want);
}

#[test]
fn only_the_rows_asked_for_and_the_window_follows_its_anchor() {
    let names: Vec<_> = (1..=30).map(|i| format!("books/{i}.zip")).collect();
    let l = Lib::new(&["books"], &names.iter().map(String::as_str).collect::<Vec<_>>());
    let window = |offset, limit, anchor| {
        let r = l.list(&Query::default(), &Window { offset, limit, anchor });
        let names: Vec<_> = r.books.iter().map(|b| b.book.name.replace(".zip", "")).collect();
        (r.total, r.offset, r.anchor, names.join(" "))
    };
    assert_eq!(window(9, 3, None), (30, 9, None, "10 11 12".into()));
    assert_eq!(window(28, 5, None), (30, 28, None, "29 30".into()));
    assert_eq!(window(99, 5, None).0, 30);
    let ten = l.id("10");
    assert_eq!(window(8, 3, Some((ten, 9))), (30, 8, Some(9), "9 10 11".into()));
    l.write("books/3 b.zip", &pages(50));
    l.write("books/4 b.zip", &pages(51));
    l.scan();
    assert_eq!(window(8, 3, Some((ten, 9))), (32, 10, Some(11), "9 10 11".into()));
    fs::remove_file(l.dir.path().join("books/10.zip")).unwrap();
    l.scan();
    assert_eq!(window(8, 1, Some((ten, 9))), (31, 8, None, "7".into()));
}

#[test]
fn hidden_and_broken_books() {
    let l = Lib::new(&["books"], &["books/a.zip", "books/gone.zip"]);
    l.write_bytes("books/broken.zip", b"PK\x03\x04 and then nonsense");
    l.write("books/no pages.zip", &[("readme.txt".into(), b"hi".to_vec())]);
    l.write("elsewhere.zip", &pages(9));
    l.db.book_at(&l.dir.path().join("elsewhere.zip")).unwrap();
    fs::remove_file(l.dir.path().join("books/gone.zip")).unwrap();
    l.scan();
    assert_eq!(l.found(""), ["a", "broken"]);
    let rows = l.list(&Query::default(), &Window { limit: 9, ..Default::default() }).books;
    assert!(rows[0].error.is_none() && rows[1].error.is_some());
}

#[test]
fn a_rar_set_is_read_once_all_its_parts_are_there() {
    let l = Lib::new(&["books"], &[]);
    let parts = rar::volumes(&numbered(6, Art::new(60, 88), Format::Jpeg, "jpg"), false, 9000);
    let (last, first) = parts.split_last().unwrap();
    let write = |i: usize, bytes: &[u8]| l.write_bytes(&format!("books/a.part{}.rar", i + 1), bytes);
    let error = || {
        l.scan();
        let all = l.list(&Query::default(), &Window { limit: 9, ..Default::default() }).books;
        all.into_iter().find(|b| b.book.name == "a.part1.rar").unwrap().error
    };
    first.iter().enumerate().for_each(|(i, bytes)| write(i, bytes));
    assert!(error().is_some());
    write(first.len(), &last[..last.len() / 2]);
    assert!(error().is_some());
    write(first.len(), last);
    assert_eq!(error(), None);
}

#[test]
fn folders_count_the_books_below_them() {
    let l = Lib::new(
        &["books"],
        &[
            "books/top.zip",
            "books/a/1.zip",
            "books/a/x/2.zip",
            "books/a/x/3.zip",
            "books/a 10/4.zip",
            "books/a 9/5.zip",
        ],
    );
    let sub = search::folders(&l.db, None).unwrap();
    assert_eq!(l.folders(None), [("a".into(), 3), ("a 9".into(), 1), ("a 10".into(), 1)]);
    let a = &sub[0].folder;
    assert_eq!(l.folders(Some(a)), [("x".into(), 2)]);
    let inside = |f: &Folder| l.names(&Query { folder: Some(f.clone()), ..Default::default() });
    assert_eq!(inside(a), ["1", "2", "3"]);
    assert_eq!(inside(&Folder { root: a.root, path: "a/x".into() }), ["2", "3"]);
    assert_eq!(inside(&Folder { root: a.root, path: String::new() }).len(), 6);
    let search = Query { folder: Some(a.clone()), search: "zip -x/3".into(), ..Default::default() };
    assert_eq!(l.names(&search), ["1", "2"]);
    assert_eq!(l.folders(Some(&Folder { root: a.root, path: "a/x".into() })), []);
}

#[test]
fn several_library_folders_are_listed_first() {
    let l = Lib::new(&["m/comics", "n/comics", "n/other"], &["m/comics/s/1.zip", "n/other/2.zip"]);
    let tops = l.folders(None);
    let last = |p: &str| Path::new(p).ends_with("m/comics");
    assert!(last(&tops[0].0) && tops[0].1 == 1, "{tops:?}");
    assert_eq!(tops[2], ("other".into(), 1));
    let m = search::folders(&l.db, None).unwrap()[0].folder.clone();
    assert_eq!(l.folders(Some(&m)), [("s".into(), 1)]);
    assert_eq!(l.names(&Query { folder: Some(m), ..Default::default() }), ["1"]);
}

#[test]
fn thumbnails_of_every_kind_of_book() {
    let l = Lib::new(&["books"], &[]);
    testbooks::write_set(&l.roots[0]).unwrap();
    l.write("books/broken first.zip", &[("1.jpg".into(), b"nonsense".to_vec())]);
    l.scan();
    assert!(l.make_thumbs(&[], &Cancel::default(), &mut |_, _| {}));
    for (name, state) in l.states() {
        let want = match name.as_str() {
            "broken first" => State::Broken,
            // They cannot be opened at all, and the list shows why.
            "broken.pdf" | "password.pdf" => State::Missing,
            _ => State::Ready,
        };
        assert_eq!(state, want, "{name}");
    }
    let (_, jpeg) = thumbs::read(&l.thumbs, l.id("jpeg-grey")).unwrap().unwrap();
    assert_eq!(size(&jpeg).unwrap(), (293, 430));
    assert!(thumbs::read(&l.thumbs, l.id("broken first")).unwrap().is_none());
    assert!(!l.make_thumbs(&[], &Cancel::default(), &mut |_, _| panic!("everything was made")));
}

#[test]
fn an_edited_book_gets_a_new_thumbnail_after_the_next_scan() {
    let l = Lib::new(&["books"], &["books/a.zip", "books/b.zip"]);
    l.make_thumbs(&[], &Cancel::default(), &mut |_, _| {});
    let paper = |l: &Lib| {
        let px = decode(&thumbs::read(&l.thumbs, l.id("a")).unwrap().unwrap().1).unwrap();
        px.data.iter().copied().max().unwrap()
    };
    let before = paper(&l);
    l.write("books/a.zip", &numbered(2, Art::new(60, 88).tones(240, 10), Format::Jpeg, "jpg"));
    assert!(!l.make_thumbs(&[], &Cancel::default(), &mut |_, _| {}));
    l.scan();
    assert_eq!(l.states(), [("a".into(), State::Missing), ("b".into(), State::Ready)]);
    // Edited again since the scan, so what the library knows is old.
    l.write("books/a.zip", &numbered(3, Art::new(60, 88).tones(240, 10), Format::Jpeg, "jpg"));
    l.make_thumbs(&[], &Cancel::default(), &mut |_, _| {});
    assert_eq!(l.states()[0].1, State::Missing);
    l.scan();
    l.make_thumbs(&[], &Cancel::default(), &mut |_, _| {});
    assert_eq!(l.states()[0].1, State::Ready);
    assert!(paper(&l) > before + 50);
}

#[test]
fn a_file_that_cannot_be_reached_is_tried_again() {
    let l = Lib::new(&["books"], &["books/a.zip"]);
    let (path, away) = (l.dir.path().join("books/a.zip"), l.dir.path().join("away.zip"));
    fs::rename(&path, &away).unwrap();
    l.make_thumbs(&[], &Cancel::default(), &mut |_, _| {});
    assert_eq!(l.states()[0].1, State::Missing);
    fs::rename(&away, &path).unwrap();
    l.make_thumbs(&[], &Cancel::default(), &mut |_, _| {});
    assert_eq!(l.states()[0].1, State::Ready);
}

#[test]
fn books_in_view_come_first_and_stopping_keeps_what_is_done() {
    let names: Vec<_> = (0..200).map(|i| format!("books/{i}.zip")).collect();
    let l = Lib::new(&["books"], &names.iter().map(String::as_str).collect::<Vec<_>>());
    let (cancel, seen) = (Cancel::default(), &[l.id("150"), l.id("151"), 999]);
    let mut total = 0;
    l.make_thumbs(seen, &cancel, &mut |_, of| {
        total = of;
        cancel.cancel();
    });
    let ready: Vec<_> = l.states().into_iter().filter(|s| s.1 == State::Ready).map(|s| s.0).collect();
    assert_eq!(total, 200);
    assert!(ready.len() < 200 && ready.contains(&"150".into()) && ready.contains(&"151".into()), "{ready:?}");
    l.make_thumbs(&[], &Cancel::default(), &mut |_, of| assert_eq!(of, 200 - ready.len()));
    assert!(l.states().iter().all(|s| s.1 == State::Ready));
}
