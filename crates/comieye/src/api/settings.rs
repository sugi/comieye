//! The settings file, which only the desktop window can see and change, and the values of single books.

use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use comieye_core::settings::{self, BookSettings, Overrides, Settings};
use serde::Serialize;
use serde_json::Value;

use crate::{
    books::row,
    caller::Caller,
    error::{ApiError, ApiResult, blocking},
    server::Shared,
};

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/settings", get(read_file))
        .route("/settings/{key}", put(set_in_file).delete(clear_in_file))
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
    Ok(Applied { settings: s.settings().for_stored(&own)?, own })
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
        let settings = s.settings();
        let mut own = settings.fitting(&applied(&s, id)?.own);
        own.insert(key.clone(), value.clone());
        settings.for_book(&own)?;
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

#[derive(Serialize)]
struct InFile {
    file: String,
    settings: Settings,
    defaults: Settings,
}

fn in_file(s: &Shared, settings: &Settings) -> Json<InFile> {
    let file = s.places.settings.display().to_string();
    Json(InFile { file, settings: settings.clone(), defaults: Settings::default() })
}

/// The settings name folders of this computer and what a browser may do.
fn only_desktop(caller: Caller) -> ApiResult<()> {
    match caller {
        Caller::Desktop => Ok(()),
        Caller::Web => {
            Err(ApiError(StatusCode::FORBIDDEN, "Only the desktop window can change the settings.".into()))
        }
    }
}

/// Reads the file again, so that changes made in an editor are shown and apply from now on.
async fn read_file(State(s): State<Shared>, Extension(caller): Extension<Caller>) -> ApiResult<Json<InFile>> {
    only_desktop(caller)?;
    blocking(move || {
        let now = s.change_settings(|| Settings::load(&s.places.settings))?;
        Ok(in_file(&s, &now))
    })
    .await
}

async fn set_in_file(
    State(s): State<Shared>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    Json(value): Json<Value>,
) -> ApiResult<Json<InFile>> {
    store(s, caller, key, Some(value)).await
}

async fn clear_in_file(
    State(s): State<Shared>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
) -> ApiResult<Json<InFile>> {
    store(s, caller, key, None).await
}

async fn store(s: Shared, caller: Caller, key: String, value: Option<Value>) -> ApiResult<Json<InFile>> {
    only_desktop(caller)?;
    blocking(move || {
        let is_roots = key == "library.roots";
        if let Some(Value::Array(folders)) = value.as_ref().filter(|_| is_roots) {
            // A folder that is already listed may be on a disk that is not mounted at the moment.
            let known = s.settings();
            let wrong = folders
                .iter()
                .filter_map(Value::as_str)
                .map(std::path::Path::new)
                .find(|f| f.is_absolute() && !f.is_dir() && !known.library.roots.iter().any(|r| r == f));
            if let Some(f) = wrong {
                let text = format!("There is no folder {}", f.display());
                return Err(ApiError(StatusCode::BAD_REQUEST, text));
            }
        }
        let now = s.change_settings(|| settings::store(&s.places.settings, &key, value.as_ref()))?;
        if is_roots {
            s.scan.request();
        }
        Ok(in_file(&s, &now))
    })
    .await
}
