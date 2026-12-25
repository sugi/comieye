use std::{fs::File, io::IsTerminal, path::PathBuf, time::Duration};

use anyhow::{Context, Result, bail};
use comieye_core::{
    book::OpenOptions,
    db::Db,
    error::Cancel,
    places::Places,
    scan::{self, Summary},
    settings::Settings,
};

use crate::{
    jobs::{self, Report},
    thumbs,
};

#[derive(clap::Args)]
pub struct Args {
    /// Measure 100 books and show how long the whole library would take. Changes nothing.
    #[arg(long)]
    print_estimate: bool,
    /// Folders to measure instead of the ones in the settings file.
    #[arg(requires = "print_estimate")]
    folders: Vec<PathBuf>,
    /// Only look for books, and leave missing thumbnails for later.
    #[arg(long)]
    no_thumbnails: bool,
    /// Used by comieye itself: report in JSON, wait for a running scan, and end with the parent process.
    #[arg(long, hide = true)]
    child: bool,
}

pub fn run(args: Args) -> Result<()> {
    jobs::end_on_signals();
    if args.child {
        jobs::end_with_parent();
        match scan(true) {
            Ok(s) => {
                let changes = s.has_changes();
                Report::Finished { changes, unreadable: s.unreadable, skipped: s.skipped }.print()
            }
            Err(e) => Report::Failed { error: format!("{e:#}") }.print(),
        }
        return Ok(());
    }
    if args.print_estimate {
        return estimate(args.folders);
    }
    let s = scan(false)?;
    println!(
        "{} added, {} changed, {} moved, {} missing, {} returned, {} unchanged",
        s.added, s.changed, s.moved, s.missing, s.returned, s.unchanged
    );
    for r in &s.unreadable {
        println!("cannot read {r}, so nothing in it was changed");
    }
    if s.skipped > 0 {
        println!("{} files skipped, because their names are not UTF-8", s.skipped);
    }
    if args.no_thumbnails { Ok(()) } else { thumbs::after_scan() }
}

pub fn options(places: &Places) -> OpenOptions {
    OpenOptions { temp: places.cache.join("unpacked") }
}

fn scan(child: bool) -> Result<Summary> {
    let places = Places::from_env();
    let settings = Settings::load(&places.settings)?;
    if settings.library.roots.is_empty() && !child {
        bail!(
            "no library folders. Add this to {}:\n\n[library]\nroots = [\"/path/to/books\"]",
            places.settings.display()
        );
    }
    let db = Db::library(&places.data)?;
    let lock = File::create(places.data.join("scan.lock")).context("cannot create the scan lock")?;
    if child {
        lock.lock()?;
    } else if lock.try_lock().is_err() {
        bail!("a scan is already running");
    }
    let mut progress = |done, total| {
        if child {
            Report::Progress { done, total }.print();
        } else if std::io::stderr().is_terminal() {
            eprint!("\r{done} of {total} ");
        }
    };
    Ok(scan::scan(&db, &settings.library.roots, &options(&places), &Cancel::default(), &mut progress)?)
}

fn estimate(folders: Vec<PathBuf>) -> Result<()> {
    let places = Places::from_env();
    let roots = if folders.is_empty() { Settings::load(&places.settings)?.library.roots } else { folders };
    let e = scan::estimate(&roots, 100, &options(&places), &Cancel::default())?;
    if e.measured == 0 {
        bail!("no books found");
    }
    let each = |d: Duration| d.as_secs_f64() * 1000.0 / e.measured as f64;
    println!("{} books found in {:.1} s, {} of them measured", e.books, e.walk.as_secs_f64(), e.measured);
    println!("page list: {:.1} ms per book. Thumbnail: {:.1} ms per book", each(e.list), each(e.thumbnails));
    let minutes = |d: Duration| format!("{:.1} min", d.as_secs_f64() / 60.0);
    for books in [e.books, 100_000] {
        println!(
            "{books} books: list usable after {}, thumbnails after {} more",
            minutes(e.for_books(books, e.list, 4)),
            minutes(e.for_books(books, e.thumbnails, 4))
        );
    }
    if e.archives > 0 {
        println!(
            "{} RAR and 7z books: {} are solid, so they are unpacked at each opening. {} cannot be read",
            e.archives, e.solid, e.unreadable_archives
        );
    }
    println!("This assumes 4 books at a time with no loss, so a hard disk will take longer.");
    for (path, why) in &e.failed {
        println!("failed: {}: {why}", path.display());
    }
    Ok(())
}
