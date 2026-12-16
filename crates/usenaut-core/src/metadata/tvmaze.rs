//! TVmaze over HTTPS: show search and episode lists, no key.
//!
//! The service is outside our control, so what it sends is data, not a promise: a response is
//! read only up to a cap while it streams, nothing is sized from a length it claims, and
//! every request has a deadline. A failure is `Error::Metadata`, never carrying the URL.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use super::{Calendar, Date, Episode, MetadataProvider, ShowMatch};
use crate::config::is_http_url;
use crate::error::{Error, Result};

/// The most of a response that is read; a bigger body is refused while it streams.
const MAX_BODY: usize = 1024 * 1024;

/// How long a connection may take to open, and a whole request (body included) to finish.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Scores this close to the best count as tied, and the tie is broken by the premiere.
const TIE: f64 = 0.01;

/// Talks to a TVmaze API (`[metadata] tvmaze_base_url`): `search/shows?q=` and
/// `shows/{id}/episodes`.
pub struct Tvmaze {
    http: reqwest::Client,
    base: Url,
    calendar: Arc<dyn Calendar>,
    /// Each show's episode list, fetched once: `seasons` and `episodes` share it.
    lists: Mutex<HashMap<u32, Arc<Vec<Episode>>>>,
}

impl Tvmaze {
    pub fn new(base_url: &str, calendar: Arc<dyn Calendar>) -> Result<Tvmaze> {
        Tvmaze::with_timeouts(base_url, calendar, CONNECT_TIMEOUT, TOTAL_TIMEOUT)
    }

    /// As [`Tvmaze::new`], with other timeouts (a test cannot wait fifteen seconds).
    pub fn with_timeouts(
        base_url: &str,
        calendar: Arc<dyn Calendar>,
        connect: Duration,
        total: Duration,
    ) -> Result<Tvmaze> {
        let bad = || Error::Invalid {
            path: PathBuf::from("config.toml"),
            key: "metadata.tvmaze_base_url".to_owned(),
            reason: "must be an http:// or https:// URL".to_owned(),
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
            .connect_timeout(connect)
            .timeout(total)
            .build()
            .map_err(transport_error)?;
        Ok(Tvmaze {
            http,
            base,
            calendar,
            lists: Mutex::new(HashMap::new()),
        })
    }

    /// `base` with `segments` added to its path.
    fn url(&self, segments: &[&str]) -> Result<Url> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| failed("the base URL cannot take a path"))?
            .pop_if_empty()
            .extend(segments);
        Ok(url)
    }

    /// GET `url` and read its JSON, never more than [`MAX_BODY`] bytes of it.
    async fn get_json<T: DeserializeOwned>(&self, url: Url) -> Result<T> {
        let mut response = self.http.get(url).send().await.map_err(transport_error)?;
        let status = response.status();
        if !status.is_success() {
            return Err(failed(&format!(
                "TVmaze answered with HTTP status {}",
                status.as_u16()
            )));
        }
        // Read what arrives, never more than the cap, and never size anything from what the
        // server says it will send.
        let mut raw: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
            if raw.len() + chunk.len() > MAX_BODY {
                return Err(failed("the response is larger than 1 MiB"));
            }
            raw.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&raw).map_err(|_| failed("the response is not the JSON expected"))
    }

    /// Every episode of `show_id` with a season and a number, fetched at most once.
    async fn episode_list(&self, show_id: u32) -> Result<Arc<Vec<Episode>>> {
        if let Some(list) = self
            .lists
            .lock()
            .ok()
            .and_then(|l| l.get(&show_id).cloned())
        {
            return Ok(list);
        }
        let url = self.url(&["shows", &show_id.to_string(), "episodes"])?;
        let raw: Vec<RawEpisode> = self.get_json(url).await?;
        let today = self.calendar.today();
        let list: Arc<Vec<Episode>> = Arc::new(
            raw.into_iter()
                .filter_map(|e| e.into_episode(today))
                .collect(),
        );
        if let Ok(mut lists) = self.lists.lock() {
            lists.insert(show_id, list.clone());
        }
        Ok(list)
    }
}

/// A failed request as `Error::Metadata`. Nothing of the URL is kept: only what kind of
/// failure it was.
fn transport_error(e: reqwest::Error) -> Error {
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
struct Hit {
    #[serde(default)]
    score: f64,
    show: RawShow,
}

#[derive(Deserialize)]
struct RawShow {
    id: u32,
    name: String,
    #[serde(default)]
    premiered: Option<String>,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Deserialize)]
struct RawEpisode {
    #[serde(default)]
    season: Option<u32>,
    #[serde(default)]
    number: Option<u32>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    airdate: Option<String>,
    #[serde(default)]
    runtime: Option<u32>,
}

impl RawEpisode {
    /// `None` for an entry with no season or number (a special): it cannot be asked for.
    fn into_episode(self, today: Date) -> Option<Episode> {
        let airdate = self.airdate.as_deref().and_then(Date::parse);
        Some(Episode {
            season: self.season?,
            number: self.number?,
            name: self.name.unwrap_or_default(),
            airdate,
            runtime_mins: self.runtime,
            aired: airdate.is_some_and(|d| d <= today),
        })
    }
}

/// Best first: by TVmaze's score, but scores within [`TIE`] of the best are tied, and a tie
/// goes to a show that has premiered, then to the one premiered in `year`.
fn order(mut hits: Vec<(f64, ShowMatch)>, year: Option<u16>) -> Vec<ShowMatch> {
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = hits.first().map_or(0.0, |h| h.0);
    let tied = hits.iter().take_while(|h| best - h.0 <= TIE).count();
    hits[..tied].sort_by_key(|(_, show)| {
        (
            show.premiered_year.is_none(),
            year.is_some_and(|y| show.premiered_year != Some(y)),
        )
    });
    hits.into_iter().map(|(_, show)| show).collect()
}

#[async_trait]
impl MetadataProvider for Tvmaze {
    async fn find_show(&self, title: &str, year: Option<u16>) -> Result<Vec<ShowMatch>> {
        let mut url = self.url(&["search", "shows"])?;
        url.query_pairs_mut().append_pair("q", title);
        let hits: Vec<Hit> = self.get_json(url).await?;
        let shows = hits
            .into_iter()
            .map(|h| {
                let premiered_year = h
                    .show
                    .premiered
                    .as_deref()
                    .and_then(Date::parse)
                    .map(|d| d.year);
                (
                    h.score,
                    ShowMatch {
                        tvmaze_id: h.show.id,
                        name: h.show.name,
                        premiered_year,
                        status: h.show.status.unwrap_or_default(),
                    },
                )
            })
            .collect();
        Ok(order(shows, year))
    }

    async fn episodes(&self, show_id: u32, season: u32) -> Result<Vec<Episode>> {
        Ok(self
            .episode_list(show_id)
            .await?
            .iter()
            .filter(|e| e.season == season)
            .cloned()
            .collect())
    }

    async fn seasons(&self, show_id: u32) -> Result<Vec<u32>> {
        let seasons: BTreeSet<u32> = self
            .episode_list(show_id)
            .await?
            .iter()
            .filter(|e| e.aired)
            .map(|e| e.season)
            .collect();
        Ok(seasons.into_iter().collect())
    }

    async fn other_names(&self, show_id: u32, name: &str) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Aka {
            name: String,
        }
        let id = show_id.to_string();
        let entries: Vec<Aka> = self.get_json(self.url(&["shows", &id, "akas"])?).await?;
        let latin =
            regex::Regex::new(r"^[\p{Latin}\P{L}]+$").map_err(|_| failed("invalid name filter"))?;
        let canonical = name.to_lowercase();
        Ok(entries
            .into_iter()
            .map(|aka| aka.name)
            .filter(|alias| alias.to_lowercase() != canonical && latin.is_match(alias))
            .collect())
    }

    async fn latest_aired_season(&self, show_id: u32) -> Result<Option<u32>> {
        Ok(self.seasons(show_id).await?.last().copied())
    }
}
