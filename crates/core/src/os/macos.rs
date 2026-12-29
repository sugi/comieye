use std::{io, time::Duration};

use rustix::process::{Resource, Rlimit, setrlimit};

use super::end_at_once;

/// Ends this process when it uses more than this many bytes. Nothing of its memory is written to disk then.
///
/// macOS counts everything that is mapped against its limits, which is hundreds of GiB from the start, and refuses
/// lower ones. So a thread looks at the memory in use, and what is used between two looks can go over the limit.
pub fn limit_memory(most: u64) -> io::Result<()> {
    if memory_in_use()? > most {
        return Err(io::ErrorKind::OutOfMemory.into());
    }
    std::thread::spawn(move || {
        while memory_in_use().is_ok_and(|n| n <= most) {
            std::thread::sleep(Duration::from_millis(2));
        }
        end_at_once()
    });
    Ok(setrlimit(Resource::Core, Rlimit { current: Some(0), maximum: Some(0) })?)
}

fn memory_in_use() -> io::Result<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v0>::zeroed();
    // SAFETY: the buffer is of the type that belongs to this flavor, and all zeros are a value of it.
    let (done, usage) = unsafe {
        let done = libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V0, usage.as_mut_ptr().cast());
        (done, usage.assume_init())
    };
    if done == 0 { Ok(usage.ri_phys_footprint) } else { Err(io::Error::last_os_error()) }
}
