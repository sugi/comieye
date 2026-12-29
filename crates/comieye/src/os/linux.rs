use std::{io, os::unix::process::CommandExt, process::Command};

/// Still this program after an update has replaced its file.
pub fn this_program() -> io::Result<Command> {
    let mut c = Command::new("/proc/self/exe");
    c.arg0("comieye");
    Ok(c)
}

/// The usual limit is enough here.
pub fn allow_more_open_files() {}

pub(super) unsafe fn close_at_exec() -> bool {
    unsafe { libc::close_range(3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC as libc::c_int) == 0 }
}

pub(super) unsafe fn lower_disk_priority() {
    const IDLE_DISK_CLASS: libc::c_int = 3 << 13;
    unsafe { libc::syscall(libc::SYS_ioprio_set, 1, 0, IDLE_DISK_CLASS) };
}
