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
    server::{AppState, Shared},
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
}
