//! A running server for the tests of all modules.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::Arc,
    thread::JoinHandle,
    time::Duration,
};

use comieye_core::{
    book::{Book, PageSource},
    places::Places,
    settings::Settings,
};
use tempfile::TempDir;

use crate::{
    books::Books,
    caller::Access,
    scan, serve,
    server::{self, AppState, Shared, Ui},
};

#[path = "../tests/common/mod.rs"]
mod common;
pub use common::*;

pub const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// The cookie of the window that `desktop` serves.
pub const WINDOW: &str = "comieye=secret";

pub fn data() -> Arc<TempDir> {
    Arc::new(tempfile::tempdir().unwrap())
}

/// `comieye app` with its data in this folder.
pub fn desktop(dir: &TempDir, settings: Settings) -> AppState {
    let places = Places::inside(dir.path().into());
    let books = Books::new(scan::options(&places));
    AppState::new(places, settings, Access::Desktop("secret".into()), books).unwrap()
}

/// `comieye serve` with its data in this folder.
pub fn web(dir: &TempDir, settings: Settings) -> AppState {
    let state = serve::state(Places::inside(dir.path().into()), settings, LOOPBACK).unwrap();
    Arc::into_inner(state).unwrap()
}

/// Opens a book that has the number 1 and no file.
pub fn open_book(state: &mut AppState, source: impl PageSource + 'static) {
    state.books = Books::with_open(Book::new(Arc::new(source), None, |_| {}));
    let row = "INSERT OR IGNORE INTO books (id, path, name, sort_key, size, mtime, added_at) VALUES (1, 't', 't', '', 0, 0, 0)";
    state.db.write(|c| Ok(c.execute(row, [])?)).unwrap();
}

pub struct Server {
    pub address: SocketAddr,
    pub state: Shared,
    pub thread: JoinHandle<()>,
    pub dir: Arc<TempDir>,
}

impl Server {
    /// Listens on a free port.
    pub fn start(dir: Arc<TempDir>, state: AppState, idle_exit: Duration) -> Self {
        let state = Arc::new(state);
        let listener = TcpListener::bind((LOOPBACK, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let served = state.clone();
        let thread = std::thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                serve::serve(listener, served.clone(), serve::idle(&served, idle_exit)).await.unwrap();
            });
        });
        Self { address, state, thread, dir }
    }

    pub fn open(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> TcpStream {
        open(self.address, method, path, headers, body)
    }

    pub fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
        Answer::read(self.open(method, path, headers, body))
    }

    pub fn ask(&self, method: &str, path: &str, cookie: &str, body: &str) -> Answer {
        ask(self.address, method, path, cookie, body)
    }

    pub fn get(&self, path: &str, cookie: &str) -> Answer {
        self.send("GET", path, &[("Cookie", cookie)], "")
    }

    /// The paths of the router, the files of the UI, and some that do not exist.
    pub fn paths(&self) -> Vec<String> {
        // axum has no other way to list its routes.
        let router = format!("{:?}", server::router(self.state.clone()));
        let routes = router.split('"').filter(|t| t.starts_with('/') && !t.contains("__private"));
        let values = [("{id}", "1"), ("{key}", "view.fit"), ("{session}", "1"), ("{number}", "0")];
        let routes =
            routes.map(|r| values.iter().fold(r.to_string(), |r, (name, value)| r.replace(name, value)));
        let files = Ui::iter().map(|f| format!("/{f}"));
        let others = ["/none", "/api/none", "/login/../main.js", "/login/login.css/../../main.js"];
        let paths: Vec<_> = routes.chain(files).chain(others.map(String::from)).collect();
        for known in [
            "/",
            "/main.js",
            "/api/library",
            "/api/scan",
            "/api/books/1/stream",
            "/api/books/1/settings/view.fit",
        ] {
            assert!(paths.contains(&known.to_string()), "{known} is not in {paths:?}");
        }
        assert!(paths.iter().all(|p| !p.contains('{')), "give the new parameter a value: {paths:?}");
        paths
    }

    /// With a wrong cookie, the answer must not even tell which of the paths exist.
    pub fn check_cookies(&self, paths: &[String], wrong: &[&str], right: &str) {
        for path in paths {
            for method in ["GET", "HEAD", "POST", "PUT", "DELETE", "PATCH", "OPTIONS"] {
                for cookie in wrong {
                    let a = self.ask(method, path, cookie, "{}");
                    assert_eq!((a.status, &*a.body), (401, ""), "{method} {path} with {cookie:?}");
                }
            }
            assert_ne!(self.ask("HEAD", path, right, "").status, 401, "{path}");
        }
    }
}
