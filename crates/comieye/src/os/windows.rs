use std::{
    io,
    net::TcpListener,
    os::windows::{io::AsRawHandle, process::CommandExt},
    process::Command,
};

use anyhow::Result;
use tokio::signal::windows::{ctrl_break, ctrl_close, ctrl_logoff, ctrl_shutdown};
use windows::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation},
    System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, GetCurrentProcess, IDLE_PRIORITY_CLASS, SetPriorityClass,
    },
};

/// Windows does not let anybody replace the file of a running program.
pub fn this_program() -> io::Result<Command> {
    std::env::current_exe().map(Command::new)
}

/// There is no such limit here.
pub fn allow_more_open_files() {}

/// Lets a command go on after this process has ended. It has no part in the terminal of comieye, and does not get the
/// pipes that comieye itself got from the program that started it.
pub fn detach(command: &mut Command) {
    command.creation_flags((CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP).0);
    for own in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {
        // SAFETY: the handles belong to this process. Without one, the call fails and changes nothing.
        let _ = unsafe { SetHandleInformation(HANDLE(own), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
    }
}

/// Waits until the system asks this process to end.
pub async fn asked_to_end() {
    let (Ok(mut a), Ok(mut b), Ok(mut c), Ok(mut d)) =
        (ctrl_break(), ctrl_close(), ctrl_logoff(), ctrl_shutdown())
    else {
        return std::future::pending().await;
    };
    tokio::select! { _ = a.recv() => (), _ = b.recv() => (), _ = c.recv() => (), _ = d.recv() => () }
}

/// For this process, which does nothing else after this, and the ones it starts. The background mode of Windows would
/// also be gentle to the disk, but it leaves a process only 32 MiB of memory.
pub fn lower_priority() {
    // SAFETY: the handle of the own process is always valid.
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), IDLE_PRIORITY_CLASS) };
}

/// Nothing on Windows opens a socket for this process.
pub fn given_socket() -> Result<Option<TcpListener>> {
    Ok(None)
}
