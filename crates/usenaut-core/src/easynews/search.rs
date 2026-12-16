//! The search trait and its HTTPS implementation.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::StatusCode;
use url::Url;

use super::model::{FileType, SearchPage, SearchQuery};
use crate::error::{Error, Result};
use crate::secrets::{EasynewsCredentials, Secret};

const SEARCH_PATH: [&str; 4] = ["2.0", "search", "solr-search", "advanced"];
const USER_AGENT: &str = concat!("usenaut/", env!("CARGO_PKG_VERSION"));
const MIN_GAP: Duration = Duration::from_secs(1);
const TIMEOUT: Duration = Duration::from_secs(30);
const VIDEO_EXTENSIONS: &str = "m4v,3gp,mov,divx,xvid,wmv,avi,mpg,mpeg,mp4,mkv,avc,flv,webm";

/// Anything that can search Easynews. Tests substitute fakes.
#[async_trait]
pub trait SearchBackend: Send + Sync {
    async fn search(&self, q: &SearchQuery) -> Result<SearchPage>;
}

/// A monotonic clock and a sleeper, injectable so throttling tests never sleep.
#[async_trait]
pub trait Clock: Send + Sync {
    /// Time since an arbitrary fixed origin.
    fn now(&self) -> Duration;
    async fn sleep(&self, d: Duration);
}

/// The real clock, shared by the search throttle and the download rate.
pub(crate) struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub(crate) fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

#[async_trait]
impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }
    async fn sleep(&self, d: Duration) {
        tokio::time::sleep(d).await;
    }
}

/// The HTTPS search client for the Easynews members site.
pub struct HttpsSearch {
    http: reqwest::Client,
    endpoint: Url,
    username: String,
    password: Secret,
    clock: Arc<dyn Clock>,
    /// When the previous search started; held across the wait so callers queue.
    last: tokio::sync::Mutex<Option<Duration>>,
}

impl HttpsSearch {
    /// A client against `base_url` that throttles on the real clock.
    pub fn new(base_url: &str, creds: &EasynewsCredentials) -> Result<Self> {
        let clock = Arc::new(SystemClock::new());
        Self::with_clock(base_url, creds, clock)
    }

    /// As [`HttpsSearch::new`], with an injected clock.
    pub fn with_clock(
        base_url: &str,
        creds: &EasynewsCredentials,
        clock: Arc<dyn Clock>,
    ) -> Result<Self> {
        // `Config::validate` checks `easynews.base_url` with the config path in the message;
        // this only guards callers that build the client from some other source.
        let bad_url = || Error::EasynewsRequest {
            message: "the base URL is not a valid http(s) URL".to_owned(),
        };
        let mut endpoint = Url::parse(base_url).map_err(|_| bad_url())?;
        endpoint
            .path_segments_mut()
            .map_err(|()| bad_url())?
            .pop_if_empty()
            .extend(SEARCH_PATH);
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(TIMEOUT)
            .build()
            .map_err(request_error)?;
        Ok(Self {
            http,
            endpoint,
            username: creds.username.clone(),
            password: creds.password.clone(),
            clock,
            last: tokio::sync::Mutex::new(None),
        })
    }

    /// Wait until at least [`MIN_GAP`] has passed since the previous search began.
    async fn throttle(&self) {
        let mut last = self.last.lock().await;
        if let Some(prev) = *last {
            let elapsed = self.clock.now().saturating_sub(prev);
            if let Some(wait) = MIN_GAP.checked_sub(elapsed) {
                self.clock.sleep(wait).await;
            }
        }
        *last = Some(self.clock.now());
    }
}

/// Characters that turn up as apostrophes: ASCII, U+2019, U+2018 and U+02BC.
const APOSTROPHES: [char; 4] = ['\'', '’', '‘', 'ʼ'];

/// What goes in `gps`: no special characters. Easynews answers an empty body to a `:` and
/// zero rows to a `?`, so apostrophes are deleted (release names spell `Greys`) and every
/// other non-alphanumeric becomes a space, with whitespace collapsed.
fn search_text(text: &str) -> String {
    let spaced: String = text
        .chars()
        .filter(|c| !APOSTROPHES.contains(c))
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn request_error(e: reqwest::Error) -> Error {
    // `without_url` strips the request URL (and its query string) from the error, so the
    // message can never carry one. The cause chain is appended because the top-level text
    // alone ("error sending request") hides why, such as a refused connection.
    let e = e.without_url();
    let mut message = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    Error::EasynewsRequest { message }
}

#[async_trait]
impl SearchBackend for HttpsSearch {
    async fn search(&self, q: &SearchQuery) -> Result<SearchPage> {
        self.throttle().await;
        let mut params: Vec<(&str, String)> = vec![
            (
                "gps",
                if q.scene_episode {
                    q.text.clone()
                } else {
                    search_text(&q.text)
                },
            ),
            ("fty[]", q.file_type.as_param().to_owned()),
            ("pno", q.page.to_string()),
            ("pby", q.per_page.to_string()),
            ("s1", "relevance".to_owned()),
            ("s1d", "-".to_owned()),
            ("st", "adv".to_owned()),
            ("sb", "1".to_owned()),
            ("spamf", "1".to_owned()),
            ("u", "1".to_owned()),
            ("gx", "1".to_owned()),
            ("sS", "3".to_owned()),
            ("safeO", "0".to_owned()),
        ];
        if q.file_type == FileType::Video {
            params.push(("fex", VIDEO_EXTENSIONS.to_owned()));
        }
        let resp = self
            .http
            .get(self.endpoint.clone())
            .basic_auth(&self.username, Some(self.password.expose()))
            .query(&params)
            .send()
            .await
            .map_err(request_error)?;
        let status = resp.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(Error::EasynewsAuth);
        }
        // Deliberately before the HTML check: a 502 gateway page is a server fault, not a
        // credentials problem, so it reports its status instead of an auth error.
        if !status.is_success() {
            return Err(Error::EasynewsHttp {
                status: status.as_u16(),
            });
        }
        let body = resp.text().await.map_err(request_error)?;
        // The JSON arrives labelled text/html; a body that really is HTML is a login page.
        if body.trim_start().starts_with('<') {
            return Err(Error::EasynewsAuth);
        }
        // Easynews answers 200 with no body for some malformed searches.
        if body.trim().is_empty() {
            return Err(Error::EasynewsParse {
                detail: "empty response".to_owned(),
            });
        }
        serde_json::from_str(&body).map_err(|e| Error::EasynewsParse {
            detail: format!(
                "{:?} error at line {} column {}",
                e.classify(),
                e.line(),
                e.column()
            ),
        })
    }
}

/// Fetch pages `q.page..` until `numPages`, an empty page, a repeat of the first page's
/// first hash, or `max_pages` requests. Rows are concatenated onto the first page, whose
/// `page` is updated to the last page fetched.
pub async fn search_all(
    backend: &(impl SearchBackend + ?Sized),
    q: &SearchQuery,
    max_pages: u32,
) -> Result<SearchPage> {
    let mut merged = backend.search(q).await?;
    let first_hash = merged.rows.first().map(|r| r.hash.clone());
    let mut fetched = 1;
    let mut query = q.clone();
    while fetched < max_pages && !merged.rows.is_empty() && merged.page < merged.num_pages {
        query.page += 1;
        let next = backend.search(&query).await?;
        if next.rows.is_empty() || next.rows.first().map(|r| &r.hash) == first_hash.as_ref() {
            break;
        }
        merged.page = query.page;
        merged.returned += next.returned;
        merged.rows.extend(next.rows);
        fetched += 1;
    }
    Ok(merged)
}
