//! The owner's own commands, from the settings file.

use std::{
    ffi::{OsStr, OsString},
    io,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
};

use comieye_core::{db::BookRow, settings};

/// Starts a command for a book. It goes on after comieye has ended.
pub fn start(command: &settings::Command, book: &BookRow) -> io::Result<()> {
    let title = book.display_title();
    let values = [
        ("{path}", book.path.as_os_str()),
        ("{dir}", book.path.parent().unwrap_or(&book.path).as_os_str()),
        ("{title}", title.as_ref()),
    ];
    let mut run = command.run.iter().map(|entry| fill(entry, &values));
    let mut c = Command::new(run.next().ok_or(io::ErrorKind::InvalidInput)?);
    c.args(run).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: `detach` only makes system calls that are allowed between fork and exec.
    unsafe { c.pre_exec(detach) };
    let mut child = c.spawn()?;
    // Without this, it would stay as a zombie until comieye ends.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Out of the reach of signals to comieye's process group, and with none of its files or pipes, not even the ones
/// that comieye itself got from the program that started it.
fn detach() -> io::Result<()> {
    let done = unsafe { libc::setsid() != -1 && close_at_exec() };
    if done { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// All files except standard input and output. Not closed at once, because the standard library reports a failed
/// start through one of them.
#[cfg(target_os = "linux")]
unsafe fn close_at_exec() -> bool {
    unsafe { libc::close_range(3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC as libc::c_int) == 0 }
}

#[cfg(not(target_os = "linux"))]
unsafe fn close_at_exec() -> bool {
    for fd in 3..unsafe { libc::getdtablesize() } {
        // Fails for the numbers that are not in use.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    true
}

/// Replaces each name once. What is put in is not searched again.
fn fill(entry: &str, values: &[(&str, &OsStr)]) -> OsString {
    let (mut out, mut rest) = (OsString::new(), entry);
    while let Some(at) = rest.find('{') {
        out.push(&rest[..at]);
        rest = &rest[at..];
        let known = values.iter().copied().find(|(name, _)| rest.starts_with(name));
        let (name, value) = known.unwrap_or(("{", "{".as_ref()));
        out.push(value);
        rest = &rest[name.len()..];
    }
    out.push(rest);
    out
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, File},
        io::Read,
        os::fd::FromRawFd,
        time::{Duration, Instant},
    };

    use comieye_core::db::Stamp;

    use super::*;
    use crate::testing::wait_until;

    fn command(run: &[&str]) -> settings::Command {
        settings::Command { name: "test".into(), run: run.iter().map(|a| a.to_string()).collect() }
    }

    fn book(path: &str, title: &str) -> BookRow {
        let name = path.rsplit('/').next().unwrap().into();
        BookRow { id: 1, path: path.into(), name, title: title.into(), stamp: Stamp { size: 0, mtime: 0 } }
    }

    /// What a command gets, from a program that writes its arguments with a zero byte after each.
    fn received(path: &str, title: &str, run: &[&str]) -> Vec<String> {
        const SCRIPT: &str = r#"out=$1; shift; printf '%s\0' "$@" >"$out.part"; mv "$out.part" "$out""#;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let first = ["/bin/sh", "-c", SCRIPT, "sh", out.to_str().unwrap()];
        start(&command(&[&first, run].concat()), &book(path, title)).unwrap();
        wait_until("the command has run", || out.exists());
        let all = fs::read_to_string(&out).unwrap();
        all.strip_suffix('\0').unwrap().split('\0').map(String::from).collect()
    }

    #[test]
    fn a_command_gets_the_exact_values() {
        for (dir, file) in [
            ("/books", "plain.zip"),
            ("/books/two  words ", " it's \"quoted\" $HOME `id` \\ * ; & | <>.zip"),
            ("/本棚/作者 ［あ］", "-第01巻　日本語.zip"),
            ("/books/-rf", "line\nbreak\t.zip"),
        ] {
            let path = format!("{dir}/{file}");
            let title = file.strip_suffix(".zip").unwrap();
            let got = received(&path, "", &["{path}", "{dir}", "{title}", "--to={dir}/new/{title}.cbz", ""]);
            assert_eq!(got, [&path, dir, title, &format!("--to={dir}/new/{title}.cbz"), ""]);
        }
    }

    #[test]
    fn values_are_put_in_once() {
        let got = received(
            "/{title}/{dir}.zip",
            "{path} {title}",
            &["{title}{path}", "{dir}", "{{path}}", "{x} {"],
        );
        assert_eq!(got, ["{path} {title}/{title}/{dir}.zip", "/{title}", "{/{title}/{dir}.zip}", "{x} {"]);
    }

    #[test]
    fn a_command_does_not_hold_a_pipe_of_comieye_open() {
        let mut pipe = [0; 2];
        assert_eq!(unsafe { libc::pipe(pipe.as_mut_ptr()) }, 0);
        let [mut read, write] = pipe.map(|fd| unsafe { File::from_raw_fd(fd) });
        let begin = Instant::now();
        start(&command(&["/bin/sleep", "20"]), &book("/a.zip", "")).unwrap();
        drop(write);
        assert_eq!(read.read(&mut [0]).unwrap(), 0);
        assert!(begin.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_command_that_does_not_exist_is_an_error() {
        let e = start(&command(&["/no/such/program"]), &book("/a.zip", "")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
    }
}
