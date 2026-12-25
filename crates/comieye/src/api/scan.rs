use std::path::Path;

use axum::{Extension, Json, Router, extract::State, routing::get};
use serde::Serialize;

use crate::{caller::Caller, jobs::Status, server::Shared};

pub fn router() -> Router<Shared> {
    Router::new().route("/scan", get(status).post(request))
}

#[derive(Serialize)]
struct Jobs {
    #[serde(flatten)]
    scan: Status,
    thumbs: Status,
}

async fn status(State(s): State<Shared>, Extension(caller): Extension<Caller>) -> Json<Jobs> {
    let mut scan = s.scan.status();
    if caller == Caller::Web {
        // Browsers need not know where this computer keeps its books.
        for folder in &mut scan.unreadable {
            if let Some(name) = Path::new(&*folder).file_name() {
                *folder = name.to_string_lossy().into_owned();
            }
        }
    }
    Json(Jobs { scan, thumbs: s.make_thumbs.status() })
}

async fn request(State(s): State<Shared>, caller: Extension<Caller>) -> Json<Jobs> {
    s.scan.request();
    status(State(s), caller).await
}
