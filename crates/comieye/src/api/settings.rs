use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{get, put},
};
use comieye_core::settings::{BookSettings, Overrides};
use serde::Serialize;
use serde_json::Value;

use crate::{
    books::row,
    error::{ApiResult, blocking},
    server::Shared,
};

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/books/{id}/settings", get(read))
        .route("/books/{id}/settings/{key}", put(set).delete(clear))
}

#[derive(Serialize)]
pub struct Applied {
    /// What applies to the book.
    pub settings: BookSettings,
    /// The values that are set for this book only, by name, such as `view.fit`.
    pub own: Overrides,
}

pub fn applied(s: &Shared, id: i64) -> ApiResult<Applied> {
    row(&s.db, id)?;
    let own = s.db.overrides(id)?;
    Ok(Applied { settings: s.settings.for_stored(&own)?, own })
}

async fn read(State(s): State<Shared>, Path(id): Path<i64>) -> ApiResult<Json<Applied>> {
    blocking(move || applied(&s, id).map(Json)).await
}

async fn set(
    State(s): State<Shared>,
    Path((id, key)): Path<(i64, String)>,
    Json(value): Json<Value>,
) -> ApiResult<Json<Applied>> {
    blocking(move || {
        let mut own = applied(&s, id)?.own;
        own.insert(key.clone(), value.clone());
        s.settings.for_book(&own)?;
        s.db.set_override(id, &key, Some(&value))?;
        applied(&s, id).map(Json)
    })
    .await
}

async fn clear(State(s): State<Shared>, Path((id, key)): Path<(i64, String)>) -> ApiResult<Json<Applied>> {
    blocking(move || {
        s.db.set_override(id, &key, None)?;
        applied(&s, id).map(Json)
    })
    .await
}
