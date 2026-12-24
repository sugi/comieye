use axum::{Json, Router, extract::State, routing::get};

use crate::{jobs::Status, server::Shared};

pub fn router() -> Router<Shared> {
    Router::new().route("/scan", get(status).post(request))
}

async fn status(State(s): State<Shared>) -> Json<Status> {
    Json(s.scan.status())
}

async fn request(State(s): State<Shared>) -> Json<Status> {
    s.scan.request();
    Json(s.scan.status())
}
