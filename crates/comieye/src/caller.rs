//! Who sent a request.

use axum::{
    extract::{Request, State},
    http::{StatusCode, header::COOKIE},
    middleware::Next,
    response::Response,
};

use crate::server::Shared;

pub const COOKIE_NAME: &str = "comieye";

/// Handlers take this as an extension to decide what is allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    /// The window that comieye opened on this desktop.
    Desktop,
    /// A browser that has signed in.
    #[cfg_attr(not(test), expect(dead_code, reason = "there is no way to sign in yet"))]
    Web,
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

pub async fn identify(State(s): State<Shared>, mut req: Request, next: Next) -> Result<Response, StatusCode> {
    let cookies = req.headers().get_all(COOKIE).iter().filter_map(|c| c.to_str().ok());
    let desktop = cookies
        .flat_map(|c| c.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .any(|(k, v)| k == COOKIE_NAME && same(v, &s.token));
    if !desktop {
        return Err(StatusCode::UNAUTHORIZED);
    }
    req.extensions_mut().insert(Caller::Desktop);
    Ok(next.run(req).await)
}
