//! Books are named by id, never by path.

mod actions;
mod books;
mod history;
mod library;
mod pages;
mod scan;
mod settings;

#[cfg(test)]
mod tests;

use axum::Router;

pub use actions::Words;

use crate::server::Shared;

pub fn router() -> Router<Shared> {
    Router::new()
        .merge(actions::router())
        .merge(books::router())
        .merge(history::router())
        .merge(library::router())
        .merge(pages::router())
        .merge(scan::router())
        .merge(settings::router())
}
