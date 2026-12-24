use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use comieye_core::{
    db::Stamp,
    search::{self, Entry, Folder, Root, Sort, Subfolder, Window},
    thumbs::{self, State as Thumb},
};
use serde::{Deserialize, Serialize};

use crate::{
    caller::Caller,
    error::{ApiError, ApiResult, blocking},
    server::Shared,
};

/// Rows in one answer.
const MOST: usize = 1000;

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/library", get(about))
        .route("/library/books", get(books))
        .route("/library/folders", get(folders))
        .route("/books/{id}/thumb", get(thumb))
}

#[derive(Serialize)]
struct About {
    /// The settings file, which exists only after a value was set.
    settings: String,
    can_change_settings: bool,
    /// The browser had to log in.
    login: bool,
    roots: Vec<Root>,
}

async fn about(State(s): State<Shared>, Extension(caller): Extension<Caller>) -> ApiResult<Json<About>> {
    blocking(move || {
        let settings = s.places.settings.display().to_string();
        Ok(Json(About {
            settings,
            can_change_settings: caller == Caller::Desktop,
            login: s.access.needs_login()?,
            roots: search::roots(&s.db)?,
        }))
    })
    .await
}

/// A folder below a library folder. Without `root`, the whole library.
#[derive(Deserialize)]
struct At {
    root: Option<i64>,
    #[serde(default)]
    path: String,
}

async fn folders(State(s): State<Shared>, Query(at): Query<At>) -> ApiResult<Json<Vec<Subfolder>>> {
    let at = at.root.map(|root| Folder { root, path: at.path });
    blocking(move || Ok(Json(search::folders(&s.db, at.as_ref())?))).await
}

#[derive(Deserialize)]
struct ListQuery {
    root: Option<i64>,
    #[serde(default)]
    path: String,
    #[serde(default)]
    search: String,
    #[serde(default)]
    sort: Sort,
    #[serde(default)]
    descending: bool,
    #[serde(default)]
    offset: usize,
    limit: usize,
    /// A book on screen and its place in the list there. The rows move along when its place is another one now.
    anchor: Option<i64>,
    #[serde(default)]
    at: usize,
}

#[derive(Serialize)]
struct List {
    total: usize,
    offset: usize,
    anchor: Option<usize>,
    books: Vec<Book>,
}

#[derive(Serialize)]
struct Book {
    id: i64,
    title: String,
    name: String,
    folder: String,
    pages: i64,
    size: i64,
    added_at: i64,
    last_read_at: Option<i64>,
    error: Option<String>,
    /// Version of the thumbnail for its address. `None` while there is none.
    thumb: Option<String>,
}

fn version(s: Stamp) -> String {
    format!("{:x}-{:x}", s.size, s.mtime)
}

async fn books(State(s): State<Shared>, Query(q): Query<ListQuery>) -> ApiResult<Json<List>> {
    let query = search::Query {
        folder: q.root.map(|root| Folder { root, path: q.path }),
        search: q.search,
        sort: q.sort,
        descending: q.descending,
    };
    let anchor = q.anchor.map(|id| (id, q.at));
    let window = Window { offset: q.offset, limit: q.limit.min(MOST), anchor };
    blocking(move || {
        let found = search::list(&s.db, &query, &window)?;
        let states = thumbs::states(&s.thumbs, found.books.iter().map(|b| &b.book))?;
        let missing =
            found.books.iter().zip(&states).filter(|(b, t)| **t == Thumb::Missing && b.error.is_none());
        let missing: Vec<i64> = missing.map(|(b, _)| b.book.id).collect();
        if !missing.is_empty() {
            s.make_thumbs.tell(&serde_json::json!(missing).to_string());
        }
        let row = |(b, t): (Entry, Thumb)| Book {
            id: b.book.id,
            title: b.book.display_title(),
            thumb: (t == Thumb::Ready).then(|| version(b.book.stamp)),
            name: b.book.name,
            folder: b.folder,
            pages: b.pages,
            size: b.book.stamp.size,
            added_at: b.added_at,
            last_read_at: b.last_read_at,
            error: b.error,
        };
        let books = found.books.into_iter().zip(states).map(row).collect();
        Ok(Json(List { total: found.total, offset: found.offset, anchor: found.anchor, books }))
    })
    .await
}

#[derive(Deserialize)]
struct ThumbQuery {
    #[serde(default)]
    v: String,
}

async fn thumb(
    State(s): State<Shared>,
    Path(id): Path<i64>,
    Query(q): Query<ThumbQuery>,
) -> ApiResult<Response> {
    blocking(move || {
        let (stamp, jpeg) = thumbs::read(&s.thumbs, id)?
            .ok_or(ApiError(StatusCode::NOT_FOUND, "there is no thumbnail".into()))?;
        // Another version must not be kept under this address.
        let keep = if q.v == version(stamp) { "private, max-age=31536000, immutable" } else { "no-store" };
        Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, keep)], jpeg).into_response())
    })
    .await
}
