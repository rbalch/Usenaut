//! TMDB over HTTPS: the canonical title, year and runtime of a film.
//!
//! The service is outside our control, so what it sends is data: a response is read only up to
//! a cap while it streams and every request has a deadline. The API key travels in the query
//! string, so a URL is never shown: a failure is `Error::Metadata` with a fixed message, and
//! the key is a [`Secret`], which prints as `[redacted]` even in `Debug`.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use super::{Date, Episode, MetadataProvider, MovieMatch, ShowMatch, normalise_title};
use crate::config::is_http_url;
use crate::error::{Error, Result};
use crate::secrets::Secret;

/// The most of a response that is read; a bigger body is refused while it streams.
const MAX_BODY: usize = 1024 * 1024;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Why a [`Tmdb`] could not be made.
#[derive(Debug)]
pub enum TmdbSetup {
    /// There is no key.
    NotConfigured,
    /// The base URL is bad or the HTTP client could not be built, as `Tvmaze::new` reports it.
    Client(Error),
}

/// Talks to a TMDB v3 API (`[metadata] tmdb_base_url`): `search/movie` and `movie/{id}`.
#[derive(Debug)]
pub struct Tmdb {
    http: reqwest::Client,
    base: Url,
    key: Secret,
}

impl Tmdb {
    pub fn new(base_url: &str, api_key: Option<Secret>) -> std::result::Result<Tmdb, TmdbSetup> {
        let key = api_key
            .filter(|k| !k.expose().is_empty())
            .ok_or(TmdbSetup::NotConfigured)?;
        let bad = || {
            TmdbSetup::Client(Error::Invalid {
                path: PathBuf::from("config.toml"),
                key: "metadata.tmdb_base_url".to_owned(),
                reason: "must be an http:// or https:// URL".to_owned(),
            })
        };
        if !is_http_url(base_url) {
            return Err(bad());
        }
        let base = Url::parse(base_url.trim()).map_err(|_| bad())?;
        if base.cannot_be_a_base() {
            return Err(bad());
        }
        let http = reqwest::Client::builder()
            .user_agent(concat!("usenaut/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .build()
            .map_err(|e| TmdbSetup::Client(transport_error(&e)))?;
        Ok(Tmdb { http, base, key })
    }

    /// `base` with `segments` added to its path and the key as a query parameter, then
    /// `query` (if any) as `query=`.
    fn url(&self, segments: &[&str], query: Option<&str>) -> Result<Url> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| failed("the base URL cannot take a path"))?
            .pop_if_empty()
            .extend(segments);
        {
            let mut pairs = url.query_pairs_mut();
            if let Some(query) = query {
                pairs.append_pair("query", query);
            }
            pairs.append_pair("api_key", self.key.expose());
        }
        Ok(url)
    }

    /// GET `url` and read its JSON, never more than [`MAX_BODY`] bytes of it.
    async fn get_json<T: DeserializeOwned>(&self, url: Url) -> Result<T> {
        let mut response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| transport_error(&e))?;
        let status = response.status();
        if !status.is_success() {
            return Err(failed(&format!(
                "TMDB answered with HTTP status {}",
                status.as_u16()
            )));
        }
        let mut raw: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| transport_error(&e))? {
            if raw.len() + chunk.len() > MAX_BODY {
                return Err(failed("the response is larger than 1 MiB"));
            }
            raw.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&raw).map_err(|_| failed("the response is not the JSON expected"))
    }
}

/// A failed request as `Error::Metadata`. Nothing of the URL is kept: only what kind of
/// failure it was.
fn transport_error(e: &reqwest::Error) -> Error {
    let what = if e.is_timeout() {
        "the request timed out"
    } else if e.is_connect() {
        "could not connect"
    } else {
        "the request failed"
    };
    failed(what)
}

fn failed(message: &str) -> Error {
    Error::Metadata {
        message: message.to_owned(),
    }
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    results: Vec<RawMovie>,
}

#[derive(Deserialize)]
struct RawMovie {
    id: u32,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    popularity: f64,
}

#[derive(Deserialize)]
struct Detail {
    #[serde(default)]
    runtime: Option<u32>,
}

/// A search hit with what its ordering needs.
struct Hit {
    found: MovieMatch,
    /// Does `title` or `original_title` equal the query once both are normalised?
    exact: bool,
}

/// Best first: an exact title match, then the release year closest to `year` (when there is
/// one; a hit with no date is furthest), then the most popular. The year is a hint only.
fn order(mut hits: Vec<Hit>, year: Option<u16>) -> Vec<MovieMatch> {
    hits.sort_by(|a, b| {
        let gap = |h: &Hit| match (year, h.found.year) {
            (Some(wanted), Some(released)) => wanted.abs_diff(released),
            (Some(_), None) => u16::MAX,
            (None, _) => 0,
        };
        b.exact
            .cmp(&a.exact)
            .then_with(|| gap(a).cmp(&gap(b)))
            .then_with(|| b.found.popularity.total_cmp(&a.found.popularity))
    });
    hits.into_iter().map(|h| h.found).collect()
}

#[async_trait]
impl MetadataProvider for Tmdb {
    async fn find_show(&self, _title: &str, _year: Option<u16>) -> Result<Vec<ShowMatch>> {
        Err(not_tv())
    }

    async fn episodes(&self, _show_id: u32, _season: u32) -> Result<Vec<Episode>> {
        Err(not_tv())
    }

    async fn seasons(&self, _show_id: u32) -> Result<Vec<u32>> {
        Err(not_tv())
    }

    async fn latest_aired_season(&self, _show_id: u32) -> Result<Option<u32>> {
        Err(not_tv())
    }

    async fn find_movie(&self, title: &str, year: Option<u16>) -> Result<Option<Vec<MovieMatch>>> {
        let wanted = normalise_title(title, true);
        let search: Search = self
            .get_json(self.url(&["search", "movie"], Some(title))?)
            .await?;
        let hits = search
            .results
            .into_iter()
            .filter_map(|r| {
                let same = |name: &Option<String>| {
                    name.as_deref()
                        .is_some_and(|n| normalise_title(n, true) == wanted)
                };
                let exact = same(&r.title) || same(&r.original_title);
                // A result with no name cannot name a file.
                let title = r
                    .title
                    .or(r.original_title)
                    .filter(|t| !t.trim().is_empty())?;
                Some(Hit {
                    exact,
                    found: MovieMatch {
                        tmdb_id: r.id,
                        title,
                        year: r
                            .release_date
                            .as_deref()
                            .and_then(Date::parse)
                            .map(|d| d.year),
                        popularity: r.popularity,
                        runtime_mins: None,
                    },
                })
            })
            .collect();
        let mut matches = order(hits, year);
        if let Some(first) = matches.first_mut() {
            let id = first.tmdb_id.to_string();
            let detail: Detail = self.get_json(self.url(&["movie", &id], None)?).await?;
            // TMDB writes 0 for a runtime it does not know.
            first.runtime_mins = detail.runtime.filter(|m| *m > 0);
        }
        Ok(Some(matches))
    }
}

fn not_tv() -> Error {
    failed("TMDB looks up films, not shows")
}
