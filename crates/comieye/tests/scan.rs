//! What a scan of the running program could not read.

use std::{
    ffi::OsStr,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    os::unix::ffi::OsStrExt,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

struct Program {
    child: Child,
    address: String,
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
    let address = line.split_once("http://").unwrap().1.split('/').next().unwrap().into();
    let token =
        serde_json::from_str::<Value>(&line).map_or(String::new(), |v| v["token"].as_str().unwrap().into());
    Program { child, address, cookie: format!("comieye={token}") }
}

impl Program {
    fn scan(&self, method: &str) -> Value {
        let (to, cookie) = (&self.address, &self.cookie);
        let mut s = TcpStream::connect(to).unwrap();
        write!(s, "{method} /api/scan HTTP/1.1\r\nHost: {to}\r\nOrigin: http://{to}\r\nCookie: {cookie}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        serde_json::from_str(out.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    /// The folders, the number of names and the number of changes after the running scan.
    fn left_out(&self) -> [Value; 3] {
        let limit = Instant::now() + Duration::from_secs(60);
        loop {
            let status = self.scan("GET");
            if status["running"] == false {
                return ["unreadable", "skipped", "changes"].map(|k| status[k].clone());
            }
            assert!(Instant::now() < limit, "the scan does not end: {status}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn folders_and_names_that_cannot_be_read_are_reported_until_a_scan_can_read_them() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, here) = (dir.path().join("disk/comics"), dir.path().join("here"));
    let bad = here.join(OsStr::from_bytes(b"\xff.zip"));
    fs::create_dir(&here).unwrap();
    fs::write(&bad, "").unwrap();
    fs::write(dir.path().join("settings.toml"), format!("[library]\nroots = [{gone:?}, {here:?}]\n"))
        .unwrap();

    let window = start(dir.path(), &["app"]);
    assert_eq!(window.left_out(), [json!([gone]), json!(1), json!(0)]);
    // Browsers get only the last part of the path.
    let browser = start(dir.path(), &["serve", "--address", "127.0.0.1:0"]);
    assert_eq!(browser.left_out(), [json!(["comics"]), json!(1), json!(0)]);

    fs::create_dir_all(&gone).unwrap();
    fs::remove_file(&bad).unwrap();
    window.scan("POST");
    assert_eq!(window.left_out(), [json!([]), json!(0), json!(0)]);
}
