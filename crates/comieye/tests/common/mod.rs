//! Plain HTTP and waiting. The tests inside the program use this file too.

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

/// More than anything here takes, also on a busy computer.
pub const LONG: Duration = Duration::from_secs(60);

pub struct Answer {
    pub status: u16,
    pub head: String,
    pub body: String,
}

impl Answer {
    pub fn read(mut from: TcpStream) -> Self {
        let mut out = Vec::new();
        from.read_to_end(&mut out).unwrap();
        let text = String::from_utf8_lossy(&out);
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        Self { status: head[9..12].parse().unwrap(), head: head.into(), body: body.into() }
    }

    pub fn cookie(&self) -> String {
        let line = self.head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).expect("a cookie");
        line.split(';').next().unwrap().into()
    }
}

/// Sends a request and leaves the answer to be read.
pub fn open(to: SocketAddr, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> TcpStream {
    let host = to.to_string();
    let mut all =
        vec![("Host", host.as_str()), ("Connection", "close"), ("Content-Type", "application/json")];
    for h in headers {
        all.retain(|(name, _)| *name != h.0);
        all.push(*h);
    }
    let lines: String = all.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
    let length = body.len();
    let mut s = TcpStream::connect(to).unwrap();
    s.set_read_timeout(Some(LONG)).unwrap();
    // In one piece. A server that refuses the request closes the connection, and what comes after that resets it.
    let all = format!("{method} {path} HTTP/1.1\r\n{lines}Content-Length: {length}\r\n\r\n{body}");
    s.write_all(all.as_bytes()).unwrap();
    s
}

/// Asks the way a page of the server itself does.
pub fn ask(to: SocketAddr, method: &str, path: &str, cookie: &str, body: &str) -> Answer {
    Answer::read(open(to, method, path, &[("Cookie", cookie), ("Origin", &format!("http://{to}"))], body))
}

/// Fails when it would wait forever. How long something takes depends on what else the computer does.
pub fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let limit = Instant::now() + LONG;
    while !is_so() {
        assert!(Instant::now() < limit, "waited too long until {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
