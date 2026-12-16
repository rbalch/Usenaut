//! Fakes for the `get` tests: a search that returns the Dune fixture with a fresh sig on every
//! call, a transport that records requests and writes a small file, and a clock that ticks a fixed
//! step per reading.

use std::collections::VecDeque;
use std::error::Error as StdError;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use usenaut_core::download::{
    FetchRequest, FetchedFile, FileProgress, ProgressEvent, ProgressSink, Transport,
};
use usenaut_core::easynews::{Clock, SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::{Error, Result};
use usenaut_core::metadata::{Calendar, Date, Episode, MetadataProvider, ShowMatch};
use usenaut_core::secrets::Secret;

pub fn fixture_page(name: &str) -> std::result::Result<SearchPage, Box<dyn StdError>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?)
}

/// What `FakeSearch::by_query` answers.
struct Routes {
    pages: Vec<(String, SearchPage)>,
    empty: SearchPage,
}

/// Returns `page` on every call, every row signed `SIGSENTINEL-<call number>`, one page only.
pub struct FakeSearch {
    page: SearchPage,
    /// What every call after the first returns, when it should differ.
    later: Option<SearchPage>,
    /// Pages by query, lower-cased; an unlisted query gets `empty`. Set by `by_query`.
    routes: Option<Routes>,
    failing_query: Option<String>,
    calls: AtomicUsize,
    queries: Mutex<Vec<String>>,
}

impl FakeSearch {
    pub fn with_page(mut page: SearchPage) -> Self {
        page.num_pages = 1;
        page.page = 1;
        Self {
            page,
            later: None,
            routes: None,
            failing_query: None,
            calls: AtomicUsize::new(0),
            queries: Mutex::new(Vec::new()),
        }
    }

    /// Each query (compared lower-cased, any page number) gets its page; any other query gets
    /// an empty page (made from the first one, so at least one is needed). Every page is the
    /// only one of its query.
    pub fn by_query(pages: Vec<(&str, SearchPage)>) -> Self {
        Self::by_query_with_failure(pages, None)
    }

    pub fn by_query_with_failure(pages: Vec<(&str, SearchPage)>, failure: Option<&str>) -> Self {
        let pages: Vec<(String, SearchPage)> = pages
            .into_iter()
            .map(|(q, mut p)| {
                p.num_pages = 1;
                p.page = 1;
                (q.to_lowercase(), p)
            })
            .collect();
        let Some((_, first)) = pages.first() else {
            panic!("by_query needs at least one page");
        };
        let mut empty = first.clone();
        empty.rows.clear();
        empty.total = 0;
        empty.returned = 0;
        Self {
            page: empty.clone(),
            later: None,
            routes: Some(Routes { pages, empty }),
            failing_query: failure.map(str::to_lowercase),
            calls: AtomicUsize::new(0),
            queries: Mutex::new(Vec::new()),
        }
    }

    /// Calls after the first return `later` instead.
    pub fn then_returning(mut self, mut later: SearchPage) -> Self {
        later.num_pages = 1;
        later.page = 1;
        self.later = Some(later);
        self
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn queries(&self) -> Vec<String> {
        self.queries.lock().map(|q| q.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl SearchBackend for FakeSearch {
    async fn search(&self, q: &SearchQuery) -> Result<SearchPage> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut queries) = self.queries.lock() {
            queries.push(q.text.clone());
        }
        if self.failing_query.as_deref() == Some(q.text.to_lowercase().as_str()) {
            return Err(Error::EasynewsHttp { status: 503 });
        }
        let mut page = match (&self.routes, &self.later, n) {
            (Some(routes), ..) => {
                let wanted = q.text.to_lowercase();
                routes
                    .pages
                    .iter()
                    .find(|(query, _)| *query == wanted)
                    .map_or(&routes.empty, |(_, page)| page)
                    .clone()
            }
            (None, Some(later), 2..) => later.clone(),
            _ => self.page.clone(),
        };
        for row in &mut page.rows {
            row.sig = Secret::new(format!("SIGSENTINEL-{n}"));
        }
        Ok(page)
    }
}

/// What the fake saw of one fetch.
#[derive(Debug, Clone)]
pub struct Seen {
    pub url: String,
    pub username: String,
    pub expected_size: u64,
    pub dest_dir: PathBuf,
    pub file_name: String,
}

/// Records every request; fails the first fetches with the given errors, then writes a
/// four-byte file and reports one progress event.
pub struct FakeTransport {
    seen: Mutex<Vec<Seen>>,
    failures: Mutex<VecDeque<Error>>,
    /// The `bytes_done` of each progress event (of 1000 bytes); one event of 1000 by default.
    reports: Vec<u64>,
}

impl FakeTransport {
    pub fn failing(errors: Vec<Error>) -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
            failures: Mutex::new(errors.into()),
            reports: vec![1000],
        }
    }

    /// Report these `bytes_done` values (of 1000 bytes) instead of one event of 1000.
    pub fn reporting(mut self, bytes_done: Vec<u64>) -> Self {
        self.reports = bytes_done;
        self
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn fetches(&self) -> usize {
        self.seen().len()
    }
}

#[async_trait]
impl Transport for FakeTransport {
    async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> Result<FetchedFile> {
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(Seen {
                url: req.url.expose().to_owned(),
                username: req.credentials.username.clone(),
                expected_size: req.expected_size,
                dest_dir: req.dest_dir.clone(),
                file_name: req.file_name.clone(),
            });
        }
        let next = self.failures.lock().ok().and_then(|mut f| f.pop_front());
        if let Some(e) = next {
            return Err(e);
        }
        for bytes_done in &self.reports {
            progress(ProgressEvent {
                bytes_done: *bytes_done,
                total: 1000,
                bytes_per_sec: 0.0,
                files: vec![FileProgress {
                    name: req.file_name.clone(),
                    bytes_done: *bytes_done,
                    total: 1000,
                }],
            });
            // Hand control back after each event, so fetches polled together by one task take
            // turns instead of each running to its end.
            tokio::task::yield_now().await;
        }
        std::fs::create_dir_all(&req.dest_dir).map_err(|source| Error::Io {
            path: req.dest_dir.clone(),
            source,
        })?;
        let path = req.dest_dir.join(&req.file_name);
        std::fs::write(&path, b"fake").map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        Ok(FetchedFile { path, bytes: 4 })
    }
}

/// Reads 0 s, then `step` s, then 2 x `step` s, ... one step per `now()`.
pub struct FakeClock {
    readings: AtomicUsize,
    step_secs: u64,
}

impl FakeClock {
    pub fn new(step_secs: u64) -> Self {
        Self {
            readings: AtomicUsize::new(0),
            step_secs,
        }
    }
}

#[async_trait]
impl Clock for FakeClock {
    fn now(&self) -> Duration {
        Duration::from_secs(self.readings.fetch_add(1, Ordering::SeqCst) as u64 * self.step_secs)
    }
    async fn sleep(&self, _d: Duration) {}
}

/// Today is a fixed day.
pub struct FixedCalendar(pub Date);

impl Calendar for FixedCalendar {
    fn today(&self) -> Date {
        self.0
    }
}

/// A metadata provider that knows one show (or none, or fails), and counts its calls.
pub struct FakeMetadata {
    show: Option<(ShowMatch, Vec<Episode>)>,
    fails: bool,
    calls: AtomicUsize,
}

impl FakeMetadata {
    /// `find_show` answers `show`; `episodes` those of the asked season; `seasons` the seasons
    /// of the aired ones.
    pub fn with_show(show: ShowMatch, episodes: Vec<Episode>) -> Self {
        Self {
            show: Some((show, episodes)),
            fails: false,
            calls: AtomicUsize::new(0),
        }
    }

    /// Every call fails.
    pub fn failing() -> Self {
        Self {
            show: None,
            fails: true,
            calls: AtomicUsize::new(0),
        }
    }

    /// `find_show` answers an empty list.
    pub fn no_match() -> Self {
        Self {
            show: None,
            fails: false,
            calls: AtomicUsize::new(0),
        }
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn episodes_of(&self) -> Result<&[Episode]> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fails {
            return Err(Error::Metadata {
                message: "fake metadata is down".to_owned(),
            });
        }
        Ok(self.show.as_ref().map_or(&[], |(_, e)| e.as_slice()))
    }
}

#[async_trait]
impl MetadataProvider for FakeMetadata {
    async fn find_show(&self, _title: &str, _year: Option<u16>) -> Result<Vec<ShowMatch>> {
        self.episodes_of()?;
        Ok(self.show.iter().map(|(s, _)| s.clone()).collect())
    }

    async fn episodes(&self, _show_id: u32, season: u32) -> Result<Vec<Episode>> {
        Ok(self
            .episodes_of()?
            .iter()
            .filter(|e| e.season == season)
            .cloned()
            .collect())
    }

    async fn seasons(&self, _show_id: u32) -> Result<Vec<u32>> {
        let mut seasons: Vec<u32> = self
            .episodes_of()?
            .iter()
            .filter(|e| e.aired)
            .map(|e| e.season)
            .collect();
        seasons.sort_unstable();
        seasons.dedup();
        Ok(seasons)
    }

    async fn latest_aired_season(&self, show_id: u32) -> Result<Option<u32>> {
        Ok(self.seasons(show_id).await?.last().copied())
    }
}
