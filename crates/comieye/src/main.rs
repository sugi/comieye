mod api;
mod app;
mod books;
mod caller;
mod error;
mod page;
mod server;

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
    /// Write one page as it would be shown, as a JPEG on standard output.
    Page(page::Args),
}

fn main() -> Result<()> {
    match Args::parse().command {
        Command::App { book } => app::run(book),
        Command::Page(args) => page::run(args),
    }
}
