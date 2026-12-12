//! The Newznab client for NZBGeek.
//!
//! The API key travels in the query string, so a URL is never shown: a failure is an
//! [`Error::IndexerRequest`] with a fixed message, and the key is a [`Secret`], which prints as
//! `[redacted]` even in `Debug`. What the service sends is data: a response is read only up to
//! a cap while it streams and every request has a deadline.

use std::time::{Duration, Instant};

use async_trait::async_trait;
use roxmltree::{Document, Node};
use url::Url;

use super::nzb::{files_of, options, unreadable};
use super::{Indexer, IndexerRelease, PostedFile};
use crate::config::is_http_url;
use crate::error::{Error, Result};
use crate::secrets::Secret;

const USER_AGENT: &str = concat!("usenaut/", env!("CARGO_PKG_VERSION"));
const MIN_GAP: Duration = Duration::from_secs(1);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(60);
/// The most of a response that is read: a full NZB of a 4K film is a few MiB.
const MAX_BODY: usize = 64 * 1024 * 1024;
/// The longest description of an error document that is kept.
const MAX_DESCRIPTION: usize = 200;
const RESULT_LIMIT: &str = "100";

/// Talks to a Newznab API (`[indexer] base_url`) at one request a second.
#[derive(Debug)]
pub struct Newznab {
    http: reqwest::Client,
    endpoint: Url,
    key: Secret,
    gap: Duration,
    /// When the previous request started; held across the wait so callers queue.
    last: tokio::sync::Mutex<Option<Instant>>,
}

impl Newznab {
    pub fn new(base_url: &str, api_key: Secret) -> Result<Newznab> {
        Self::with_min_gap(base_url, api_key, MIN_GAP)
    }

    /// As [`Newznab::new`], with the least time between two requests (tests use zero).
    pub fn with_min_gap(base_url: &str, api_key: Secret, gap: Duration) -> Result<Newznab> {
        let bad_url = || failed("the base URL is not a valid http(s) URL");
        if !is_http_url(base_url) {
            return Err(bad_url());
        }
        let mut endpoint = Url::parse(base_url.trim()).map_err(|_| bad_url())?;
        endpoint
            .path_segments_mut()
            .map_err(|()| bad_url())?
            .pop_if_empty()
            .push("api");
        // No redirects: the key is in the query string and must never follow one elsewhere.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .build()
            .map_err(|e| transport_error(&e))?;
        Ok(Newznab {
            http,
            endpoint,
            key: api_key,
            gap,
            last: tokio::sync::Mutex::new(None),
        })
    }

    /// Wait until at least the gap has passed since the previous request began.
    async fn throttle(&self) {
        let mut last = self.last.lock().await;
        if let Some(prev) = *last
            && let Some(wait) = self.gap.checked_sub(prev.elapsed())
        {
            tokio::time::sleep(wait).await;
        }
        *last = Some(Instant::now());
    }

    /// GET `/api` with `params` and the key; the body, read up to [`MAX_BODY`] bytes.
    async fn get(&self, params: &[(&str, &str)]) -> Result<String> {
        let mut url = self.endpoint.clone();
        {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in params {
                pairs.append_pair(k, v);
            }
            pairs.append_pair("apikey", self.key.expose());
        }
        self.throttle().await;
        let mut response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| transport_error(&e))?;
        let status = response.status();
        if !status.is_success() {
            return Err(failed(&format!(
                "NZBGeek answered with HTTP status {}",
                status.as_u16()
            )));
        }
        let mut raw: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| transport_error(&e))? {
            if raw.len() + chunk.len() > MAX_BODY {
                return Err(failed("the response is larger than 64 MiB"));
            }
            raw.extend_from_slice(&chunk);
        }
        String::from_utf8(raw).map_err(|_| unreadable())
    }

    async fn movies(&self, params: &[(&str, &str)]) -> Result<Vec<IndexerRelease>> {
        let body = self.get(params).await?;
        let doc = Document::parse_with_options(&body, options()).map_err(|_| unreadable())?;
        refusal(&doc)?;
        releases_of(&doc)
    }
}

#[async_trait]
impl Indexer for Newznab {
    async fn movie_by_imdb(&self, imdb_id: &str) -> Result<Vec<IndexerRelease>> {
        let digits = imdb_id.trim().strip_prefix("tt").unwrap_or(imdb_id.trim());
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(failed("the IMDb id must be tt followed by digits"));
        }
        self.movies(&[
            ("t", "movie"),
            ("imdbid", digits),
            ("extended", "1"),
            ("limit", RESULT_LIMIT),
        ])
        .await
    }

    async fn movie_by_title(&self, text: &str) -> Result<Vec<IndexerRelease>> {
        self.movies(&[
            ("t", "movie"),
            ("q", text),
            ("extended", "1"),
            ("limit", RESULT_LIMIT),
        ])
        .await
    }

    async fn files(&self, guid: &str) -> Result<Vec<PostedFile>> {
        let body = self.get(&[("t", "get"), ("id", guid)]).await?;
        let doc = Document::parse_with_options(&body, options()).map_err(|_| unreadable())?;
        refusal(&doc)?;
        files_of(&doc)
    }
}

/// A failed request. Nothing of the URL is kept.
fn failed(message: &str) -> Error {
    Error::IndexerRequest {
        message: message.to_owned(),
    }
}

fn transport_error(e: &reqwest::Error) -> Error {
    failed(if e.is_timeout() {
        "the request timed out"
    } else if e.is_connect() {
        "could not connect"
    } else {
        "the request failed"
    })
}

/// A root `<error code= description=>` is NZBGeek refusing, whatever the HTTP status said.
fn refusal(doc: &Document<'_>) -> Result<()> {
    let root = doc.root_element();
    if root.tag_name().name() != "error" {
        return Ok(());
    }
    let code = root
        .attribute("code")
        .and_then(|c| c.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let description: String = root
        .attribute("description")
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_DESCRIPTION)
        .collect();
    Err(Error::Indexer { code, description })
}

fn releases_of(doc: &Document<'_>) -> Result<Vec<IndexerRelease>> {
    let root = doc.root_element();
    if root.tag_name().name() != "rss" {
        return Err(unreadable());
    }
    Ok(root
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .filter_map(release_of)
        .collect())
}

/// Every `<newznab:attr name=… value=…>` of an item with the given name, in order.
fn attrs<'a>(item: Node<'a, 'a>, name: &'a str) -> impl Iterator<Item = &'a str> {
    item.children()
        .filter(|n| n.is_element() && n.tag_name().name() == "attr")
        .filter(move |n| n.attribute("name") == Some(name))
        .filter_map(|n| n.attribute("value"))
}

fn child_text<'a>(item: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    item.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
        .and_then(|n| n.text())
}

/// One item, or `None` when it has no guid attribute (the `<guid>` element is a permalink).
fn release_of(item: Node<'_, '_>) -> Option<IndexerRelease> {
    let guid = attrs(item, "guid").next()?.trim();
    if guid.is_empty() {
        return None;
    }
    let size_bytes = attrs(item, "size")
        .next()
        .and_then(|s| s.trim().parse().ok())
        .or_else(|| {
            item.children()
                .find(|n| n.is_element() && n.tag_name().name() == "enclosure")
                .and_then(|n| n.attribute("length"))
                .and_then(|s| s.trim().parse().ok())
        })
        .unwrap_or(0);
    Some(IndexerRelease {
        title: child_text(item, "title")
            .unwrap_or_default()
            .trim()
            .to_owned(),
        guid: guid.to_owned(),
        size_bytes,
        categories: attrs(item, "category")
            .filter_map(|c| c.trim().parse().ok())
            .collect(),
        runtime_mins: attrs(item, "runtime").next().and_then(runtime_mins),
        languages: attrs(item, "language")
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect(),
        imdb: attrs(item, "imdb").next().and_then(imdb_id),
        password: attrs(item, "password")
            .next()
            .and_then(|p| p.trim().parse().ok()),
        grabs: attrs(item, "grabs")
            .next()
            .and_then(|g| g.trim().parse().ok()),
        usenetdate: attrs(item, "usenetdate").next().map(str::to_owned),
    })
}

/// `"149 min"` is 149.
fn runtime_mins(text: &str) -> Option<u32> {
    let digits: String = text
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// NZBGeek sends `01055369`; the id is `tt` and at least seven digits, no more leading zeros.
fn imdb_id(text: &str) -> Option<String> {
    let digits = text.trim().trim_start_matches("tt");
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let trimmed = digits.trim_start_matches('0');
    Some(format!("tt{trimmed:0>7}"))
}
