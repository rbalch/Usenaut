//! The indexer edge: what NZBGeek knows about a film and the file names a release was posted
//! under. The trait lets tests substitute fakes; [`Newznab`] is the HTTPS implementation.

mod newznab;
mod nzb;

use async_trait::async_trait;

use crate::easynews::{FileType, Row, SearchBackend, SearchQuery};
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

/// What an Easynews search for a posted file found.
#[derive(Debug, Clone)]
pub struct EasynewsMatch {
    /// Rows whose `fn` equals the posted name, case-insensitive.
    pub exact: Vec<Row>,
    /// Rows on the page searched.
    pub rows_seen: usize,
    /// Easynews' total result count for the search.
    pub total: u64,
}

/// The rows whose name equals the posted file's name without its extension, ASCII
/// case-insensitive. Extension and size are not compared.
pub fn exact_rows<'a>(rows: &'a [Row], file: &PostedFile) -> Vec<&'a Row> {
    let wanted = without_extension(&file.name);
    rows.iter()
        .filter(|row| row.name.eq_ignore_ascii_case(wanted))
        .collect()
}

/// One Easynews search for the posted file's name without its extension, and the rows of it
/// that match exactly.
pub async fn easynews_match(
    backend: &dyn SearchBackend,
    file: &PostedFile,
) -> Result<EasynewsMatch> {
    let query = SearchQuery::new(without_extension(&file.name), FileType::Video);
    let page = backend.search(&query).await?;
    let exact = exact_rows(&page.rows, file).into_iter().cloned().collect();
    Ok(EasynewsMatch {
        exact,
        rows_seen: page.rows.len(),
        total: page.total,
    })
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
