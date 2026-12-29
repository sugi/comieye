//! Starts the program the way a systemd socket unit does.
#![cfg(unix)]

mod common;

use std::{
    io::Write,
    net::TcpListener,
    os::fd::OwnedFd,
    path::Path,
    process::{Child, Command, Stdio},
};

use common::{Answer, ask, open, wait_until};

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

fn ends(mut child: Child) {
    wait_until("the program ends", || child.try_wait().unwrap().is_some());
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
    let login = ask(to, "POST", "/api/login", "", "{\"password\":\"correct horse\"}");
    assert_eq!(login.status, 204, "{}", login.body);
    let cookie = login.cookie();
    ends(first);

    // Waits in the socket until the next program takes it.
    let waiting = open(to, "GET", "/api/library", &[("Cookie", &cookie)], "");
    let second = start(&listener, dir.path());
    assert_eq!(Answer::read(waiting).status, 200);
    ends(second);
}
