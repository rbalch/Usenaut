//! TMDB over HTTPS: the canonical title, year and runtime of a film.
//!
//! The service is outside our control, so what it sends is data: a response is read only up to
//! a cap while it streams and every request has a deadline. The API key travels in the query
//! string, so a URL is never shown: a failure is `Error::Metadata` with a fixed message, and
//! the key is a [`Secret`], which prints as `[redacted]` even in `Debug`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use super::{
    AltTitle, Calendar, Date, Episode, FilmFacts, MetadataProvider, MovieMatch, ShowMatch,
    normalise_title,
};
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
pub struct Tmdb {
    http: reqwest::Client,
    base: Url,
    key: Secret,
    calendar: Arc<dyn Calendar>,
}

impl std::fmt::Debug for Tmdb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tmdb").finish_non_exhaustive()
    }
}

impl Tmdb {
    pub fn new(
        base_url: &str,
        api_key: Option<Secret>,
        calendar: Arc<dyn Calendar>,
    ) -> std::result::Result<Tmdb, TmdbSetup> {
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
        Ok(Tmdb {
            http,
            base,
            key,
            calendar,
        })
    }

    /// `base` with `segments` added to its path and the key as a query parameter, then
    /// `query` (if any) as `query=`.
    fn url(&self, segments: &[&str], query: Option<&str>) -> Result<Url> {
        self.url_with(segments, query, &[])
    }

    /// As [`Tmdb::url`], with `extra` name and value pairs between the query and the key.
    fn url_with(
        &self,
        segments: &[&str],
        query: Option<&str>,
        extra: &[(&str, &str)],
    ) -> Result<Url> {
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
            for (name, value) in extra {
                pairs.append_pair(name, value);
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

/// `movie/{id}?append_to_response=alternative_titles,external_ids`: everything a film's facts
/// need but the collection. Every key but the id may be missing.
#[derive(Deserialize)]
struct Full {
    id: u32,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    original_language: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default)]
    belongs_to_collection: Option<CollectionRef>,
    #[serde(default)]
    alternative_titles: Option<AltTitles>,
    #[serde(default)]
    external_ids: Option<ExternalIds>,
}

#[derive(Deserialize)]
struct CollectionRef {
    id: u32,
}

#[derive(Deserialize)]
struct AltTitles {
    #[serde(default)]
    titles: Vec<RawAlt>,
}

#[derive(Deserialize)]
struct RawAlt {
    #[serde(default)]
    iso_3166_1: String,
    #[serde(default)]
    title: String,
}

#[derive(Deserialize)]
struct ExternalIds {
    #[serde(default)]
    imdb_id: Option<String>,
}

/// `collection/{id}`.
#[derive(Deserialize)]
struct Collection {
    #[serde(default)]
    parts: Vec<RawPart>,
}

#[derive(Deserialize)]
struct RawPart {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
}

fn release_date(text: &str) -> Option<Date> {
    if text.len() != 10 {
        return None;
    }
    let date = Date::parse(text)?;
    let days = match date.month {
        2 if date.year.is_multiple_of(4)
            && (!date.year.is_multiple_of(100) || date.year.is_multiple_of(400)) =>
        {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (date.year > 0 && date.day <= days).then_some(date)
}

fn year_of(date: Option<&str>) -> Option<u16> {
    date.and_then(Date::parse).map(|d| d.year)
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
        let today = self.calendar.today();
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
                        released: r
                            .release_date
                            .as_deref()
                            .and_then(release_date)
                            .is_some_and(|date| date <= today),
                        popularity: r.popularity,
                        runtime_mins: None,
                    },
                })
            })
            .collect();
        let mut matches = order(hits, year);
        let detail_index = MovieMatch::released_title_index(&matches, &wanted).unwrap_or(0);
        if let Some(chosen) = matches.get_mut(detail_index) {
            let id = chosen.tmdb_id.to_string();
            let detail: Detail = self.get_json(self.url(&["movie", &id], None)?).await?;
            // TMDB writes 0 for a runtime it does not know.
            chosen.runtime_mins = detail.runtime.filter(|m| *m > 0);
        }
        Ok(Some(matches))
    }

    async fn film_facts(&self, tmdb_id: u32) -> Result<Option<FilmFacts>> {
        let id = tmdb_id.to_string();
        let url = self.url_with(
            &["movie", &id],
            None,
            &[("append_to_response", "alternative_titles,external_ids")],
        )?;
        let full: Full = self.get_json(url).await?;
        // A film in a collection lists its siblings; a collection that cannot be read leaves
        // the facts without them rather than failing them.
        let mut parts: Vec<(String, Option<u16>)> = Vec::new();
        if let Some(collection) = &full.belongs_to_collection {
            let collection_id = collection.id.to_string();
            if let Ok(url) = self.url(&["collection", &collection_id], None)
                && let Ok(found) = self.get_json::<Collection>(url).await
            {
                parts = found
                    .parts
                    .into_iter()
                    .filter_map(|p| {
                        let title = p.title.filter(|t| !t.trim().is_empty())?;
                        Some((title, year_of(p.release_date.as_deref())))
                    })
                    .collect();
                // Release order; a film with no date goes last, and equal dates keep TMDB's.
                parts.sort_by_key(|(_, year)| year.unwrap_or(u16::MAX));
            }
        }
        let title = full
            .title
            .clone()
            .or_else(|| full.original_title.clone())
            .unwrap_or_default();
        Ok(Some(FilmFacts {
            tmdb_id: full.id,
            year: year_of(full.release_date.as_deref()),
            // TMDB writes 0 for a runtime it does not know.
            runtime_mins: full.runtime.filter(|m| *m > 0),
            imdb_id: full
                .external_ids
                .and_then(|ids| ids.imdb_id)
                .filter(|id| !id.trim().is_empty()),
            original_title: full.original_title.unwrap_or_else(|| title.clone()),
            original_language: full.original_language.unwrap_or_default(),
            alternative_titles: full
                .alternative_titles
                .map(|a| a.titles)
                .unwrap_or_default()
                .into_iter()
                .filter(|t| !t.title.trim().is_empty())
                .map(|t| AltTitle {
                    country: t.iso_3166_1,
                    title: t.title,
                })
                .collect(),
            title,
            collection: parts,
        }))
    }
}

fn not_tv() -> Error {
    failed("TMDB looks up films, not shows")
}

#[cfg(test)]
mod fd10 {
    use super::{Tmdb, release_date};
    use crate::metadata::SystemCalendar;
    use crate::secrets::Secret;
    use std::sync::Arc;

    #[test]
    fn release_dates_follow_month_lengths_and_leap_years() {
        for valid in ["2024-02-29", "2000-02-29", "2024-04-30", "0001-01-01"] {
            assert!(release_date(valid).is_some(), "{valid}");
        }
        for invalid in ["2023-02-29", "1900-02-29", "2024-04-31", "0000-01-01"] {
            assert!(release_date(invalid).is_none(), "{invalid}");
        }
    }

    #[tokio::test]
    async fn tmdb_debug_shows_type_and_omits_connection_details() -> std::result::Result<(), String>
    {
        let client = Tmdb::new(
            "https://metadata.invalid/v3/",
            Some(Secret::new("test-only-value")),
            Arc::new(SystemCalendar),
        )
        .map_err(|error| format!("fixture client setup failed: {error:?}"))?;
        assert_eq!(format!("{client:?}"), "Tmdb { .. }");
        Ok(())
    }
}
