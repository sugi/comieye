use std::{
    io::{Read, Write},
    path::PathBuf,
    sync::Arc,
};

use anyhow::Result;

use crate::{books::Books, caller, server};

pub fn run(book: Option<PathBuf>) -> Result<()> {
    // The system closes the pipe even when the window is killed, so nothing is left running.
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin().by_ref(), &mut std::io::sink());
        std::process::exit(0);
    });
    let token = caller::new_token();
    let page = if book.is_some() { "#/read/1" } else { "" };
    let state =
        Arc::new(server::AppState { token: token.clone(), books: Books::new(book.into_iter().collect()) });
    tokio::runtime::Runtime::new()?.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/{page}", listener.local_addr()?);
        // Not on the command line, where other users could read the token.
        println!("{}", serde_json::json!({ "url": url, "token": token }));
        std::io::stdout().flush()?;
        axum::serve(listener, server::router(state)).await?;
        Ok(())
    })
}
