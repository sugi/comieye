use std::{fs::File, io::IsTerminal, sync::Mutex};

use anyhow::{Context, Result};
use comieye_core::{db::Db, error::Cancel, places::Places, thumbs};

use crate::{
    jobs::{self, Report},
    scan::options,
};

#[derive(clap::Args)]
pub struct Args {
    /// Reports in JSON, reads ids of books to do first from standard input, and ends with the parent process.
    #[arg(long, required = true)]
    child: bool,
}

pub fn run(_: Args) -> Result<()> {
    static FIRST: Mutex<Vec<i64>> = Mutex::new(Vec::new());
    jobs::listen_to_parent(|line| {
        if let Ok(ids) = serde_json::from_str(line) {
            *FIRST.lock().unwrap() = ids;
        }
    });
    let report = |done, total| Report::Progress { done, total }.print();
    match make(true, &FIRST, &mut { report }) {
        Ok(changes) => {
            Report::Finished { changes: changes == Some(true), unreadable: vec![], skipped: 0 }.print()
        }
        Err(e) => Report::Failed { error: format!("{e:#}") }.print(),
    }
    Ok(())
}

/// For `comieye scan`, after the scan.
pub fn after_scan() -> Result<()> {
    let show = std::io::stderr().is_terminal();
    let mut progress = |done, total| {
        if show {
            eprint!("\rthumbnails: {done} of {total} ");
        }
    };
    if make(false, &Mutex::default(), &mut progress)?.is_none() {
        println!("another comieye is making the thumbnails");
    }
    Ok(())
}

/// Whether there was anything to do. `None` when it does not wait and another process is making them.
fn make(wait: bool, first: &Mutex<Vec<i64>>, progress: &mut dyn FnMut(usize, usize)) -> Result<Option<bool>> {
    lower_priority();
    let places = Places::from_env();
    let (db, thumbs) = (Db::library(&places.data)?, Db::thumbs(&places.data)?);
    let lock = File::create(places.data.join("thumbs.lock")).context("cannot create the thumbnail lock")?;
    if wait {
        lock.lock()?;
    } else if lock.try_lock().is_err() {
        return Ok(None);
    }
    Ok(Some(thumbs::make(&db, &thumbs, &options(&places), first, &Cancel::default(), progress)?))
}

/// For this thread and the ones it starts from now on. On macOS for the whole process, which does nothing else after this.
fn lower_priority() {
    // SAFETY: neither call takes a pointer. Who = 0 is the calling thread.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 19);
        lower_disk_priority();
    }
}

#[cfg(target_os = "linux")]
unsafe fn lower_disk_priority() {
    const IDLE_DISK_CLASS: libc::c_int = 3 << 13;
    unsafe { libc::syscall(libc::SYS_ioprio_set, 1, 0, IDLE_DISK_CLASS) };
}

/// The values are from `sys/resource.h`. The crate `libc` does not have them.
#[cfg(target_os = "macos")]
unsafe fn lower_disk_priority() {
    const DISK: libc::c_int = 0;
    const WHOLE_PROCESS: libc::c_int = 0;
    const THROTTLE: libc::c_int = 3;
    unsafe extern "C" {
        fn setiopolicy_np(kind: libc::c_int, scope: libc::c_int, policy: libc::c_int) -> libc::c_int;
    }
    unsafe { setiopolicy_np(DISK, WHOLE_PROCESS, THROTTLE) };
}
