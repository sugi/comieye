#[expect(dead_code, reason = "other tests use the rest")]
mod common;

use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::{Duration, Instant},
};

use comieye_core::{
    db::{Db, now},
    history::{Report, Totals},
};
use rusqlite::params;
use testbooks::{Art, Format, numbered};

const PAGES: usize = 10;
const START: i64 = 1_700_000_000_000;

fn library(books: usize) -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::library(dir.path()).unwrap();
    let sql = "INSERT INTO books (path, name, sort_key, size, mtime, pages, added_at) VALUES (?1, ?1, '', 0, 0, ?2, 0)";
    for i in 1..=books {
        db.write(|c| Ok(c.execute(sql, params![format!("{i}.zip"), PAGES as i64])?)).unwrap();
    }
    (dir, db)
}

fn report(page: usize, turned_ms: i64, pages_read: u32, active_ms: i64) -> Report {
    Report { started_at: START, page, turned_ms, pages_read, active_ms, finished: false }
}

/// Start, active time, pages read and whether the book was finished.
fn sessions(db: &Db, book: i64) -> Vec<(i64, i64, u32, bool)> {
    let of = |s: &comieye_core::history::Session| (s.started_at, s.active_ms, s.pages_read, s.finished);
    db.book_history(book).unwrap().sessions.iter().map(of).collect()
}

fn last_read(db: &Db, book: i64) -> Option<i64> {
    db.with(|c| Ok(c.query_row("SELECT last_read_at FROM books WHERE id = ?1", [book], |r| r.get(0))?))
        .unwrap()
}

#[test]
fn reports_in_any_order_and_number_end_in_the_same_state() {
    let steps = [
        report(1, 2_000, 1, 2_000),
        report(4, 9_000, 3, 9_000),
        Report { finished: true, ..report(9, 30_000, 5, 40_000) },
        report(2, 60_000, 6, 70_000),
    ];
    for order in [&[0, 1, 2, 3][..], &[3, 2, 1, 0], &[2, 0, 3, 3, 1, 0, 2], &[3]] {
        let (_dir, db) = library(1);
        for &i in order {
            db.record(1, 7, &steps[i]).unwrap();
        }
        let finished = order.contains(&2);
        assert_eq!(sessions(&db, 1), [(START, 70_000, 6, finished)], "{order:?}");
        assert_eq!(db.resume_page(1, PAGES).unwrap(), 2, "{order:?}");
        assert_eq!(last_read(&db, 1), Some(START + 60_000), "{order:?}");
    }
}

#[test]
fn a_late_report_of_an_older_session_keeps_the_newer_position() {
    let (_dir, db) = library(1);
    let newer = Report { started_at: START + 100_000, ..report(8, 5_000, 2, 5_000) };
    db.record(1, 2, &newer).unwrap();
    db.record(1, 1, &report(3, 50_000, 9, 60_000)).unwrap();
    assert_eq!(db.resume_page(1, PAGES).unwrap(), 8);
    assert_eq!(last_read(&db, 1), Some(START + 105_000));
    assert_eq!(sessions(&db, 1), [(START + 100_000, 5_000, 2, false), (START, 60_000, 9, false)]);
    // The older window is used again and turns a page.
    db.record(1, 1, &report(4, 200_000, 10, 70_000)).unwrap();
    assert_eq!(db.resume_page(1, PAGES).unwrap(), 4);
}

#[test]
fn a_clock_that_is_ahead_does_not_block_later_positions() {
    let (_dir, db) = library(1);
    let year = 365 * 24 * 3_600_000;
    db.record(1, 1, &Report { started_at: now(), ..report(5, year, 1, 1_000) }).unwrap();
    db.record(1, 2, &Report { started_at: now(), ..report(6, 10, 1, 1_000) }).unwrap();
    assert_eq!(db.resume_page(1, PAGES).unwrap(), 6);
}

#[test]
fn a_session_without_reading_stores_only_the_position() {
    let (_dir, db) = library(2);
    db.record(1, 1, &report(5, 800, 0, 1_500)).unwrap();
    assert_eq!(db.resume_page(1, PAGES).unwrap(), 5);
    assert!(sessions(&db, 1).is_empty() && db.recent_books(10).unwrap().is_empty());
    assert_eq!(last_read(&db, 1), None);
    // The same session goes on, and its totals include what came before.
    db.record(1, 1, &report(6, 1_600, 1, 2_700)).unwrap();
    assert_eq!(sessions(&db, 1), [(START, 2_700, 1, false)]);
    // Paging through a book for a while is worth an entry.
    db.record(2, 2, &report(5, 800, 0, 20_000)).unwrap();
    assert_eq!(sessions(&db, 2), [(START, 20_000, 0, false)]);
}

#[test]
fn a_finished_book_starts_again_at_the_beginning() {
    let (_dir, db) = library(1);
    let last = PAGES - 1;
    assert_eq!(db.resume_page(1, PAGES).unwrap(), 0);
    db.record(1, 1, &report(last, 1_000, 3, 5_000)).unwrap();
    assert_eq!(db.resume_page(1, PAGES).unwrap(), last, "the last page was seen but not read");
    db.record(1, 1, &Report { finished: true, ..report(last, 1_000, 4, 6_000) }).unwrap();
    assert_eq!(db.resume_page(1, PAGES).unwrap(), 0);
    assert_eq!(db.resume_page(1, PAGES + 5).unwrap(), last, "pages were added to the book");
    assert_eq!(db.resume_page(1, 4).unwrap(), 0, "pages were removed from the book");
    db.record(1, 2, &Report { started_at: START + 90_000, ..report(3, 1_000, 2, 5_000) }).unwrap();
    assert_eq!(db.resume_page(1, PAGES).unwrap(), 3, "reading it again");
    assert_eq!(db.resume_page(1, 2).unwrap(), 0);
    db.record(1, 2, &Report { started_at: START + 90_000, finished: true, ..report(last, 9_000, 9, 9_000) })
        .unwrap();
    let h = db.book_history(1).unwrap();
    assert_eq!((h.finished, h.sessions.len()), (2, 2));
}

#[test]
fn totals_belong_to_the_month_in_which_a_session_started() {
    let (_dir, db) = library(3);
    let (november, december, january) = (START, START + 1_000_000, START + 2_000_000);
    let mut id = 0;
    let mut read = |book, started_at, pages_read, finished| {
        id += 1;
        db.record(book, id, &Report { started_at, finished, ..report(1, 500_000, pages_read, 10_000) })
            .unwrap();
    };
    read(1, november, 1, false);
    read(1, december - 1, 2, true); // Ends in December.
    read(1, december, 4, true);
    read(1, december + 5, 8, true); // The same book again.
    read(2, january - 1, 16, true);
    read(3, january, 32, false);
    let month = |sessions: i64, pages, books_finished| Totals {
        active_ms: sessions * 10_000,
        pages_read: pages,
        books_finished,
    };
    let got = db.totals(&[november, december, january, january + 1_000_000]).unwrap();
    assert_eq!(got, [month(2, 3, 1), month(3, 28, 2), month(1, 32, 0)]);
    assert!(db.totals(&[january]).unwrap().is_empty() && db.totals(&[]).unwrap().is_empty());
    assert_eq!(db.first_session().unwrap(), Some(november));
}

#[test]
fn recent_books_are_sorted_by_the_last_time_and_leave_out_missing_ones() {
    let (_dir, db) = library(4);
    for (id, book, started_at) in
        [(1, 1, START), (2, 2, START + 100), (3, 1, START + 200), (4, 3, START + 300)]
    {
        db.record(book, id, &Report { started_at, ..report(id as usize, 50, 1, 5_000) }).unwrap();
    }
    db.write(|c| Ok(c.execute("UPDATE books SET missing_since = 1 WHERE id = 3", [])?)).unwrap();
    let recent = db.recent_books(10).unwrap();
    let got: Vec<_> = recent.iter().map(|b| (b.id, &*b.title, b.page, b.pages, b.read_at)).collect();
    assert_eq!(got, [(1, "1", 3, 10, START + 250), (2, "2", 2, 10, START + 150)]);
    assert_eq!(db.recent_books(1).unwrap().len(), 1);
}

#[test]
fn an_unknown_book_is_an_error() {
    let (_dir, db) = library(1);
    assert!(db.record(9, 1, &report(1, 1, 1, 1_000)).is_err());
}

#[test]
fn history_is_stored_while_a_scan_writes() {
    let (dir, db) = library(1);
    let root = dir.path().join("books");
    fs::create_dir(&root).unwrap();
    let book = testbooks::zip(&numbered(3, Art::new(60, 88), Format::Jpeg, "jpg"), false);
    for i in 0..8000 {
        fs::write(root.join(format!("{i}.zip")), &book).unwrap();
    }
    let scanner = Db::library(dir.path()).unwrap();
    let running = AtomicBool::new(true);
    let (mut stored, mut longest) = (0, Duration::ZERO);
    std::thread::scope(|s| {
        s.spawn(|| {
            common::scan(&scanner, &[root]);
            running.store(false, SeqCst);
        });
        while running.load(SeqCst) {
            stored += 1;
            let t = Instant::now();
            db.record(1, 1, &report(stored % PAGES, stored as i64, stored as u32, stored as i64)).unwrap();
            longest = longest.max(t.elapsed());
            assert_eq!(db.resume_page(1, PAGES).unwrap(), stored % PAGES);
        }
    });
    println!("{stored} reports during the scan, the slowest took {longest:?}");
    assert!(stored > 20, "the scan ended too early to say anything: {stored}");
    // The computers of GitHub with Windows have slow disks, which the other tests use at the same time.
    let most = Duration::from_secs(if cfg!(windows) { 10 } else { 5 });
    assert!(longest < most, "{longest:?}");
    assert_eq!(sessions(&db, 1)[0].2, stored as u32);
}

#[test]
fn impossible_times_do_not_break_the_statistics() {
    let (_dir, db) = library(1);
    let extreme = |started_at, active_ms| Report { started_at, ..report(1, 0, 1, active_ms) };
    for (session, (started, active)) in
        [(START, i64::MAX), (START, i64::MAX), (START, i64::MIN), (i64::MIN, 1)].into_iter().enumerate()
    {
        db.record(1, session as i64, &extreme(started, active)).unwrap();
    }
    assert_eq!(db.first_session().unwrap(), Some(0));
    // Stored by an earlier version.
    let sql = "INSERT INTO sessions (id, book_id, started_at, updated_at, active_ms, pages_read, finished)
               VALUES (?1, 1, ?2, 0, ?3, 1, 0)";
    for (id, started, active) in [(10, START, i64::MAX), (11, START, i64::MAX), (12, i64::MIN, 0)] {
        db.write(|c| Ok(c.execute(sql, params![id, started, active])?)).unwrap();
    }
    assert_eq!(db.first_session().unwrap(), Some(0));
    let year = 366 * 24 * 60 * 60 * 1000;
    assert_eq!(db.totals(&[START, START + 1]).unwrap()[0].active_ms, 4 * year);
}
