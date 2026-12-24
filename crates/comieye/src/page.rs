use std::{io::Write, path::PathBuf};

use anyhow::{Context, Result};
use comieye_core::{
    book::Book,
    error::Cancel,
    image::{Fit, Pixels, RenderSpec, View, render_unit},
    places::Places,
    settings::Settings,
};

use crate::{correction::Correction, jobs, scan};

#[derive(clap::Args)]
pub struct Args {
    book: PathBuf,
    /// Page number, starting at 1.
    page: usize,
    /// Window size in pixels.
    #[arg(long, value_parser = size, default_value = "1920x1080")]
    size: (u32, u32),
    /// width, height, both or original
    #[arg(long, default_value = "both")]
    fit: Fit,
    #[arg(long)]
    upscale: bool,
}

fn size(s: &str) -> Result<(u32, u32), String> {
    s.split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or("use WxH, such as 1920x1080".into())
}

pub fn run(args: Args) -> Result<()> {
    jobs::end_on_signals();
    let Args { page, size: (w, h), fit, upscale, .. } = args;
    let index = page.checked_sub(1).context("pages start at 1")?;
    let book = Book::open(&args.book, &scan::options(&Places::from_env()))?;
    anyhow::ensure!(index < book.len(), "the book has {} pages", book.len());
    let sizes = book.wait_for_sizes(page, &Cancel::default())?;
    let spec = RenderSpec {
        view: View { w, h, fit, allow_upscale: upscale },
        rtl: true,
        quality: 90,
        scale: 1.0,
        turns: 0,
    };
    let enhance = Settings::load(&Places::from_env().settings)?.enhance;
    let correction = Correction::once(enhance, book.source(), &Cancel::default())?;
    let correct = |_, px: &Pixels| correction.for_page(px);
    let r = render_unit(&book, &[index], &sizes, &spec, &correct, &Cancel::default())?;
    if let Some(e) = &r.pages[0].1 {
        anyhow::bail!("page {page}: {e}");
    }
    std::io::stdout().write_all(&r.jpeg)?;
    Ok(())
}
