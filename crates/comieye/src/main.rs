use std::{io::Write, path::PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use comieye_core::{
    book::{Book, OpenOptions},
    error::Cancel,
    image::{Fit, Levels, Manual, RenderSpec, View, render_unit},
};

/// Comic reader and library.
#[derive(Parser)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Write one page as it would be shown, as a JPEG on standard output.
    Page {
        book: PathBuf,
        /// Page number, starting at 1.
        page: usize,
        /// Window size in pixels.
        #[arg(long, value_parser = size, default_value = "1920x1080")]
        size: (u32, u32),
        #[arg(long, value_enum, default_value = "both")]
        fit: FitArg,
        #[arg(long)]
        upscale: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum FitArg {
    Width,
    Height,
    Both,
    Original,
}

fn size(s: &str) -> Result<(u32, u32), String> {
    s.split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or("use WxH, such as 1920x1080".into())
}

fn main() -> Result<()> {
    match Args::parse().command {
        Command::Page { book, page, size: (w, h), fit, upscale } => {
            let fit = match fit {
                FitArg::Width => Fit::Width,
                FitArg::Height => Fit::Height,
                FitArg::Both => Fit::Both,
                FitArg::Original => Fit::Original,
            };
            let index = page.checked_sub(1).context("pages start at 1")?;
            let book = Book::open(&book, &OpenOptions::default())?;
            anyhow::ensure!(index < book.len(), "the book has {} pages", book.len());
            let sizes = book.wait_for_sizes(page, &Cancel::default())?;
            let spec =
                RenderSpec { view: View { w, h, fit, allow_upscale: upscale }, rtl: true, quality: 90 };
            let fixed = |_, _: &_| (Levels::FIXED, Manual::default());
            let r = render_unit(&book, &[index], &sizes, &spec, &fixed, &Cancel::default())?;
            if let Some(e) = &r.pages[0].1 {
                anyhow::bail!("page {page}: {e}");
            }
            std::io::stdout().write_all(&r.jpeg)?;
        }
    }
    Ok(())
}
