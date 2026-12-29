#[expect(dead_code, reason = "other tests use the rest")]
mod common;

use std::{
    fs,
    path::{Path, PathBuf},
};

use comieye_core::{
    Error,
    book::{OpenOptions, PageSize},
    db::{Db, Stamp},
    error::Cancel,
    history::Report,
    scan::{self, Summary},
    search::{self, Query, Window},
};
use rusqlite::OptionalExtension;
use serde_json::json;
use testbooks::{Entry, tiny_pages as pages};

/// Every test runs with ZIP books and with folder books.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Zip,
    Folder,
}

struct Lib {
    dir: tempfile::TempDir,
    db: Db,
    kind: Kind,
}

impl Lib {
    fn new(kind: Kind) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("books")).unwrap();
        let db = Db::library(&dir.path().join("data")).unwrap();
        Self { dir, db, kind }
    }

    fn root(&self) -> PathBuf {
        // The folder for temporary files is behind a link on macOS.
        self.dir.path().canonicalize().unwrap().join("books")
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root().join(if self.kind == Kind::Zip { format!("{name}.zip") } else { name.into() })
    }

    fn write(&self, name: &str, entries: &[Entry]) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        if self.kind == Kind::Zip {
            return fs::write(path, testbooks::zip(entries, false)).unwrap();
        }
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        for (n, b) in entries {
            fs::write(path.join(n), b).unwrap();
        }
    }

    fn remove(&self, name: &str) {
        let p = self.path(name);
        if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) }.unwrap();
    }

    fn rename(&self, from: &str, to: &str) {
        fs::create_dir_all(self.path(to).parent().unwrap()).unwrap();
        fs::rename(self.path(from), self.path(to)).unwrap();
    }

    fn scan(&self) -> Summary {
        self.scan_roots(&[self.root()])
    }

    fn scan_roots(&self, roots: &[PathBuf]) -> Summary {
        common::scan(&self.db, roots)
    }

    /// Id and page count of a book, and whether it is missing.
    fn row(&self, name: &str) -> Option<(i64, i64, bool)> {
        let path = self.path(name).to_str().unwrap().to_string();
        let sql = "SELECT id, pages, missing_since IS NOT NULL FROM books WHERE path = ?1";
        self.db
            .with(|c| Ok(c.query_row(sql, [path], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?))
            .unwrap()
    }

    fn id(&self, name: &str) -> i64 {
        self.row(name).unwrap().0
    }

    fn stamp(&self, name: &str) -> Stamp {
        self.db.book(self.id(name)).unwrap().unwrap().stamp
    }

    /// Everything but ids and times, for comparing two databases.
    fn dump(&self) -> Vec<(String, i64, i64, bool)> {
        let root = self.root();
        self.db
            .with(|c| {
                let mut q = c.prepare(
                    "SELECT path, pages, status, missing_since IS NOT NULL FROM books ORDER BY path",
                )?;
                let rows =
                    q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
                Ok(rows
                    .map(|r| r.unwrap())
                    .map(|r| {
                        (Path::new(&r.0).strip_prefix(&root).unwrap().display().to_string(), r.1, r.2, r.3)
                    })
                    .collect())
            })
            .unwrap()
    }
}

fn both(test: impl Fn(Lib)) {
    test(Lib::new(Kind::Zip));
    test(Lib::new(Kind::Folder));
}

#[test]
fn added_then_unchanged() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.write("sub/日本語 b", &pages(2, 210));
        assert_eq!(l.scan(), Summary { added: 2, ..Default::default() });
        assert_eq!(l.row("sub/日本語 b").unwrap().1, 2);
        assert_eq!(l.scan(), Summary { unchanged: 2, ..Default::default() });
    });
}

#[test]
fn an_edited_book_keeps_its_id_and_settings_but_not_what_was_made_from_the_old_file() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.scan();
        let (id, old) = (l.id("a"), l.stamp("a"));
        l.db.set_override(id, "view.spread", Some(&json!(true))).unwrap();
        l.db.store_page_sizes(id, old, &[PageSize::Pixels { w: 1, h: 2 }; 3]).unwrap();
        assert_eq!(l.db.page_sizes(id, old).unwrap().unwrap().len(), 3);

        l.write("a", &pages(5, 200));
        assert_eq!(l.scan(), Summary { changed: 1, ..Default::default() });
        assert_eq!(l.row("a"), Some((id, 5, false)));
        assert_eq!(l.db.page_sizes(id, l.stamp("a")).unwrap(), None);
        assert_eq!(l.db.overrides(id).unwrap()["view.spread"], json!(true));
    });
}

#[test]
fn overwriting_one_page_in_a_folder_is_noticed() {
    let l = Lib::new(Kind::Folder);
    l.write("a", &pages(3, 200));
    l.scan();
    let page = l.path("a").join("002.jpg");
    let same_size = vec![7; fs::metadata(&page).unwrap().len() as usize];
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(page, same_size).unwrap();
    assert_eq!(l.scan().changed, 1);
}

#[test]
fn a_renamed_book_keeps_its_id_and_what_was_made_from_it() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.write("b", &pages(3, 201));
        l.scan();
        let (id, stamp) = (l.id("a"), l.stamp("a"));
        l.db.store_page_sizes(id, stamp, &[PageSize::Broken; 3]).unwrap();
        l.rename("a", "x/c");
        assert_eq!(l.scan(), Summary { moved: 1, unchanged: 1, ..Default::default() });
        assert_eq!((l.row("a"), l.id("x/c")), (None, id));
        assert!(l.db.page_sizes(id, l.stamp("x/c")).unwrap().is_some());
        let sql = "SELECT folder || '|' || name || '|' || search_text FROM books WHERE id = ?1";
        let text: String = l.db.with(|c| Ok(c.query_row(sql, [id], |r| r.get(0))?)).unwrap();
        let name = l.path("c").file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(text, format!("x|{name}|x/{name}"));
    });
}

#[test]
fn a_book_that_went_missing_can_come_back_under_another_name() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.write("other", &pages(1, 99));
        l.scan();
        let id = l.id("a");
        l.remove("a");
        assert_eq!(l.scan(), Summary { missing: 1, unchanged: 1, ..Default::default() });
        assert_eq!(l.row("a"), Some((id, 3, true)));
        assert_eq!(l.scan(), Summary { unchanged: 1, ..Default::default() });
        l.write("b", &pages(3, 200));
        assert_eq!(l.scan().moved, 1);
        assert_eq!(l.row("b"), Some((id, 3, false)));
    });
}

#[test]
fn a_deleted_book_that_is_restored_keeps_its_id() {
    let l = Lib::new(Kind::Zip);
    l.write("a", &pages(3, 200));
    l.write("b", &pages(3, 201));
    l.scan();
    let id = l.id("a");
    let away = l.dir.path().join("away.zip");
    fs::rename(l.path("a"), &away).unwrap();
    assert_eq!(l.scan().missing, 1);
    fs::rename(&away, l.path("a")).unwrap();
    assert_eq!(l.scan(), Summary { returned: 1, unchanged: 2, ..Default::default() });
    assert_eq!(l.row("a"), Some((id, 3, false)));
}

#[test]
fn books_with_the_same_content_are_not_guessed() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.write("b", &pages(3, 200));
        l.scan();
        let ids = [l.id("a"), l.id("b")];
        l.rename("a", "c");
        l.rename("b", "d");
        assert_eq!(l.scan(), Summary { added: 2, missing: 2, ..Default::default() });
        assert!(!ids.contains(&l.id("c")) && !ids.contains(&l.id("d")));
    });
    both(|l| {
        l.write("a", &pages(3, 200));
        l.scan();
        l.rename("a", "b");
        l.write("c", &pages(3, 200));
        assert_eq!(l.scan(), Summary { added: 2, missing: 1, ..Default::default() });
    });
}

#[test]
fn long_books_that_differ_only_near_the_end_are_told_apart() {
    both(|l| {
        let long = |end: &str| {
            let last = [&[0; 100_000], end.as_bytes()].concat();
            [("1.jpg".to_string(), vec![0; 100_000]), ("2.jpg".to_string(), last)]
        };
        l.write("a", &long("one"));
        l.write("b", &long("two"));
        l.scan();
        let ids = [l.id("a"), l.id("b")];
        l.rename("a", "c");
        l.rename("b", "d");
        assert_eq!(l.scan(), Summary { moved: 2, ..Default::default() });
        assert_eq!([l.id("c"), l.id("d")], ids);
    });
}

#[test]
fn renamed_and_edited_is_a_new_book() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.scan();
        let id = l.id("a");
        l.remove("a");
        l.write("b", &pages(4, 150));
        assert_eq!(l.scan(), Summary { added: 1, missing: 1, ..Default::default() });
        assert_ne!(l.id("b"), id);
        assert_eq!(l.row("a"), Some((id, 3, true)));
    });
}

#[test]
fn an_unmounted_disk_marks_nothing_as_missing() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.scan();
        let away = l.dir.path().join("away");
        fs::rename(l.root(), &away).unwrap();
        let gone = Summary { unreadable: vec![l.root().display().to_string()], ..Default::default() };
        assert_eq!(l.scan(), gone);
        fs::create_dir(l.root()).unwrap();
        assert_eq!(l.scan(), gone);
        fs::remove_dir(l.root()).unwrap();
        fs::rename(&away, l.root()).unwrap();
        assert_eq!(l.scan(), Summary { unchanged: 1, ..Default::default() });
    });
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_marks_nothing_below_it() {
    use std::os::unix::fs::PermissionsExt;
    let l = Lib::new(Kind::Zip);
    l.write("locked/a", &pages(3, 200));
    l.write("b", &pages(3, 201));
    l.scan();
    let folder = l.root().join("locked");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&folder).is_err() {
        assert_eq!(l.scan(), Summary { unchanged: 1, ..Default::default() });
    }
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn books_that_cannot_be_read_are_kept_with_their_error() {
    let l = Lib::new(Kind::Zip);
    fs::write(l.path("broken"), b"PK\x03\x04 and then nonsense").unwrap();
    l.write("no pages", &[("readme.txt".into(), b"hi".to_vec())]);
    assert_eq!(l.scan().added, 2);
    assert_eq!(l.dump().iter().map(|r| r.2).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(l.scan().unchanged, 2);
}

#[test]
fn a_stopped_scan_can_be_finished_later() {
    let l = Lib::new(Kind::Zip);
    for i in 0..150 {
        l.write(&format!("{i}"), &pages(1, 100 + (i % 100) as u8));
    }
    let cancel = Cancel::default();
    let stop = cancel.clone();
    let r = scan::scan(&l.db, &[l.root()], &OpenOptions::default(), &cancel, &mut |_, _| stop.cancel());
    assert!(matches!(r, Err(Error::Cancelled)));
    let stored = l.dump().len();
    assert!((1..150).contains(&stored), "{stored}");
    assert_eq!(l.scan(), Summary { added: 150 - stored, unchanged: stored, ..Default::default() });
    assert_eq!(l.dump().len(), 150);
}

#[test]
fn links_are_followed_once() {
    let l = Lib::new(Kind::Zip);
    l.write("sub/a", &pages(1, 200));
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_dir as symlink;
    symlink(l.root(), l.root().join("sub/loop")).unwrap();
    assert_eq!(l.scan().added, 1);
}

#[test]
fn a_book_opened_by_path_joins_the_library_with_its_settings() {
    let l = Lib::new(Kind::Zip);
    l.write("a", &pages(1, 200));
    let id = l.db.book_at(&l.path("a")).unwrap();
    assert_eq!(l.db.book_at(&l.path("a")).unwrap(), id);
    l.scan();
    assert_eq!(l.id("a"), id);
    assert_eq!(l.scan().unchanged, 1);
    l.scan_roots(&[]);
    assert_eq!(l.id("a"), id);
    l.scan();
    assert_eq!(l.scan(), Summary { unchanged: 1, ..Default::default() });
}

fn adjust(l: &Lib, id: i64, n: u32) {
    l.db.set_override(id, "enhance.gamma", Some(&json!(n))).unwrap();
}

fn read(l: &Lib, id: i64, n: u32) {
    let (page, pages_read) = (n as usize, n);
    let r = Report { started_at: n.into(), page, turned_ms: 0, pages_read, active_ms: 0, finished: false };
    l.db.record(id, id, &r).unwrap();
}

/// Gives a book everything that must not get lost.
fn mark(l: &Lib, id: i64, n: u32) {
    adjust(l, id, n);
    read(l, id, n);
}

/// The value that a book got from `adjust`, then the pages read, the last page and the time that it got from `read`.
fn marked(l: &Lib, name: &str) -> [u32; 4] {
    let id = l.id(name);
    let own = l.db.overrides(id).unwrap().get("enhance.gamma").map_or(0, |v| v.as_u64().unwrap());
    let pages_read = l.db.book_history(id).unwrap().sessions.iter().map(|s| s.pages_read).sum();
    let sql = "SELECT IFNULL(last_read_at, 0) FROM books WHERE id = ?1";
    let read_at = l.db.with(|c| Ok(c.query_row(sql, [id], |r| r.get(0))?)).unwrap();
    [own as u32, pages_read, l.db.resume_page(id, 100).unwrap() as u32, read_at]
}

#[test]
fn a_library_that_moves_to_another_folder_keeps_its_history() {
    both(|l| {
        l.write("old/a", &pages(3, 200));
        l.write("old/b", &pages(2, 210));
        let [old, new] = ["old", "new"].map(|d| l.root().join(d));
        l.scan_roots(std::slice::from_ref(&old));
        let ids = [l.id("old/a"), l.id("old/b")];
        fs::rename(&old, &new).unwrap();
        // With only the new folder in the settings, or with both.
        let roots = if l.kind == Kind::Zip { vec![new] } else { vec![old, new] };
        assert_eq!(l.scan_roots(&roots).moved, 2);
        assert_eq!([l.id("new/a"), l.id("new/b")], ids);
    });
}

#[test]
fn a_library_folder_can_give_way_to_its_parent_and_come_back() {
    both(|l| {
        l.write("shelf/a", &pages(3, 200));
        l.write("shelf/x/b", &pages(2, 210));
        l.write("other/c", &pages(1, 220));
        let shelf = l.root().join("shelf");
        let folders = || {
            let books = search::list(&l.db, &Query::default(), &Window { limit: 9, ..Default::default() });
            books.unwrap().books.into_iter().map(|b| (b.book.id, b.folder)).collect::<Vec<_>>()
        };
        l.scan_roots(std::slice::from_ref(&shelf));
        let ids = [l.id("shelf/a"), l.id("shelf/x/b")];
        mark(&l, ids[0], 5);
        mark(&l, ids[1], 6);
        let below_shelf = [(ids[0], "".into()), (ids[1], "x".into())];
        assert_eq!(folders(), below_shelf);

        let s = l.scan();
        assert_eq!((s.added, s.moved, s.missing), (1, 0, 0));
        let c = l.id("other/c");
        assert_eq!(folders(), [(ids[0], "shelf".into()), (ids[1], "shelf/x".into()), (c, "other".into())]);
        assert_eq!([marked(&l, "shelf/a"), marked(&l, "shelf/x/b")], [[5; 4], [6; 4]]);
        assert_eq!(l.scan(), Summary { unchanged: 3, ..Default::default() });

        l.scan_roots(&[shelf]);
        assert_eq!(folders(), below_shelf);
        assert_eq!([marked(&l, "shelf/a"), marked(&l, "shelf/x/b")], [[5; 4], [6; 4]]);
    });
}

#[test]
fn emptying_one_library_folder_into_another_keeps_history() {
    both(|l| {
        l.write("inbox/a", &pages(3, 200));
        fs::create_dir(l.root().join("library")).unwrap();
        let roots = ["inbox", "library"].map(|d| l.root().join(d));
        l.scan_roots(&roots);
        let id = l.id("inbox/a");
        l.rename("inbox/a", "library/a");
        assert_eq!(l.scan_roots(&roots).moved, 1);
        assert_eq!((l.id("library/a"), l.row("inbox/a")), (id, None));
    });
}

#[test]
fn a_renamed_book_that_is_opened_before_the_next_scan_keeps_its_history() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.write("other", &pages(3, 210));
        l.scan();
        let id = l.id("a");
        l.rename("a", "b");
        assert_eq!(l.db.book_at(&l.path("b")).unwrap(), id);
        assert_eq!(l.scan().missing, 0);
        assert_eq!((l.row("a"), l.row("b")), (None, Some((id, 3, false))));
        assert_eq!(l.scan(), Summary { unchanged: 2, ..Default::default() });
    });
}

#[test]
fn a_move_that_was_scanned_halfway_keeps_history_and_the_id_in_use() {
    for (give, own) in [(adjust as fn(&Lib, i64, u32), [5, 0, 0, 0]), (read, [0, 5, 5, 5]), (mark, [5; 4])] {
        both(|l| {
            l.write("a", &pages(3, 200));
            l.scan();
            give(&l, l.id("a"), 5);
            l.write("b", &pages(3, 200));
            assert_eq!(l.scan().added, 1);
            let copy = l.id("b");
            l.remove("a");
            assert_eq!(l.scan(), Summary { moved: 1, unchanged: 1, ..Default::default() });
            assert_eq!((l.row("a"), l.row("b")), (None, Some((copy, 3, false))));
            assert_eq!(marked(&l, "b"), own);
            assert_eq!(l.scan(), Summary { unchanged: 1, ..Default::default() });
        });
    }
}

#[test]
fn a_copy_with_history_of_its_own_does_not_take_over_that_of_a_deleted_book() {
    for (give, own) in [(adjust as fn(&Lib, i64, u32), [6, 0, 0, 0]), (read, [0, 6, 6, 6])] {
        both(|l| {
            l.write("a", &pages(3, 200));
            l.write("b", &pages(3, 200));
            l.scan();
            let ids = [l.id("a"), l.id("b")];
            mark(&l, ids[0], 5);
            give(&l, ids[1], 6);
            l.remove("a");
            assert_eq!(l.scan(), Summary { missing: 1, unchanged: 1, ..Default::default() });
            assert_eq!([l.row("a"), l.row("b")], [Some((ids[0], 3, true)), Some((ids[1], 3, false))]);
            assert_eq!([marked(&l, "a"), marked(&l, "b")], [[5; 4], own]);
        });
    }
}

#[test]
fn renumbered_books_keep_their_own_history() {
    both(|l| {
        for i in 0..3 {
            l.write(&format!("{}", 10 + i), &pages(2 + i, 200));
            l.scan();
            mark(&l, l.id(&format!("{}", 10 + i)), 5 + i as u32);
        }
        for i in [2, 1, 0] {
            l.rename(&format!("{}", 10 + i), &format!("{}", 11 + i));
        }
        assert_eq!(l.scan(), Summary { moved: 3, ..Default::default() });
        for i in 0..3 {
            assert_eq!(marked(&l, &format!("{}", 11 + i)), [5 + i; 4], "book {i}");
        }
        assert_eq!(l.row("10"), None);

        l.rename("11", "x");
        l.rename("12", "11");
        l.rename("x", "12");
        assert_eq!(l.scan().moved, 2);
        assert_eq!(marked(&l, "11"), [6; 4]);
        assert_eq!(marked(&l, "12"), [5; 4]);
        assert_eq!(l.scan(), Summary { unchanged: 3, ..Default::default() });
    });
}

#[test]
fn a_new_file_in_the_place_of_a_book_is_an_edit_unless_it_has_history_itself() {
    both(|l| {
        l.write("a", &pages(3, 200));
        l.write("better", &pages(4, 200));
        l.scan();
        let id = l.id("a");
        mark(&l, id, 5);
        l.remove("a");
        l.rename("better", "a");
        l.scan();
        assert_eq!(l.row("a"), Some((id, 4, false)));

        l.write("b", &pages(5, 200));
        l.scan();
        let b = l.id("b");
        mark(&l, b, 6);
        l.remove("a");
        l.rename("b", "a");
        assert_eq!(l.scan(), Summary { moved: 1, missing: 1, ..Default::default() });
        assert_eq!(l.row("a"), Some((b, 5, false)));
        // The replaced book comes back with its history when its file does.
        l.write("c", &pages(4, 200));
        l.scan();
        assert_eq!((l.id("c"), marked(&l, "c")), (id, [5; 4]));
    });
}

#[cfg(unix)]
#[test]
fn a_book_that_could_not_be_read_for_a_moment_is_read_again() {
    use std::os::unix::fs::PermissionsExt;
    let l = Lib::new(Kind::Zip);
    l.write("a", &pages(3, 200));
    let set = |mode| fs::set_permissions(l.path("a"), fs::Permissions::from_mode(mode)).unwrap();
    set(0o000);
    if fs::read(l.path("a")).is_err() {
        l.scan();
        assert_eq!(l.dump()[0].2, 1);
        set(0o644);
        l.scan();
        assert_eq!((l.dump()[0].1, l.dump()[0].2), (3, 0));
        assert_eq!(l.scan(), Summary { unchanged: 1, ..Default::default() });
    }
}

#[test]
fn a_huge_comic_info_is_left_out_and_the_scan_goes_on() {
    both(|l| {
        // Six times this many bytes are left after the text is brought into its compared form.
        let long = "\u{fdfa}".repeat(2 << 20);
        let info = |title: &str| {
            ("ComicInfo.xml".into(), format!("<ComicInfo><Title>{title}</Title></ComicInfo>").into_bytes())
        };
        for (name, title) in [("long", &long[..]), ("short", "Title")] {
            let mut entries = pages(1, 100);
            entries.push(info(title));
            l.write(name, &entries);
        }
        assert_eq!(l.scan().added, 2);
        let title = |name: &str| -> String {
            let path = l.path(name);
            let sql = "SELECT title FROM books WHERE path = ?1";
            l.db.with(|c| Ok(c.query_row(sql, [path.to_str()], |r| r.get(0))?)).unwrap()
        };
        assert_eq!((title("long").len(), &title("short")[..]), (0, "Title"));
    });
}

#[cfg(unix)]
#[test]
fn a_pipe_in_the_place_of_a_comic_info_is_not_read() {
    let l = Lib::new(Kind::Folder);
    l.write("a", &pages(1, 100));
    let pipe = l.path("a").join("ComicInfo.xml");
    assert!(std::process::Command::new("mkfifo").arg(pipe).status().unwrap().success());
    assert_eq!(l.scan().added, 1);
}

#[cfg(unix)]
#[test]
fn pipes_and_links_to_nowhere_are_left_out() {
    let l = Lib::new(Kind::Folder);
    l.write("a", &pages(3, 200));
    std::os::unix::fs::symlink("/nowhere.jpg", l.path("a").join("000.jpg")).unwrap();
    for pipe in [l.root().join("x.zip"), l.path("a").join("x.jpg")] {
        assert!(std::process::Command::new("mkfifo").arg(pipe).status().unwrap().success());
    }
    assert_eq!(l.scan().added, 1);
    l.db.book_at(&l.path("a")).unwrap();
}
