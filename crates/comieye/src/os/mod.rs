//! What works differently on each operating system. The other modules call these functions and do not ask which
//! system it is, besides the ones that open other programs.
//!
//! For another system, write a file with the same functions as `unix.rs` and `linux.rs` together.

#[cfg_attr(target_os = "macos", path = "macos.rs")]
mod linux;
mod unix;

pub use linux::{allow_more_open_files, this_program};
pub use unix::*;
