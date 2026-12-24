use axum::{
    Json, Router,
    extract::{Path, State},
    routing::post,
};
use comieye_core::settings::OpenAt;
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
        Ok(Json(Opened { id, title, pages, start, session: NewSession::new(), settings }))
    })
    .await
}
