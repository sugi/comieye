mod api;
mod app;
mod auth;
mod books;
mod caller;
mod commands;
mod correction;
mod error;
mod jobs;
mod os;
mod page;
#[cfg_attr(target_os = "macos", path = "portal_mac.rs")]
#[cfg_attr(windows, path = "portal_windows.rs")]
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

fn main() -> Result<()> {
    os::allow_more_open_files();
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
