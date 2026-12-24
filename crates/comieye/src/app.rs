use std::{io::Write, path::PathBuf, sync::Arc};

use anyhow::Result;
use comieye_core::{places::Places, settings::Settings};
use serde_json::json;

use crate::{
    books::Books,
    caller::{self, Access},
    jobs, scan, server,
};

/// Prints one JSON line for the window: `url` and `token`, or `error`.
pub fn run(book: Option<PathBuf>) -> Result<()> {
    jobs::end_with_parent();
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
        axum::serve(listener, server::router(state)).await?;
        Ok(())
    })
}

fn start(book: Option<PathBuf>, token: &str) -> Result<(server::Shared, String)> {
    let places = Places::from_env();
    let settings = Settings::load(&places.settings)?;
    let books = Books::new(scan::options(&places));
    let state = Arc::new(server::AppState::new(places, settings, Access::Desktop(token.into()), books)?);
    let page = match book {
        Some(b) => format!("#/read/{}", state.db.book_at(&b)?),
        None => String::new(),
    };
    Ok((state, page))
}
