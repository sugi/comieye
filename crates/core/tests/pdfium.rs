//! The place of PDFium is set for a whole program, so this test has one of its own.

use std::{fs, os::unix::fs::symlink, path::Path};

use comieye_core::{
    book::OpenOptions,
    db::Db,
    error::Cancel,
    scan,
    search::{self, Query, Window},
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
        symlink(Path::new(PDFIUM), &library).unwrap();
    };
    let books = dir.path().join("books");
    fs::create_dir(&books).unwrap();
    fs::write(books.join("a.pdf"), pdf::texts(1, 288.0, 422.4).finish()).unwrap();
    let db = Db::library(&dir.path().join("data")).unwrap();
    let options = OpenOptions::default();
    let error_after_scan = || {
        scan::scan(&db, &[books.clone()], &options, &Cancel::default(), &mut |_, _| {}).unwrap();
        let mut found =
            search::list(&db, &Query::default(), &Window { limit: 9, ..Default::default() }).unwrap();
        found.books.pop().unwrap().error
    };

    damage();
    let error = error_after_scan().unwrap();
    assert!(error.contains(library.to_str().unwrap()), "{error}");
    repair();
    assert_eq!(error_after_scan(), None);
}
