use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

use comieye_core::{
    Result,
    book::{Book, PageData, PageSize, PageSource},
    error::Cancel,
    image::Pixels,
    places::Places,
    settings::Settings,
};

use crate::{books::Books, caller::Access, server};

/// Remembers which pages were asked for, and can hold back later pages like a solid archive.
struct Recorder {
    names: Vec<String>,
    unpacked: AtomicUsize,
    read: Mutex<Vec<usize>>,
}

struct Source(Arc<Recorder>);

impl PageSource for Source {
    fn names(&self) -> &[String] {
        &self.0.names
    }

    fn read(&self, page: usize, _: (u32, u32), cancel: &Cancel) -> Result<PageData> {
        self.0.read.lock().unwrap().push(page);
        std::thread::sleep(Duration::from_millis(5));
        cancel.check()?;
        Ok(PageData::Pixels(Pixels { w: 600, h: 900, channels: 1, data: vec![page as u8; 600 * 900] }))
    }

    fn size(&self, page: usize, cancel: &Cancel) -> Result<PageSize> {
        while self.0.unpacked.load(SeqCst) <= page {
            cancel.check()?;
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(PageSize::Pixels { w: 600, h: 900 })
    }

    fn is_sequential(&self) -> bool {
        true
    }
}

const TOKEN: &str = "secret";

fn serve(pages: usize, unpacked: usize) -> (SocketAddr, Arc<Recorder>) {
    let names = (0..pages).map(|p| format!("{p}.jpg")).collect();
    let source = Arc::new(Recorder { names, unpacked: AtomicUsize::new(unpacked), read: Mutex::default() });
    let books = Books::with_open(Book::new(Arc::new(Source(source.clone())), None, |_| {}));
    let dir = tempfile::tempdir().unwrap();
    let access = Access::Desktop(TOKEN.into());
    let state = server::AppState::new(Places::inside(dir.path().into()), Settings::default(), access, books);
    let state = Arc::new(state.unwrap());
    let row = "INSERT INTO books (id, path, name, sort_key, size, mtime, added_at) VALUES (1, 'test', 'test', '', 0, 0, 0)";
    state.db.write(|c| Ok(c.execute(row, [])?)).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let _dir = dir;
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), server::router(state)).await
        })
    });
    (address, source)
}

fn request(to: SocketAddr, method: &str, path: &str, cookie: &str) -> TcpStream {
    let mut s = TcpStream::connect(to).unwrap();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: {to}\r\nCookie: {cookie}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
        .unwrap();
    s
}

pub(super) fn answer(to: SocketAddr, method: &str, path: &str, cookie: &str) -> String {
    let mut out = Vec::new();
    request(to, method, path, cookie).read_to_end(&mut out).unwrap();
    String::from_utf8_lossy(&out).into_owned()
}

const COOKIE: &str = "other=1; comieye=secret";

fn stream_path(unit: usize, forward: bool, spread: bool) -> String {
    format!(
        "/api/books/1/stream?w=600&h=900&fit=both&upscale=false&rtl=true&shift=false&spread={spread}&unit={unit}&forward={forward}"
    )
}

fn units_in(answer: &str) -> Vec<usize> {
    answer
        .match_indices("{\"unit\":")
        .map(|(i, m)| {
            let rest = &answer[i + m.len()..];
            rest[..rest.find(',').unwrap()].parse().unwrap()
        })
        .collect()
}

#[test]
fn every_path_needs_the_token() {
    let (to, source) = serve(3, 3);
    let paths = [
        ("GET", "/"),
        ("GET", "/main.js"),
        ("GET", "/none"),
        ("POST", "/api/books/1/open"),
        ("GET", "/api/actions"),
        ("POST", "/api/books/1/trash"),
        ("POST", "/api/books/1/commands/0"),
        ("GET", &stream_path(0, true, false)),
    ];
    for (method, path) in paths {
        for cookie in ["", "comieye=", "comieye=wrong!", "comieye=secret2", "other=secret"] {
            assert!(answer(to, method, path, cookie).starts_with("HTTP/1.1 401"), "{path} with {cookie:?}");
        }
    }
    assert!(source.read.lock().unwrap().is_empty());
    assert!(answer(to, "POST", "/api/books/1/open", COOKIE).contains("\"pages\":3"));
    assert!(answer(to, "POST", "/api/books/2/open", COOKIE).starts_with("HTTP/1.1 404"));
}

#[test]
fn a_stream_sends_units_in_reading_order_to_the_end() {
    let (to, _) = serve(12, 12);
    let forward = answer(to, "GET", &stream_path(5, true, false), COOKIE);
    assert_eq!(units_in(&forward), (5..12).collect::<Vec<_>>());
    let backward = answer(to, "GET", &stream_path(5, false, false), COOKIE);
    assert_eq!(units_in(&backward), (0..=5).rev().collect::<Vec<_>>());
    let spreads = answer(to, "GET", &stream_path(0, true, true), COOKIE);
    assert_eq!(units_in(&spreads), (0..7).collect::<Vec<_>>());
}

#[test]
fn no_page_of_a_closed_stream_is_started() {
    let (to, source) = serve(4000, 4000);
    let mut s = request(to, "GET", &stream_path(0, true, false), COOKIE);
    s.read_exact(&mut [0; 1000]).unwrap();
    drop(s);
    std::thread::sleep(Duration::from_millis(300));
    let started = source.read.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(source.read.lock().unwrap().len(), started);
    assert!((1..4000).contains(&started));
}

#[test]
fn a_reader_that_stops_reading_stops_the_work() {
    let (to, source) = serve(4000, 4000);
    let mut s = request(to, "GET", &stream_path(0, true, false), COOKIE);
    s.read_exact(&mut [0; 1000]).unwrap();
    let mut started = 0;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let now = source.read.lock().unwrap().len();
        if now == started {
            break;
        }
        started = now;
    }
    assert!((1..4000).contains(&started));
}

#[test]
fn the_list_of_a_book_that_is_still_unpacking_arrives_in_parts() {
    let (to, source) = serve(5, 3);
    let path = |have| format!("/api/books/1/units?spread=true&shift=false&have={have}");
    let first = answer(to, "GET", &path(0), COOKIE);
    assert!(first.contains("\"complete\":false"), "{first}");
    let later = std::thread::spawn(move || answer(to, "GET", &path(2), COOKIE));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!later.is_finished());
    source.unpacked.store(5, SeqCst);
    let later = later.join().unwrap();
    assert!(later.contains("{\"units\":[[0],[1,2],[3,4]],\"complete\":true}"), "{later}");
}

fn put(to: SocketAddr, path: &str, json: &str) -> String {
    let mut s = TcpStream::connect(to).unwrap();
    let length = json.len();
    write!(s, "PUT {path} HTTP/1.1\r\nHost: {to}\r\nCookie: {COOKIE}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\r\n{json}")
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn a_stored_value_that_does_not_fit_any_more_blocks_no_other_change() {
    let (to, _) = serve(1, 1);
    let book = |key: &str, json: &str| put(to, &format!("/api/books/1/settings/{key}"), json);
    assert!(book("enhance.target_black", "100").contains("\"target_black\":100"));
    assert!(put(to, "/api/settings/enhance.target_white", "90").starts_with("HTTP/1.1 200"));

    let spread = book("view.spread", "true");
    assert!(spread.starts_with("HTTP/1.1 200") && spread.contains("\"spread\":true"), "{spread}");

    let wrong = book("enhance.target_black", "95");
    assert!(wrong.starts_with("HTTP/1.1 400"), "{wrong}");
    assert!(wrong.contains("target_black must be below target_white"), "{wrong}");

    // The two values of the book fit together again, so a new one must fit the other.
    assert!(book("enhance.target_white", "150").contains("\"target_black\":100,"));
    assert!(book("enhance.target_white", "95").starts_with("HTTP/1.1 400"));
    let now = answer(to, "GET", "/api/books/1/settings", COOKIE);
    assert!(
        now.contains(
            "\"own\":{\"enhance.target_black\":100,\"enhance.target_white\":150,\"view.spread\":true}"
        ),
        "{now}"
    );
}
