use axum::{
    Json, Router,
    extract::{Path, State},
    routing::post,
};
use comieye_core::settings::{Keys, OpenAt};
use serde::Serialize;

use super::{
    history::NewSession,
    settings::{Applied, applied},
};
use crate::{
    books::row,
    error::{ApiResult, blocking},
    server::Shared,
};

pub fn router() -> Router<Shared> {
    Router::new().route("/books/{id}/open", post(open))
}

#[derive(Serialize)]
struct Opened {
    id: i64,
    title: String,
    pages: usize,
    /// Page to show first.
    start: usize,
    session: NewSession,
    keys: Keys,
    #[serde(flatten)]
    settings: Applied,
}

async fn open(State(s): State<Shared>, Path(id): Path<i64>) -> ApiResult<Json<Opened>> {
    blocking(move || {
        let title = row(&s.db, id)?.display_title();
        let book = s.books.get(&s.db, id)?;
        let (pages, settings) = (book.len(), applied(&s, id)?);
        let start = match settings.settings.reading.open_at {
            OpenAt::Resume => s.db.resume_page(id, pages)?,
            OpenAt::Start => 0,
        };
        let keys = s.settings().keys.clone();
        Ok(Json(Opened { id, title, pages, start, session: NewSession::new(), keys, settings }))
    })
    .await
}
