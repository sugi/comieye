use std::{io, os::unix::process::CommandExt, process::Command};

pub fn this_program() -> io::Result<Command> {
    let mut c = Command::new(std::env::current_exe()?);
    c.arg0("comieye");
    Ok(c)
}

/// macOS allows 256 open files at first, which is too few for a server with many books and browsers.
pub fn allow_more_open_files() {
    // The most that the system accepts for a process without a limit of its own.
    const MOST: libc::rlim_t = 10240;
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: both calls get a valid `rlimit`.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0 && limit.rlim_cur < MOST {
            limit.rlim_cur = MOST.min(limit.rlim_max);
            libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
        }
    }
}

pub(super) unsafe fn close_at_exec() -> bool {
    for fd in 3..unsafe { libc::getdtablesize() } {
        // Fails for the numbers that are not in use.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    true
}

/// For the whole process. The values are from `sys/resource.h`. The crate `libc` does not have them.
pub(super) unsafe fn lower_disk_priority() {
    const DISK: libc::c_int = 0;
    const WHOLE_PROCESS: libc::c_int = 0;
    const THROTTLE: libc::c_int = 3;
    unsafe extern "C" {
        fn setiopolicy_np(kind: libc::c_int, scope: libc::c_int, policy: libc::c_int) -> libc::c_int;
    }
    unsafe { setiopolicy_np(DISK, WHOLE_PROCESS, THROTTLE) };
}
