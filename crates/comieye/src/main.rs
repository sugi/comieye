mod api;
mod app;
mod auth;
mod books;
mod caller;
mod commands;
mod correction;
mod error;
mod jobs;
mod page;
#[cfg_attr(not(target_os = "linux"), path = "no_portal.rs")]
mod portal;
mod scan;
mod serve;
mod server;
#[cfg(test)]
mod testing;
mod thumbs;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

/// Comic reader and library.
#[derive(Parser)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Used by the desktop window. Prints its address and ends when standard input closes.
    App { book: Option<PathBuf> },
    /// Write one page as it would be shown with the global settings, as a JPEG on standard output.
    Page(page::Args),
    /// Serve the library and the reader to web browsers, until nobody has used them for a while.
    Serve(serve::Args),
    /// Set the password for web browsers. Reads it from the terminal or from standard input.
    Password,
    /// Look for new, changed and missing books in the library folders, and make missing thumbnails.
    Scan(scan::Args),
    /// Used by comieye itself to make missing thumbnails.
    #[command(hide = true)]
    Thumbs(thumbs::Args),
}

/// macOS allows 256 open files at first, which is too few for a server with many books and browsers.
#[cfg(target_os = "macos")]
fn allow_more_open_files() {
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

fn main() -> Result<()> {
    #[cfg(target_os = "macos")]
    allow_more_open_files();
    let result = match Args::parse().command {
        Command::App { book } => app::run(book),
        Command::Page(args) => page::run(args),
        Command::Serve(args) => serve::run(args),
        Command::Password => auth::ask_for_password(),
        Command::Scan(args) => scan::run(args),
        Command::Thumbs(args) => thumbs::run(args),
    };
    comieye_core::book::remove_own();
    result
}
