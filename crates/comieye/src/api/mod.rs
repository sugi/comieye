//! Books are named by id, never by path.

mod books;
mod pages;

#[cfg(test)]
mod tests;

use axum::Router;

use crate::server::Shared;

pub fn router() -> Router<Shared> {
    Router::new().merge(books::router()).merge(pages::router())
}
