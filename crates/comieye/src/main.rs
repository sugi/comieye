mod api;
mod app;
mod books;
mod caller;
mod commands;
mod correction;
mod error;
mod jobs;
mod page;
mod scan;
mod server;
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
    /// Look for new, changed and missing books in the library folders, and make missing thumbnails.
    Scan(scan::Args),
    /// Used by comieye itself to make missing thumbnails.
    #[command(hide = true)]
    Thumbs(thumbs::Args),
}

fn main() -> Result<()> {
    let result = match Args::parse().command {
        Command::App { book } => app::run(book),
        Command::Page(args) => page::run(args),
        Command::Scan(args) => scan::run(args),
        Command::Thumbs(args) => thumbs::run(args),
    };
    comieye_core::book::remove_own();
    result
}
