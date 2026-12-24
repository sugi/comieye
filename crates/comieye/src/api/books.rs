use axum::{
    Json, Router,
    extract::{Path, State},
    routing::post,
};
use serde::Serialize;

use super::settings::{Applied, applied};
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
    #[serde(flatten)]
    settings: Applied,
}

async fn open(State(s): State<Shared>, Path(id): Path<i64>) -> ApiResult<Json<Opened>> {
    blocking(move || {
        let title = row(&s.db, id)?.display_title();
        let book = s.books.get(&s.db, id)?;
        Ok(Json(Opened { id, title, pages: book.len(), start: 0, settings: applied(&s, id)? }))
    })
    .await
}
