//! The place of PDFium is set for a whole program, so this test has one of its own.

#[expect(dead_code, reason = "other tests use the rest")]
mod common;

#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(windows)]
use std::os::windows::fs::symlink_file as symlink;
use std::{fs, path::Path, sync::Mutex};

use comieye_core::{
    book::OpenOptions,
    db::Db,
    error::Cancel,
    search::{self, Query, Window},
    thumbs::{self, State},
};
use testbooks::pdf;

const PDFIUM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../lib/libpdfium.so");

#[test]
fn pdf_books_are_read_again_until_pdfium_can_be_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("libpdfium.so");
    // SAFETY: nothing else in this program reads or changes the environment at the same time.
    unsafe { std::env::set_var("COMIEYE_PDFIUM", &library) };
    let damage = || {
        let _ = fs::remove_file(&library);
        fs::write(&library, b"half of a library").unwrap();
    };
    let repair = || {
        fs::remove_file(&library).unwrap();
        symlink(Path::new(PDFIUM).canonicalize().unwrap(), &library).unwrap();
    };
    let books = dir.path().join("books");
    fs::create_dir(&books).unwrap();
    fs::write(books.join("a.pdf"), pdf::texts(1, 288.0, 422.4).finish()).unwrap();
    let db = Db::library(&dir.path().join("data")).unwrap();
    let options = OpenOptions::default();
    let listed = || {
        let window = Window { limit: 9, ..Default::default() };
        search::list(&db, &Query::default(), &window).unwrap().books.pop().unwrap()
    };
    let error_after_scan = || {
        common::scan(&db, std::slice::from_ref(&books));
        listed().error
    };

    damage();
    let error = error_after_scan().unwrap();
    assert!(error.contains(library.to_str().unwrap()), "{error}");
    repair();
    assert_eq!(error_after_scan(), None);

    // The program that draws pages loads PDFium for itself.
    let thumbs_db = Db::thumbs(&dir.path().join("data")).unwrap();
    let state_after_making = || {
        thumbs::make(&db, &thumbs_db, &options, &Mutex::default(), &Cancel::default(), &mut |_, _| {})
            .unwrap();
        thumbs::states(&thumbs_db, &[listed().book]).unwrap()[0]
    };
    damage();
    assert_eq!(state_after_making(), State::Missing);
    repair();
    assert_eq!(state_after_making(), State::Ready);
}
