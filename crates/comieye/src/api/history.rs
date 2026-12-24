use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, put},
};
use comieye_core::{
    db::now,
    history::{BookHistory, RecentBook, Report, Totals},
};
use serde::{Deserialize, Serialize};

use crate::{
    books::row,
    error::{ApiError, ApiResult, blocking},
    server::Shared,
};

const RECENT_BOOKS: usize = 50;

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/books/{id}/sessions", get(of_book))
        .route("/books/{id}/sessions/{session}", put(record))
        .route("/history", get(recent))
        .route("/history/totals", get(totals))
}

/// Given to the reader when it opens a book. Nothing is stored until the reader reports something.
#[derive(Serialize)]
pub struct NewSession {
    id: u64,
    started_at: i64,
}

impl NewSession {
    pub fn new() -> Self {
        let mut b = [0; 8];
        getrandom::fill(&mut b).expect("random numbers from the system");
        // JavaScript has whole numbers of 53 bits. One bit is left so that the reader can count on from here.
        Self { id: u64::from_le_bytes(b) >> 12, started_at: now() }
    }
}

async fn record(
    State(s): State<Shared>,
    Path((id, session)): Path<(i64, i64)>,
    Json(report): Json<Report>,
) -> ApiResult<StatusCode> {
    blocking(move || {
        row(&s.db, id)?;
        s.db.record(id, session, &report)?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn of_book(State(s): State<Shared>, Path(id): Path<i64>) -> ApiResult<Json<BookHistory>> {
    blocking(move || {
        row(&s.db, id)?;
        Ok(Json(s.db.book_history(id)?))
    })
    .await
}

#[derive(Serialize)]
struct Recent {
    books: Vec<RecentBook>,
    first_session: Option<i64>,
}

async fn recent(State(s): State<Shared>) -> ApiResult<Json<Recent>> {
    blocking(move || {
        Ok(Json(Recent { books: s.db.recent_books(RECENT_BOOKS)?, first_session: s.db.first_session()? }))
    })
    .await
}

#[derive(Deserialize)]
struct Range {
    /// Times separated by commas, such as the start of each month.
    starts: String,
}

async fn totals(State(s): State<Shared>, Query(q): Query<Range>) -> ApiResult<Json<Vec<Totals>>> {
    let starts = q.starts.split(',').map(str::parse).collect::<Result<Vec<i64>, _>>();
    let starts = starts.map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("starts: {e}")))?;
    blocking(move || Ok(Json(s.db.totals(&starts)?))).await
}
