//! Every test has a trash folder of its own. The one of the person who runs the tests is never used.
//! The Recycle Bin of Windows has its tests in `trash/recycle_bin.rs`.
#![cfg(unix)]

#[expect(dead_code, reason = "other tests use the rest")]
mod common;

use std::{
    collections::BTreeMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
};

use comieye_core::{
    Error, Result,
    db::Db,
    history::Report,
    scan::Summary,
    search,
    trash::{self, Contents, Place},
};
use testbooks::{Art, Format, tiny_pages};

struct Lib {
    dir: tempfile::TempDir,
    db: Db,
}

fn image() -> Vec<u8> {
    testbooks::page(0, Art::new(60, 88), Format::Jpeg)
}

impl Lib {
    fn new() -> Self {
        Self::inside(&std::env::temp_dir())
    }

    fn inside(parent: &Path) -> Self {
        let dir = tempfile::tempdir_in(parent).unwrap();
        fs::create_dir(dir.path().join("books")).unwrap();
        let db = Db::library(&dir.path().join("data")).unwrap();
        Self { dir, db }
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("books")
    }

    fn trash(&self) -> PathBuf {
        self.dir.path().join("home/Trash")
    }

    fn zip(&self, name: &str) {
        let path = self.root().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Books with different content, so that a scan cannot take one for another that was moved.
        fs::write(path, [testbooks::zip(&tiny_pages(4, 236), false), name.into()].concat()).unwrap();
    }

    fn folder(&self, name: &str, pages: usize) {
        let path = self.root().join(name);
        fs::create_dir_all(&path).unwrap();
        for p in 0..pages {
            fs::write(path.join(format!("{p}.jpg")), [image(), name.into()].concat()).unwrap();
        }
    }

    fn scan(&self) -> Summary {
        common::scan(&self.db, &[self.root()])
    }

    fn id(&self, name: &str) -> i64 {
        let path = if name.is_empty() { self.root() } else { self.root().join(name) };
        let sql = "SELECT id FROM books WHERE path = ?1";
        self.db.with(|c| Ok(c.query_row(sql, [path.to_str()], |r| r.get(0))?)).unwrap()
    }

    fn listed(&self) -> Vec<String> {
        let window = search::Window { limit: 100, ..Default::default() };
        let found = search::list(&self.db, &Default::default(), &window).unwrap();
        found.books.into_iter().map(|b| b.book.name).collect()
    }

    fn discard(&self, name: &str) -> Result<Vec<i64>> {
        trash::move_book(&self.db, self.id(name), &Place::Folder(self.trash()))
    }

    /// Everything except folders made for the trash, which may stay behind empty.
    fn files(&self) -> BTreeMap<PathBuf, String> {
        let home = self.dir.path().join("home");
        let mut all = tree(self.dir.path());
        all.retain(|p, _| !p.starts_with(&home) || !p.is_dir());
        all
    }

    fn refuses(&self, name: &str) {
        let (before, listed) = (self.files(), self.listed());
        let e = self.discard(name).expect_err(name);
        assert!(matches!(e, Error::Trash(_)), "{e:?}");
        assert_eq!(self.files(), before, "{name}");
        assert_eq!(self.listed(), listed);
    }
}

/// Every file, folder and link below a folder, with a hash of its content.
fn tree(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir).unwrap().map(Result::unwrap) {
        let (path, kind) = (e.path(), e.file_type().unwrap());
        if path.file_name().is_some_and(|n| n == "data") {
            continue;
        }
        if kind.is_dir() {
            out.extend(tree(&path));
        }
        let content = kind.is_file().then(|| {
            let mut h = DefaultHasher::new();
            fs::read(&path).unwrap().hash(&mut h);
            h.finish()
        });
        out.insert(path, format!("{content:x?}"));
    }
    out
}

fn decode(text: &str) -> String {
    let (mut out, mut bytes) = (Vec::new(), text.bytes());
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'%' => {
                let hex = [bytes.next().unwrap(), bytes.next().unwrap()];
                u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap()
            }
            b => {
                assert!(b.is_ascii_graphic(), "{text}");
                b
            }
        });
    }
    String::from_utf8(out).unwrap()
}

/// Name in the trash and original path of everything in it, as the trash specification describes.
/// Relative paths start at `top`.
fn contents(trash: &Path, top: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<_> = fs::read_dir(trash.join("info"))
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let text = fs::read_to_string(e.path()).unwrap();
            let lines: Vec<_> = text.lines().collect();
            assert_eq!((lines.len(), lines[0]), (3, "[Trash Info]"), "{text}");
            let date = lines[2].strip_prefix("DeletionDate=").unwrap();
            let shape: String = date.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
            assert_eq!(shape, "0000-00-00T00:00:00");
            let name = e.file_name().into_string().unwrap().strip_suffix(".trashinfo").unwrap().to_string();
            (name, top.join(decode(lines[1].strip_prefix("Path=").unwrap())))
        })
        .collect();
    out.sort();
    out
}

fn restore(trash: &Path, (name, path): &(String, PathBuf)) {
    assert!(path.symlink_metadata().is_err());
    fs::rename(trash.join("files").join(name), path).unwrap();
    fs::remove_file(trash.join("info").join(format!("{name}.trashinfo"))).unwrap();
}

#[test]
fn a_restored_book_has_its_history() {
    let lib = Lib::new();
    let names =
        ["plain.zip", "it's \"quoted\" & 100%.zip", "日本語 第01巻 [作者]/本.zip", "-n\n#?;.zip", "ページ集"];
    for n in &names[..4] {
        lib.zip(n);
    }
    lib.folder(names[4], 300);
    lib.zip("other.zip");
    lib.scan();
    let before = tree(&lib.root());
    for n in names {
        let id = lib.id(n);
        let report =
            Report { started_at: 1, page: 1, turned_ms: 5, pages_read: 1, active_ms: 9, finished: true };
        lib.db.record(id, 7 + id, &report).unwrap();
        assert_eq!(lib.discard(n).unwrap(), [id]);
        assert!(lib.root().join(n).symlink_metadata().is_err());
    }
    assert_eq!(lib.listed(), ["other.zip"]);
    let sum = lib.scan();
    assert_eq!((sum.missing, sum.unchanged), (0, 1), "the books are known to be gone");

    let found = contents(&lib.trash(), Path::new("/"));
    let mut originals: Vec<_> = found.iter().map(|(_, p)| p.clone()).collect();
    originals.sort();
    let mut want = names.map(|n| lib.root().canonicalize().unwrap().join(n));
    want.sort();
    assert_eq!(originals, want);
    assert_eq!(fs::metadata(lib.trash()).unwrap().permissions().mode() & 0o777, 0o700);

    found.iter().for_each(|f| restore(&lib.trash(), f));
    assert_eq!(tree(&lib.root()), before);
    let sum = lib.scan();
    assert_eq!((sum.returned, sum.added), (names.len(), 0));
    for n in names {
        let history = lib.db.book_history(lib.id(n)).unwrap();
        assert_eq!((history.finished, history.sessions.len()), (1, 1), "{n}");
        assert_eq!(lib.db.resume_page(lib.id(n), 4).unwrap(), 1);
    }
    assert_eq!(lib.listed().len(), names.len() + 1);
}

#[test]
fn nothing_in_the_trash_is_replaced() {
    let lib = Lib::new();
    let long = format!("{}.zip", "長".repeat(83));
    for n in ["a/book.zip", "b/book.zip", "c/book.zip", &long] {
        lib.zip(n);
    }
    lib.scan();
    // Left by a program that writes no receipts.
    fs::create_dir_all(lib.trash().join("files")).unwrap();
    fs::write(lib.trash().join("files/book.zip"), "somebody else's").unwrap();
    let before = tree(&lib.root());
    for n in ["a/book.zip", "b/book.zip", "c/book.zip", &long] {
        lib.discard(n).unwrap();
    }
    assert_eq!(fs::read(lib.trash().join("files/book.zip")).unwrap(), b"somebody else's");
    let found = contents(&lib.trash(), Path::new("/"));
    assert_eq!(found.len(), 4);
    found.iter().for_each(|f| restore(&lib.trash(), f));
    assert_eq!(tree(&lib.root()), before);
}

#[test]
fn books_that_are_not_as_expected_stay() {
    let lib = Lib::new();
    for n in ["changed.zip", "replaced.zip", "gone.zip", "locked/book.zip", "locked/more.zip"] {
        lib.zip(n);
    }
    lib.folder("pages", 3);
    lib.folder("locked/pages", 3);
    lib.scan();
    assert_eq!(lib.listed().len(), 7);

    fs::write(lib.root().join("changed.zip"), "new content").unwrap();
    let copy = lib.root().join("copy");
    fs::copy(lib.root().join("replaced.zip"), &copy).unwrap();
    // On macOS a copy keeps the time.
    fs::File::options().append(true).open(&copy).unwrap().set_modified(std::time::SystemTime::now()).unwrap();
    fs::rename(copy, lib.root().join("replaced.zip")).unwrap();
    fs::remove_file(lib.root().join("gone.zip")).unwrap();
    fs::write(lib.root().join("pages/9.jpg"), image()).unwrap();
    for n in ["changed.zip", "replaced.zip", "gone.zip", "pages"] {
        lib.refuses(n);
    }

    let locked = lib.root().join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    // Permissions do not stop root.
    if fs::write(locked.join("probe"), "").is_err() {
        lib.refuses("locked/book.zip");
        lib.refuses("locked/pages");
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    let _ = fs::remove_file(locked.join("probe"));

    lib.discard("locked/more.zip").unwrap();
    let again = trash::move_book(&lib.db, lib.id("locked/more.zip"), &Place::Folder(lib.trash()));
    assert!(matches!(again, Err(Error::Trash(_))), "{again:?}");
}

#[test]
fn a_library_folder_stays_even_if_it_is_a_book() {
    for is_link in [false, true] {
        let lib = Lib::new();
        if is_link {
            fs::rename(lib.root(), lib.dir.path().join("real")).unwrap();
            symlink("real", lib.root()).unwrap();
        }
        lib.folder("", 2);
        lib.zip("book.zip");
        lib.scan();
        assert_eq!(lib.listed(), ["book.zip", "books"]);
        lib.refuses("");
        lib.discard("book.zip").unwrap();
    }
}

#[test]
fn the_books_inside_a_folder_go_with_it() {
    let lib = Lib::new();
    lib.folder("series", 1);
    for n in ["series/1.zip", "series/extra/2.zip", "series 2/1.zip"] {
        lib.zip(n);
    }
    fs::write(lib.root().join("series/notes.txt"), "notes").unwrap();
    lib.scan();
    let contents_of = |n| trash::contents(&lib.db, lib.id(n)).unwrap();
    assert_eq!(contents_of("series"), Contents { folder: true, link: false, books: 2, files: 1 });
    assert_eq!(contents_of("series/1.zip"), Contents { folder: false, link: false, books: 0, files: 1 });
    let mut gone = lib.discard("series").unwrap();
    gone.sort();
    let mut want = ["series", "series/1.zip", "series/extra/2.zip"].map(|n| lib.id(n));
    want.sort();
    assert_eq!(gone, want);
    assert_eq!(lib.listed(), ["1.zip"]);
    let found = contents(&lib.trash(), Path::new("/"));
    assert_eq!(found.len(), 1);
    restore(&lib.trash(), &found[0]);
    assert_eq!(lib.scan().returned, 3);
}

#[test]
fn all_volumes_of_a_rar_book_go_and_come_back() {
    let lib = Lib::new();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testbooks/files/old-volumes");
    for f in fs::read_dir(from).unwrap().map(Result::unwrap) {
        fs::copy(f.path(), lib.root().join(f.file_name())).unwrap();
    }
    let pages = tiny_pages(6, 236);
    let size: usize = pages.iter().map(|(_, b)| b.len()).sum();
    let parts = testbooks::rar::volumes(&pages, false, size / 4);
    for (i, part) in parts.iter().enumerate() {
        fs::write(lib.root().join(format!("本.part{}.rar", i + 1)), part).unwrap();
    }
    lib.zip("old-volumes.zip");
    lib.scan();
    let before = tree(&lib.root());
    for (name, files) in [("old-volumes.rar", 4), ("本.part1.rar", parts.len())] {
        assert_eq!(trash::contents(&lib.db, lib.id(name)).unwrap().files, files);
        lib.discard(name).unwrap();
    }
    assert_eq!(tree(&lib.root()).len(), 1, "only the ZIP book is left");
    let found = contents(&lib.trash(), Path::new("/"));
    assert_eq!(found.len(), 4 + parts.len());
    found.iter().for_each(|f| restore(&lib.trash(), f));
    assert_eq!(tree(&lib.root()), before);
    assert_eq!(lib.scan().returned, 2);
}

#[test]
fn of_a_link_only_the_link_goes() {
    let lib = Lib::new();
    let real = lib.dir.path().join("real");
    fs::create_dir_all(real.join("inside")).unwrap();
    fs::write(real.join("book.zip"), testbooks::zip(&tiny_pages(1, 236), false)).unwrap();
    fs::write(real.join("pages.jpg"), image()).unwrap();
    fs::write(real.join("inside/1.jpg"), [image(), vec![1]].concat()).unwrap();
    symlink(real.join("book.zip"), lib.root().join("link.zip")).unwrap();
    symlink("../real", lib.root().join("linked")).unwrap();
    lib.scan();
    let before = lib.files();

    assert!(trash::contents(&lib.db, lib.id("link.zip")).unwrap().link);
    lib.discard("link.zip").unwrap();
    // Reached through a link, but not a link itself.
    assert!(!trash::contents(&lib.db, lib.id("linked/inside")).unwrap().link);
    lib.discard("linked/inside").unwrap();
    assert!(real.join("book.zip").is_file());
    assert!(!real.join("inside").exists());
    // The folder around it is different now.
    lib.refuses("linked");
    lib.scan();
    lib.discard("linked").unwrap();
    assert!(real.join("pages.jpg").is_file());
    assert!(lib.listed().is_empty());

    let found = contents(&lib.trash(), Path::new("/"));
    assert!(found.iter().any(|(_, p)| *p == real.canonicalize().unwrap().join("inside")));
    found.iter().for_each(|f| restore(&lib.trash(), f));
    assert_eq!(lib.files(), before);
    assert_eq!(lib.scan().returned, 4);
}

/// `/dev/shm` is a drive of its own on Linux.
#[test]
fn a_book_on_another_drive_goes_to_the_trash_of_that_drive() {
    let shm = Path::new("/dev/shm");
    let device = |p: &Path| fs::metadata(p).map(|m| m.dev()).ok();
    let uid = tempfile::tempfile().unwrap().metadata().unwrap().uid();
    let drive = shm.join(format!(".Trash-{uid}"));
    if device(shm).is_none()
        || device(shm) == device(&std::env::temp_dir())
        || shm.join(".Trash").symlink_metadata().is_ok()
        || drive.symlink_metadata().is_ok()
    {
        return eprintln!("not checked: /dev/shm is missing, or somebody has a trash there already");
    }
    let (lib, home) = (Lib::inside(shm), tempfile::tempdir().unwrap());
    // The trash on /dev/shm has one fixed place, so this name must not be anybody else's.
    let name = format!("book{}.zip", lib.dir.path().file_name().unwrap().to_str().unwrap());
    lib.zip(&name);
    lib.folder("pages", 3);
    lib.scan();
    let before = tree(&lib.root());
    for n in [&name[..], "pages"] {
        trash::move_book(&lib.db, lib.id(n), &Place::Folder(home.path().join("Trash"))).unwrap();
    }
    assert!(lib.listed().is_empty());
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
    let found = contents(&drive, shm);
    let mine: Vec<_> = found.iter().filter(|(_, p)| p.starts_with(lib.dir.path())).collect();
    assert_eq!(mine.len(), 2);
    mine.into_iter().for_each(|f| restore(&drive, f));
    assert_eq!(tree(&lib.root()), before);
    // Fails when something of another program is in it, which is right.
    for d in ["files", "info", ""] {
        let _ = fs::remove_dir(drive.join(d));
    }
}
