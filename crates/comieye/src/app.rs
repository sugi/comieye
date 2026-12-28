use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

use anyhow::Result;
use comieye_core::{db::Db, places::Places, settings::Settings};
use serde_json::json;

use crate::{
    books::Books,
    caller::{self, Access},
    jobs, scan, server,
};

/// What the window sends on standard input, one JSON line each.
#[derive(serde::Deserialize)]
struct Open {
    open: PathBuf,
}

/// Prints one JSON line for the window: `url` and `token`, or `error`. Then one for each [`Open`]: `page` or `error`.
pub fn run(book: Option<PathBuf>) -> Result<()> {
    let (asked, asks) = mpsc::channel();
    jobs::listen_to_parent(move |line| {
        if let Ok(Open { open }) = serde_json::from_str(line) {
            let _ = asked.send(open);
        }
    });
    jobs::end_on_signals();
    let token = caller::new_token();
    let started = start(book, &token);
    let (state, page) = match started {
        Ok(s) => s,
        Err(e) => {
            println!("{}", json!({ "error": format!("{e:#}") }));
            return Ok(());
        }
    };
    tokio::runtime::Runtime::new()?.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/{page}", listener.local_addr()?);
        // Not on the command line, where other users could read the token.
        println!("{}", json!({ "url": url, "token": token }));
        std::io::stdout().flush()?;
        state.start_scans();
        let db = state.db.clone();
        std::thread::spawn(move || {
            for book in asks {
                let answer = match page_of(&db, &book) {
                    Ok(page) => json!({ "page": page }),
                    Err(e) => json!({ "error": format!("{}: {e:#}", book.display()) }),
                };
                println!("{answer}");
            }
        });
        axum::serve(listener, server::router(state)).await?;
        Ok(())
    })
}

fn page_of(db: &Db, book: &Path) -> comieye_core::Result<String> {
    Ok(format!("#/read/{}", db.book_at(book)?))
}

fn start(book: Option<PathBuf>, token: &str) -> Result<(server::Shared, String)> {
    let places = Places::from_env();
    let settings = Settings::load(&places.settings)?;
    let books = Books::new(scan::options(&places));
    let state = Arc::new(server::AppState::new(places, settings, Access::Desktop(token.into()), books)?);
    let page = match book {
        Some(b) => page_of(&state.db, &b)?,
        None => String::new(),
    };
    Ok((state, page))
}
