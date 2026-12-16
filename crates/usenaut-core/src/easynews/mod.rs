//! Easynews search client: the [`SearchBackend`] trait, its HTTPS implementation and the
//! row model. Downloads live in `crate::download`.

mod model;
mod search;

pub use model::{FileType, Row, SearchPage, SearchQuery, download_url};
pub use search::{Clock, HttpsSearch, SearchBackend, search_all};
pub(crate) use search::{merge_pages, search_window};

pub(crate) use search::{SystemClock, request_error};
