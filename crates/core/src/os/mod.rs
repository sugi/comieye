//! What works differently on each operating system. The other modules call these functions and do not ask which
//! system it is, besides `places` and `trash`.
//!
//! For another system, write a file with the same functions as `windows.rs`, or as `unix.rs` and `linux.rs` together.

#[cfg(unix)]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
mod linux;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use linux::*;
#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;
