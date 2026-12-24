use axum::{Json, Router, extract::State, routing::get};
use serde::Serialize;

use crate::{jobs::Status, server::Shared};

pub fn router() -> Router<Shared> {
    Router::new().route("/scan", get(status).post(request))
}

#[derive(Serialize)]
struct Jobs {
    #[serde(flatten)]
    scan: Status,
    thumbs: Status,
}

async fn status(State(s): State<Shared>) -> Json<Jobs> {
    Json(Jobs { scan: s.scan.status(), thumbs: s.make_thumbs.status() })
}

async fn request(State(s): State<Shared>) -> Json<Jobs> {
    s.scan.request();
    status(State(s)).await
}
