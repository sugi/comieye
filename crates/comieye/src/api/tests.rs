use std::{
    io::Read,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

use comieye_core::{
    Result,
    book::{PageData, PageSize, PageSource},
    error::Cancel,
    image::Pixels,
    settings::Settings,
};

use crate::testing::{LONG, Server, ask, data, desktop, open_book};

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

fn serve(pages: usize, unpacked: usize) -> (Server, Arc<Recorder>) {
    let names = (0..pages).map(|p| format!("{p}.jpg")).collect();
    let source = Arc::new(Recorder { names, unpacked: AtomicUsize::new(unpacked), read: Mutex::default() });
    let dir = data();
    let mut state = desktop(&dir, Settings::default());
    open_book(&mut state, Source(source.clone()));
    (Server::start(dir, state, LONG), source)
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
    let (s, source) = serve(3, 3);
    let wrong = ["", "comieye=", "comieye=wrong!", "comieye=secret2", "other=secret", "comieye-web=secret"];
    s.check_cookies(&s.paths(), &wrong, COOKIE);
    for cookie in wrong {
        assert_eq!(s.get(&stream_path(0, true, false), cookie).status, 401, "{cookie:?}");
    }
    assert!(source.read.lock().unwrap().is_empty());
    assert!(s.ask("POST", "/api/books/1/open", COOKIE, "").body.contains("\"pages\":3"));
    assert_eq!(s.ask("POST", "/api/books/2/open", COOKIE, "").status, 404);
}

#[test]
fn a_stream_sends_units_in_reading_order_to_the_end() {
    let (s, _) = serve(12, 12);
    let forward = s.get(&stream_path(5, true, false), COOKIE).body;
    assert_eq!(units_in(&forward), (5..12).collect::<Vec<_>>());
    let backward = s.get(&stream_path(5, false, false), COOKIE).body;
    assert_eq!(units_in(&backward), (0..=5).rev().collect::<Vec<_>>());
    let spreads = s.get(&stream_path(0, true, true), COOKIE).body;
    assert_eq!(units_in(&spreads), (0..7).collect::<Vec<_>>());
}

#[test]
fn no_page_of_a_closed_stream_is_started() {
    let (s, source) = serve(4000, 4000);
    let mut stream = s.open("GET", &stream_path(0, true, false), &[("Cookie", COOKIE)], "");
    stream.read_exact(&mut [0; 1000]).unwrap();
    drop(stream);
    std::thread::sleep(Duration::from_millis(300));
    let started = source.read.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(source.read.lock().unwrap().len(), started);
    assert!((1..4000).contains(&started));
}

#[test]
fn a_reader_that_stops_reading_stops_the_work() {
    let (s, source) = serve(4000, 4000);
    let mut stream = s.open("GET", &stream_path(0, true, false), &[("Cookie", COOKIE)], "");
    stream.read_exact(&mut [0; 1000]).unwrap();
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
    let (s, source) = serve(5, 3);
    let path = |have| format!("/api/books/1/units?spread=true&shift=false&have={have}");
    let first = s.get(&path(0), COOKIE).body;
    assert!(first.contains("\"complete\":false"), "{first}");
    let to = s.address;
    let later = std::thread::spawn(move || ask(to, "GET", &path(2), COOKIE, ""));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!later.is_finished());
    source.unpacked.store(5, SeqCst);
    let later = later.join().unwrap().body;
    assert!(later.contains("{\"units\":[[0],[1,2],[3,4]],\"complete\":true}"), "{later}");
}

#[test]
fn a_stored_value_that_does_not_fit_any_more_blocks_no_other_change() {
    let (s, _) = serve(1, 1);
    let book = |key: &str, json: &str| s.ask("PUT", &format!("/api/books/1/settings/{key}"), COOKIE, json);
    assert!(book("enhance.target_black", "100").body.contains("\"target_black\":100"));
    assert_eq!(s.ask("PUT", "/api/settings/enhance.target_white", COOKIE, "90").status, 200);

    let spread = book("view.spread", "true");
    assert!(spread.status == 200 && spread.body.contains("\"spread\":true"), "{}", spread.body);

    let wrong = book("enhance.target_black", "95");
    assert_eq!(wrong.status, 400, "{}", wrong.body);
    assert!(wrong.body.contains("target_black must be below target_white"), "{}", wrong.body);

    // The two values of the book fit together again, so a new one must fit the other.
    assert!(book("enhance.target_white", "150").body.contains("\"target_black\":100,"));
    assert_eq!(book("enhance.target_white", "95").status, 400);
    let now = s.get("/api/books/1/settings", COOKIE).body;
    assert!(
        now.contains(
            "\"own\":{\"enhance.target_black\":100,\"enhance.target_white\":150,\"view.spread\":true}"
        ),
        "{now}"
    );
}

#[test]
fn the_window_sees_and_changes_the_settings_file() {
    let (s, _) = serve(1, 1);
    let file = || std::fs::read_to_string(s.dir.path().join("settings.toml"));
    assert!(s.get("/api/library", COOKIE).body.contains("\"can_change_settings\":true"));
    assert_eq!(s.get("/api/settings", COOKIE).status, 200);
    assert!(file().is_err());
    assert_eq!(s.ask("PUT", "/api/settings/library.allow_delete_from_web", COOKIE, "true").status, 200);
    assert!(file().unwrap().contains("allow_delete_from_web = true"));
    assert_eq!(s.ask("DELETE", "/api/settings/library.allow_delete_from_web", COOKIE, "").status, 200);
    assert!(!file().unwrap().contains("allow_delete_from_web"));
}
