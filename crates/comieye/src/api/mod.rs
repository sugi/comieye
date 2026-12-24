//! Books are named by id, never by path.

mod books;
mod history;
mod levels;
mod library;
mod pages;
mod scan;
mod settings;

#[cfg(test)]
mod tests;

use axum::Router;

use crate::server::Shared;

pub fn router() -> Router<Shared> {
    Router::new()
        .merge(books::router())
        .merge(history::router())
        .merge(levels::router())
        .merge(library::router())
        .merge(pages::router())
        .merge(scan::router())
        .merge(settings::router())
}
