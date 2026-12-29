//! What `comieye app` and the desktop window say to each other on standard input and output.

#[expect(dead_code, reason = "other tests use the rest")]
mod common;

use std::{
    fs,
    io::{BufRead, BufReader, Lines, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

use common::{ask, wait_until};
use serde_json::{Value, json};
use testbooks::{tiny_pages, zip};

struct App {
    child: Child,
    lines: Lines<BufReader<ChildStdout>>,
}

impl App {
    fn start(data: &Path, book: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_comieye"))
            .arg("app")
            .arg(book)
            .env("COMIEYE_DATA", data)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        Self { child, lines }
    }

    fn hear(&mut self) -> Value {
        serde_json::from_str(&self.lines.next().unwrap().unwrap()).unwrap()
    }

    fn say(&mut self, line: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
    }

    fn ends(mut self) {
        wait_until("the program ends", || self.child.try_wait().unwrap().is_some());
        assert!(self.child.wait().unwrap().success());
    }
}

#[test]
fn the_window_gets_the_address_and_the_place_of_each_book_that_it_asks_for() {
    let dir = tempfile::tempdir().unwrap();
    let [one, two, none] = ["1.zip", "本 2.zip", "none.zip"].map(|n| dir.path().join(n));
    for book in [&one, &two] {
        fs::write(book, zip(&tiny_pages(2, 236), false)).unwrap();
    }
    let mut app = App::start(dir.path(), &one);
    let started = app.hear();
    let (address, page) =
        started["url"].as_str().unwrap().strip_prefix("http://").unwrap().split_once('/').unwrap();
    assert_eq!(page, "#/read/1");
    let cookie = format!("comieye={}", started["token"].as_str().unwrap());
    assert_eq!(ask(address.parse().unwrap(), "GET", "/api/library", &cookie, "").status, 200);

    app.say("not for this version");
    app.say(&json!({ "open": two }).to_string());
    assert_eq!(app.hear(), json!({ "page": "#/read/2" }));
    app.say(&json!({ "open": none }).to_string());
    let error = app.hear()["error"].as_str().unwrap().to_string();
    assert!(error.starts_with(&format!("{}: ", none.display())), "{error}");
    app.say(&json!({ "open": one }).to_string());
    assert_eq!(app.hear(), json!({ "page": "#/read/1" }));

    drop(app.child.stdin.take());
    app.ends();
}

/// The window waits for the end of its pipe, and a command that goes on must not hold that open.
#[test]
fn a_command_that_goes_on_does_not_keep_the_window_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("1.zip");
    fs::write(&book, zip(&tiny_pages(2, 236), false)).unwrap();
    let wait = if cfg!(windows) { r#"["ping", "-n", "20", "127.0.0.1"]"# } else { r#"["sleep", "20"]"# };
    let settings = format!("[[commands]]\nname = \"Wait\"\nrun = {wait}\n");
    fs::write(dir.path().join("settings.toml"), settings).unwrap();
    let mut app = App::start(dir.path(), &book);
    let started = app.hear();
    let address = started["url"].as_str().unwrap().split('/').nth(2).unwrap().parse().unwrap();
    let cookie = format!("comieye={}", started["token"].as_str().unwrap());
    assert_eq!(ask(address, "POST", "/api/books/1/commands/0", &cookie, "").status, 204);
    let begin = Instant::now();
    drop(app.child.stdin.take());
    assert!(app.lines.next().is_none());
    assert!(begin.elapsed() < Duration::from_secs(10));
    app.ends();
}

#[test]
fn the_window_is_told_why_comieye_cannot_start() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("settings.toml"), "nonsense").unwrap();
    let mut app = App::start(dir.path(), &dir.path().join("a.zip"));
    assert!(app.hear()["error"].as_str().unwrap().contains("settings.toml"));
    app.ends();
}
