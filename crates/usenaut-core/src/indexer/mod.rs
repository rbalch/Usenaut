//! The indexer edge: what NZBGeek knows about a film and the file names a release was posted
//! under. The trait lets tests substitute fakes; [`Newznab`] is the HTTPS implementation.

mod newznab;
mod nzb;

use async_trait::async_trait;

use crate::easynews::{FileType, SearchBackend, SearchQuery};
use crate::error::Result;

pub use newznab::Newznab;
pub use nzb::parse_nzb;

/// One release in an indexer's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexerRelease {
    pub title: String,
    pub guid: String,
    pub size_bytes: u64,
    pub categories: Vec<u32>,
    pub runtime_mins: Option<u32>,
    pub languages: Vec<String>,
    pub imdb: Option<String>,
    pub password: Option<i32>,
    pub grabs: Option<u32>,
    /// As NZBGeek sends it.
    pub usenetdate: Option<String>,
}

/// One file of a release, as posted to Usenet.
#[derive(Debug, Clone, PartialEq)]
pub struct PostedFile {
    pub name: String,
    pub size_bytes: u64,
    pub groups: Vec<String>,
    /// The `N` of the subject's trailing `(1/N)`.
    pub parts: Option<u32>,
}

/// Anything that can look releases up. Tests substitute fakes.
#[async_trait]
pub trait Indexer: Send + Sync {
    /// Releases of a film by IMDb id (`tt1055369`).
    async fn movie_by_imdb(&self, imdb_id: &str) -> Result<Vec<IndexerRelease>>;
    /// Releases of a film by title text.
    async fn movie_by_title(&self, text: &str) -> Result<Vec<IndexerRelease>>;
    /// The files of one release, largest first.
    async fn files(&self, guid: &str) -> Result<Vec<PostedFile>>;
}

/// How many rows Easynews has for a posted file: a search for its name without the extension.
/// Zero means Easynews does not serve it (under that name).
pub async fn easynews_rows(backend: &dyn SearchBackend, file: &PostedFile) -> Result<usize> {
    let query = SearchQuery::new(without_extension(&file.name), FileType::Video);
    Ok(backend.search(&query).await?.rows.len())
}

/// `name.mkv` is `name`; a trailing piece that is not a short alphanumeric extension (one with
/// a letter in it) is kept, so `Show.S02E05` stays whole.
fn without_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && (1..=5).contains(&ext.len())
                && ext.bytes().all(|b| b.is_ascii_alphanumeric())
                && ext.bytes().any(|b| b.is_ascii_alphabetic()) =>
        {
            stem
        }
        _ => name,
    }
}
