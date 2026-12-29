use std::io;

use rustix::process::{Resource, Rlimit, setrlimit};

/// Ends this process when it uses more than this many bytes. Nothing of its memory is written to disk then.
pub fn limit_memory(most: u64) -> io::Result<()> {
    for (what, most) in [(Resource::Data, most), (Resource::Core, 0)] {
        setrlimit(what, Rlimit { current: Some(most), maximum: Some(most) })?;
    }
    Ok(())
}
