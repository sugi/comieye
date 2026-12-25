use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Messages are shown to the reader in place of the page or book.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("this is not a book comieye can read")]
    NotABook,
    #[error("the book is encrypted")]
    Encrypted,
    #[error("there is no such page")]
    NoSuchPage,
    #[error("the {0} is too large")]
    TooLarge(&'static str),
    #[error("cannot read this: {0}")]
    Broken(String),
    #[error("{0} is not supported")]
    Unsupported(String),
    /// Something is missing that can still come, such as a part of the installation.
    #[error("{0}")]
    Incomplete(String),
    #[error("{0}")]
    Settings(String),
    /// Why a book was not moved to the trash.
    #[error("{0}")]
    Trash(String),
    #[error("database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl Error {
    pub fn broken(e: impl std::fmt::Display) -> Self {
        Self::Broken(e.to_string())
    }

    /// Whether something else than the book failed, such as the disk. The same book is worth trying again.
    pub fn is_temporary(&self) -> bool {
        match self {
            Self::Incomplete(_) => true,
            // Without a number it comes from a decoder, which means a damaged file.
            Self::Io(e) => e.raw_os_error().is_some(),
            _ => false,
        }
    }
}

/// Shared flag that tells running work to stop.
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// For libraries that watch a flag of this kind.
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }

    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }
}
