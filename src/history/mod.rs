//! Persistent clipboard history.

mod content;
mod database;
mod images;
mod models;
mod recovery;
mod repository;
mod search;

pub use content::{Content, Filter, link_host};
pub use images::Picture;
pub(crate) use images::picture;
pub use models::{Entry, EntryKind, ImageInfo};
pub use recovery::open_or_replace;
pub use repository::{NewEntry, Repository, Retention};
pub use search::Query;

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("the database is damaged: {0}")]
    Damaged(String),
    #[error("could not prepare the database file: {0}")]
    File(#[from] std::io::Error),
    #[error("the database was created by a newer version (schema {0})")]
    NewerSchema(i64),
    #[error("history entry {0} no longer exists")]
    NotFound(i64),
    #[error("the picture could not be decoded")]
    Picture,
    #[error("there is no text to store")]
    NoText,
}
