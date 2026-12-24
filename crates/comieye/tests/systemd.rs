//! Starts the program the way a systemd socket unit does.

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    os::fd::OwnedFd,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const PROGRAM: &str = env!("CARGO_BIN_EXE_comieye");

fn start(listener: &TcpListener, data: &Path) -> Child {
    let command = "LISTEN_PID=$$ LISTEN_FDS=1 exec \"$0\" serve --idle-exit-seconds 3 3<&0 0</dev/null";
    Command::new("sh")
        .args(["-c", command, PROGRAM])
        .env("COMIEYE_DATA", data)
        .stdin(OwnedFd::from(listener.try_clone().unwrap()))
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

fn send(to: SocketAddr, method: &str, path: &str, cookie: &str, body: &str) -> TcpStream {
    let mut s = TcpStream::connect(to).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let length = body.len();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: {to}\r\nOrigin: http://{to}\r\nCookie: {cookie}\r\n")
        .unwrap();
    write!(
        s,
        "Content-Type: application/json\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{body}"
    )
    .unwrap();
    s
}

fn answer(mut s: TcpStream) -> String {
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

/// Fails when the program would go on forever. How soon it ends depends on what else the computer does.
fn ends(mut child: Child) {
    let limit = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < limit, "the program did not end");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_login_survives_the_idle_exit_and_the_next_request_is_answered_by_a_new_program() {
    let dir = tempfile::tempdir().unwrap();
    let mut password = Command::new(PROGRAM)
        .arg("password")
        .env("COMIEYE_DATA", dir.path())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    password.stdin.take().unwrap().write_all(b"correct horse\n").unwrap();
    assert!(password.wait().unwrap().success());

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let to = listener.local_addr().unwrap();
    let first = start(&listener, dir.path());
    let login = answer(send(to, "POST", "/api/login", "", "{\"password\":\"correct horse\"}"));
    assert!(login.starts_with("HTTP/1.1 204"), "{login}");
    let cookie =
        login.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap();
    ends(first);

    // Waits in the socket until the next program takes it.
    let waiting = send(to, "GET", "/api/library", cookie, "");
    let second = start(&listener, dir.path());
    assert!(answer(waiting).starts_with("HTTP/1.1 200"));
    ends(second);
}
