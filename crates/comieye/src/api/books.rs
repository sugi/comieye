use axum::{
    Json, Router,
    extract::{Path, State},
    routing::post,
};
use serde::Serialize;

use crate::{
    error::{ApiResult, blocking},
    server::Shared,
};

pub fn router() -> Router<Shared> {
    Router::new().route("/books/{id}/open", post(open))
}

#[derive(Serialize)]
struct Opened {
    id: u64,
    title: String,
    pages: usize,
}

async fn open(State(s): State<Shared>, Path(id): Path<u64>) -> ApiResult<Json<Opened>> {
    blocking(move || {
        let book = s.books.get(id)?;
        let path = s.books.path(id)?;
        let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
        let title = name.unwrap_or_default().to_string_lossy().into_owned();
        Ok(Json(Opened { id, title, pages: book.len() }))
    })
    .await
}
