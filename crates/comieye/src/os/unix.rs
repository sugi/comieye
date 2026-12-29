use std::{
    io,
    net::TcpListener,
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::Command,
};

use anyhow::{Result, ensure};
use tokio::signal::unix::{SignalKind, signal};

use super::linux::{close_at_exec, lower_disk_priority};

/// Lets a command go on after this process has ended. It is out of the reach of signals to comieye's process group,
/// and gets none of its files or pipes, not even the ones that comieye itself got from the program that started it.
pub fn detach(command: &mut Command) {
    // Files are not closed at once, because the standard library reports a failed start through one of them.
    let detach = || {
        let done = unsafe { libc::setsid() != -1 && close_at_exec() };
        if done { Ok(()) } else { Err(io::Error::last_os_error()) }
    };
    // SAFETY: `detach` only makes system calls that are allowed between fork and exec.
    unsafe { command.pre_exec(detach) };
}

/// Waits until the system asks this process to end.
pub async fn asked_to_end() {
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => drop(terminate.recv().await),
        Err(_) => std::future::pending().await,
    }
}

/// For this thread and the ones it starts from now on. On macOS for the whole process, which does nothing else after
/// this.
pub fn lower_priority() {
    // SAFETY: neither call takes a pointer. Who = 0 is the calling thread.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 19);
        lower_disk_priority();
    }
}

/// The socket that systemd opened for this process, as described in sd_listen_fds(3).
pub fn given_socket() -> Result<Option<TcpListener>> {
    let number = |name| std::env::var(name).ok().and_then(|v| v.parse::<u32>().ok());
    if number("LISTEN_PID") != Some(std::process::id()) {
        return Ok(None);
    }
    ensure!(number("LISTEN_FDS") == Some(1), "the socket unit must have exactly one ListenStream");
    // SAFETY: systemd opened descriptor 3 for this process, and nothing else here knows about it.
    let socket = unsafe { OwnedFd::from_raw_fd(3) };
    // The copy is closed in child processes. They would otherwise keep the port open.
    Ok(Some(socket.try_clone()?.into()))
}
