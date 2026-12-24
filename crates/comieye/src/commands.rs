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
    // Not closed at once, because the standard library reports a failed start through one of them.
    let flags = libc::CLOSE_RANGE_CLOEXEC as libc::c_int;
    let done = unsafe { libc::setsid() != -1 && libc::close_range(3, libc::c_uint::MAX, flags) == 0 };
    if done { Ok(()) } else { Err(io::Error::last_os_error()) }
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
    use comieye_core::db::Stamp;

    use super::*;

    /// What a command gets, from a program that writes its arguments with a zero byte after each.
    fn received(path: &str, title: &str, run: &[&str]) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let (script, out) = (dir.path().join("script"), dir.path().join("out"));
        std::fs::write(
            &script,
            "out=$1; shift; printf '%s\\0' \"$@\" >\"$out.part\"; mv \"$out.part\" \"$out\"",
        )
        .unwrap();
        let first = ["/bin/sh", script.to_str().unwrap(), out.to_str().unwrap()];
        let command = settings::Command {
            name: "test".into(),
            run: first.iter().chain(run).map(|a| a.to_string()).collect(),
        };
        let name = path.rsplit('/').next().unwrap().into();
        let stamp = Stamp { size: 0, mtime: 0 };
        start(&command, &BookRow { id: 1, path: path.into(), name, title: title.into(), stamp }).unwrap();
        for _ in 0..1000 {
            if let Ok(all) = std::fs::read_to_string(&out) {
                return all.strip_suffix('\0').unwrap().split('\0').map(String::from).collect();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the command did not run");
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
    fn a_command_that_does_not_exist_is_an_error() {
        let command = settings::Command { name: "x".into(), run: vec!["/no/such/program".into()] };
        let stamp = Stamp { size: 0, mtime: 0 };
        let book = BookRow { id: 1, path: "/a.zip".into(), name: "a.zip".into(), title: "".into(), stamp };
        assert_eq!(start(&command, &book).unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
