//! What a scan of the running program could not read.

#[expect(dead_code, reason = "other tests use the rest")]
mod common;

use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader},
    net::SocketAddr,
    path::Path,
    process::{Child, Command, Stdio},
};

use common::{ask, wait_until};
use serde_json::{Value, json};

struct Program {
    child: Child,
    address: SocketAddr,
    cookie: String,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(data: &Path, args: &[&str]) -> Program {
    let mut child = Command::new(env!("CARGO_BIN_EXE_comieye"))
        .args(args)
        .env("COMIEYE_DATA", data)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let address = line.split_once("http://").unwrap().1.split('/').next().unwrap().parse().unwrap();
    let token =
        serde_json::from_str::<Value>(&line).map_or(String::new(), |v| v["token"].as_str().unwrap().into());
    Program { child, address, cookie: format!("comieye={token}") }
}

impl Program {
    fn scan(&self, method: &str) -> Value {
        serde_json::from_str(&ask(self.address, method, "/api/scan", &self.cookie, "").body).unwrap()
    }

    /// The folders, the number of names and the number of changes after the running scan.
    fn left_out(&self) -> [Value; 3] {
        let mut status = Value::Null;
        wait_until("the scan ends", || {
            status = self.scan("GET");
            status["running"] == false
        });
        ["unreadable", "skipped", "changes"].map(|k| status[k].clone())
    }
}

#[test]
fn folders_and_names_that_cannot_be_read_are_reported_until_a_scan_can_read_them() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, here) = (dir.path().join("disk/comics"), dir.path().join("here"));
    #[cfg(unix)]
    let bad: OsString = std::os::unix::ffi::OsStringExt::from_vec(b"\xff.zip".into());
    // Half of a letter that takes two units.
    #[cfg(windows)]
    let bad: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[
        0xd800,
        b'.'.into(),
        b'z'.into(),
        b'i'.into(),
        b'p'.into(),
    ]);
    let bad = here.join(bad);
    fs::create_dir(&here).unwrap();
    // macOS refuses such a name.
    let skipped = fs::write(&bad, "").is_ok() as usize;
    assert!(skipped == 1 || cfg!(target_os = "macos"));
    fs::write(dir.path().join("settings.toml"), format!("[library]\nroots = [{gone:?}, {here:?}]\n"))
        .unwrap();

    let window = start(dir.path(), &["app"]);
    assert_eq!(window.left_out(), [json!([gone]), json!(skipped), json!(0)]);
    // Browsers get only the last part of the path.
    let browser = start(dir.path(), &["serve", "--address", "127.0.0.1:0"]);
    assert_eq!(browser.left_out(), [json!(["comics"]), json!(skipped), json!(0)]);
    assert_eq!(browser.scan("POST")["unreadable"], json!(["comics"]));
    browser.left_out();

    fs::create_dir_all(&gone).unwrap();
    let _ = fs::remove_file(&bad);
    window.scan("POST");
    assert_eq!(window.left_out(), [json!([]), json!(0), json!(0)]);
}
