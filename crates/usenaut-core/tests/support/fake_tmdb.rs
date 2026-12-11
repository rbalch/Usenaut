//! A TMDB stand-in for the movie tests: `find_movie` answers by normalised query and records
//! every call. The TV methods answer nothing. Included by `#[path]` from the test file that
//! needs it, so it uses every item.

use std::sync::Mutex;

use async_trait::async_trait;
use usenaut_core::error::{Error, Result};
use usenaut_core::metadata::{Episode, MetadataProvider, MovieMatch, ShowMatch};

/// What `find_movie` does.
enum Behaviour {
    Keyed(Vec<(String, Vec<MovieMatch>)>),
    Failing,
}

pub struct FakeTmdb {
    behaviour: Behaviour,
    queries: Mutex<Vec<(String, Option<u16>)>>,
}

/// Lower-case, every non-alphanumeric run one space, trimmed: how the fake keys a query.
fn normalised(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

impl FakeTmdb {
    /// Answers the matches listed for the normalised query, and `Some(vec![])` for any other.
    pub fn with_movies(movies: Vec<(&str, Vec<MovieMatch>)>) -> Self {
        Self {
            behaviour: Behaviour::Keyed(
                movies
                    .into_iter()
                    .map(|(q, m)| (normalised(q), m))
                    .collect(),
            ),
            queries: Mutex::new(Vec::new()),
        }
    }

    /// Every `find_movie` fails: no key, or TMDB is down.
    pub fn failing() -> Self {
        Self {
            behaviour: Behaviour::Failing,
            queries: Mutex::new(Vec::new()),
        }
    }

    /// Every `find_movie` call as `(title, year hint)`.
    pub fn queries(&self) -> Vec<(String, Option<u16>)> {
        self.queries.lock().map(|q| q.clone()).unwrap_or_default()
    }
}

fn no_tv() -> Error {
    Error::Metadata {
        message: "the TMDB fake knows no shows".to_owned(),
    }
}

#[async_trait]
impl MetadataProvider for FakeTmdb {
    async fn find_show(&self, _title: &str, _year: Option<u16>) -> Result<Vec<ShowMatch>> {
        Err(no_tv())
    }

    async fn episodes(&self, _show_id: u32, _season: u32) -> Result<Vec<Episode>> {
        Err(no_tv())
    }

    async fn seasons(&self, _show_id: u32) -> Result<Vec<u32>> {
        Err(no_tv())
    }

    async fn latest_aired_season(&self, _show_id: u32) -> Result<Option<u32>> {
        Err(no_tv())
    }

    async fn find_movie(&self, title: &str, year: Option<u16>) -> Result<Option<Vec<MovieMatch>>> {
        if let Ok(mut queries) = self.queries.lock() {
            queries.push((title.to_owned(), year));
        }
        match &self.behaviour {
            Behaviour::Failing => Err(Error::Metadata {
                message: "fake TMDB is down".to_owned(),
            }),
            Behaviour::Keyed(keyed) => {
                let wanted = normalised(title);
                Ok(Some(
                    keyed
                        .iter()
                        .find(|(q, _)| *q == wanted)
                        .map(|(_, m)| m.clone())
                        .unwrap_or_default(),
                ))
            }
        }
    }
}
