use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};

/// Sent as `{ "error": "..." }`, which the UI shows as it is.
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

pub type ApiResult<T> = Result<T, ApiError>;

impl From<comieye_core::Error> for ApiError {
    fn from(e: comieye_core::Error) -> Self {
        use comieye_core::Error::*;
        let status = match &e {
            NoSuchPage => StatusCode::NOT_FOUND,
            Io(e) if e.kind() == std::io::ErrorKind::NotFound => StatusCode::NOT_FOUND,
            NotABook | Encrypted | TooLarge(_) | Broken(_) | Unsupported(_) | Trash(_) => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            Settings(_) => StatusCode::BAD_REQUEST,
            Cancelled | Io(_) | Database(_) | Incomplete(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self(status, e.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

/// Runs work that reads files or uses the CPU outside the threads that serve requests.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> ApiResult<T> + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|_| {
        Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, "the request failed inside comieye".into()))
    })
}
