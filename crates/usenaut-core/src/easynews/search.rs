//! The search trait and its HTTPS implementation.

use std::collections::HashSet;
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
    let (pages, _) = pages_with_coverage(backend, q, max_pages, false).await?;
    Ok(merge_pages(pages))
}

/// Keep each page's signing data and whether the provider's reported window was covered.
pub(crate) async fn search_window(
    backend: &(impl SearchBackend + ?Sized),
    q: &SearchQuery,
    max_pages: u32,
) -> Result<(Vec<SearchPage>, bool)> {
    pages_with_coverage(backend, q, max_pages, true).await
}

async fn pages_with_coverage(
    backend: &(impl SearchBackend + ?Sized),
    q: &SearchQuery,
    max_pages: u32,
    strict: bool,
) -> Result<(Vec<SearchPage>, bool)> {
    let first = backend.search(q).await?;
    let first_hash = first.rows.first().map(|row| row.hash.clone());
    let mut last = first.page;
    let advertised = first.num_pages;
    let mut ordered = first.page == q.page;
    let mut pages = vec![first];
    let mut query = q.clone();
    while (pages.len() as u32) < max_pages && first_hash.is_some() && last < advertised {
        query.page += 1;
        let mut next = backend.search(&query).await?;
        let repeats = if strict {
            next.rows.iter().all(|row| {
                pages
                    .iter()
                    .any(|page| page.rows.iter().any(|prior| prior.hash == row.hash))
            })
        } else {
            next.rows.first().map(|row| &row.hash) == first_hash.as_ref()
        };
        if next.rows.is_empty() || repeats {
            break;
        }
        last = query.page;
        ordered &= next.page == last && next.num_pages == advertised;
        next.page = last;
        pages.push(next);
    }
    let empty_sentinel =
        first_hash.is_none() && pages[0].total == 0 && advertised == 0 && last == 0;
    let complete = (empty_sentinel
        || (ordered && last >= advertised && (first_hash.is_some() || pages[0].total == 0)))
        && (!strict || reported_counts_match(&pages));
    Ok((pages, complete))
}

fn reported_counts_match(pages: &[SearchPage]) -> bool {
    // Provider totals cover the whole query. Returned counts cover raw rows on one page.
    let unique = pages
        .iter()
        .flat_map(|page| page.rows.iter().map(|row| &row.hash))
        .collect::<HashSet<_>>()
        .len() as u64;
    pages.iter().all(|page| {
        (page.total == 0 || page.total == unique)
            && (page.returned == 0 || page.returned as usize == page.rows.len())
    })
}

pub(crate) fn merge_pages(mut pages: Vec<SearchPage>) -> SearchPage {
    let mut merged = pages.remove(0);
    for next in pages {
        merged.page = next.page;
        merged.returned += next.returned;
        merged.rows.extend(next.rows);
    }
    merged
}

#[cfg(test)]
mod fd10 {
    use super::{FileType, SearchBackend, SearchPage, SearchQuery, search_window};
    use crate::error::{Error, Result};
    use serde_json::json;

    struct Pages(Vec<SearchPage>);

    #[async_trait::async_trait]
    impl SearchBackend for Pages {
        async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
            self.0
                .get(query.page.saturating_sub(1) as usize)
                .cloned()
                .ok_or_else(|| Error::Unsupported {
                    what: "unplanned search page".into(),
                })
        }
    }

    fn response(page: u32, pages: u32, hash: Option<&str>) -> serde_json::Result<SearchPage> {
        let data = hash.map(|hash| {
            json!({
                "hash": hash, "fn": "Sample.s01e01.1080p", "extension": ".mkv",
                "rawSize": 10000, "sig": "fixture", "type": "VIDEO"
            })
        });
        serde_json::from_value(json!({
            "page": page, "numPages": pages, "sid": "fixture",
            "downURL": "https://fixture.invalid/download", "dlFarm": "fixture",
            "dlPort": 443, "data": data.into_iter().collect::<Vec<_>>()
        }))
    }

    #[tokio::test]
    async fn empty_window_needs_all_three_zero_values_for_the_shortcut()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let query = SearchQuery::new("sample", FileType::Video);
        let (_, complete) = search_window(&Pages(vec![response(0, 0, None)?]), &query, 3).await?;
        assert!(complete);
        let (_, complete) = search_window(&Pages(vec![response(0, 2, None)?]), &query, 3).await?;
        assert!(!complete);
        Ok(())
    }

    #[tokio::test]
    async fn truncated_and_inconsistent_windows_cannot_count_as_complete()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let query = SearchQuery::new("sample", FileType::Video);
        let first = response(1, 2, Some("first"))?;
        let (_, complete) = search_window(&Pages(vec![first.clone()]), &query, 1).await?;
        assert!(!complete);
        for (page, advertised, expected) in [(2, 2, true), (1, 2, false), (2, 3, false)] {
            let (_, complete) = search_window(
                &Pages(vec![
                    first.clone(),
                    response(page, advertised, Some("next"))?,
                ]),
                &query,
                2,
            )
            .await?;
            assert_eq!(complete, expected, "page {page} of {advertised}");
        }
        Ok(())
    }
}
