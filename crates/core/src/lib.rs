//! Books, images, brightness, library, search and history. No HTTP and no UI.

mod batches;
pub mod book;
pub mod db;
pub mod error;
pub mod history;
pub mod image;
pub mod levels;
mod os;
pub mod places;
pub mod scan;
pub mod search;
pub mod settings;
mod text;
pub mod thumbs;
pub mod trash;
pub mod units;

pub use error::{Error, Result};
pub use os::{FileId, file_id};
