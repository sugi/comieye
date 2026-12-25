//! Whom this process serves, and whether a request comes from them.

use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header::COOKIE},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{
    error::{ApiError, ApiResult},
    serve::Web,
    server::Shared,
};

pub const COOKIE_NAME: &str = "comieye";

/// Whom this process serves. It is one or the other, so the token of the window means nothing to `comieye serve`.
pub enum Access {
    /// The window that comieye opened on this desktop, which got this token.
    Desktop(String),
    /// Browsers that use `comieye serve`, also on this computer.
    Web(Arc<Web>),
}

impl Access {
    pub fn is_desktop(&self) -> bool {
        matches!(self, Self::Desktop(_))
    }

    /// Refuses browsers with this message.
    pub fn only_desktop(&self, refused: &str) -> ApiResult<()> {
        if self.is_desktop() { Ok(()) } else { Err(ApiError(StatusCode::FORBIDDEN, refused.into())) }
    }

    pub fn needs_login(&self) -> comieye_core::Result<bool> {
        match self {
            Self::Desktop(_) => Ok(false),
            Self::Web(web) => web.needs_login(),
        }
    }
}

/// 256 random bits in hexadecimal.
pub fn new_token() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("random numbers from the system");
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn cookies<'a>(headers: &'a HeaderMap, name: &'a str) -> impl Iterator<Item = &'a str> {
    let all = headers.get_all(COOKIE).iter().filter_map(|c| c.to_str().ok()).flat_map(|c| c.split(';'));
    all.filter_map(|c| c.trim().split_once('=')).filter(move |(n, _)| *n == name).map(|(_, value)| value)
}

/// Lets a request through when its sender may use this server.
pub async fn identify(State(s): State<Shared>, req: Request, next: Next) -> Response {
    match &s.access {
        Access::Desktop(token) => {
            if !cookies(req.headers(), COOKIE_NAME).any(|v| same(v, token)) {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            next.run(req).await
        }
        Access::Web(web) => web.identify(req, next).await,
    }
}
