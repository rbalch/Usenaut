//! Acceptance tests for TL-02's core half: `Session::dropped` and `Session::dropped_reasons`,
//! over the recorded Dune fixture and fakes only. The rig is a trimmed copy of `get_movie.rs`'s,
//! with its own small fakes: `tests/support/mod.rs` would be dead code in all but the files that
//! use every fake in it.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use usenaut_core::config::Config;
use usenaut_core::download::{FetchRequest, FetchedFile, ProgressSink, Transport};
use usenaut_core::easynews::{Clock, SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::{Error as CoreError, Result as CoreResult};
use usenaut_core::get::{Action, Authorisation, Deps, Session, Usenaut};
use usenaut_core::metadata::{Episode, MetadataProvider, ShowMatch};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::secrets::{EasynewsCredentials, Secret, Secrets};

type TestResult = Result<(), Box<dyn Error>>;

/// The recorded Dune search, one page, on every call.
struct FakeSearch(SearchPage);

#[async_trait]
impl SearchBackend for FakeSearch {
    async fn search(&self, _q: &SearchQuery) -> CoreResult<SearchPage> {
        Ok(self.0.clone())
    }
}

/// A transport that is never asked: these tests download nothing.
struct NoTransport;

#[async_trait]
impl Transport for NoTransport {
    async fn fetch(&self, _req: FetchRequest, _progress: ProgressSink) -> CoreResult<FetchedFile> {
        Err(CoreError::Metadata {
            message: "no downloads here".to_owned(),
        })
    }
}

struct StillClock;

#[async_trait]
impl Clock for StillClock {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
    async fn sleep(&self, _d: Duration) {}
}

/// Every lookup fails, so the request is ranked as typed.
struct NoMetadata;

fn down<T>() -> CoreResult<T> {
    Err(CoreError::Metadata {
        message: "fake metadata is down".to_owned(),
    })
}

#[async_trait]
impl MetadataProvider for NoMetadata {
    async fn find_show(&self, _title: &str, _year: Option<u16>) -> CoreResult<Vec<ShowMatch>> {
        down()
    }
    async fn episodes(&self, _show_id: u32, _season: u32) -> CoreResult<Vec<Episode>> {
        down()
    }
    async fn seasons(&self, _show_id: u32) -> CoreResult<Vec<u32>> {
        down()
    }
    async fn latest_aired_season(&self, _show_id: u32) -> CoreResult<Option<u32>> {
        down()
    }
}

fn fixture_page(name: &str) -> Result<SearchPage, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?)
}

/// Rows of the Dune fixture the hard filter drops.
const DROPPED: usize = 43;

async fn dune() -> Result<(Usenaut, Session, tempfile::TempDir), Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\nmovies = \"{}/movies\"\n",
        tmp.path().display()
    ))?;
    let secrets = Secrets {
        easynews: EasynewsCredentials {
            username: "tester".to_owned(),
            password: Secret::new("pw-SENTINEL"),
        },
        tmdb_api_key: None,
        indexer_api_key: None,
    };
    let app = Usenaut::new(
        config,
        secrets,
        VideoPrefs::defaults()?,
        Deps {
            search: Arc::new(FakeSearch(fixture_page("movie-dune-part-two.json")?)),
            transport: Arc::new(NoTransport),
            clock: Arc::new(StillClock),
            home: tmp.path().join("home"),
            llm: None,
            metadata: Arc::new(NoMetadata),
        },
    );
    let session = app
        .start_get("dune part two", Authorisation::Asked, Arc::new(|_| {}))
        .await?
        .into_session()?;
    Ok((app, session, tmp))
}

fn names(session: &Session) -> Vec<String> {
    session
        .dropped()
        .iter()
        .map(|d| d.candidate.row.name.clone())
        .collect()
}

#[tokio::test]
async fn dropped_holds_the_43_rows_the_filter_threw_away() -> TestResult {
    let (_app, s, _tmp) = dune().await?;
    assert_eq!(s.dropped().len(), DROPPED);
    assert!(s.dropped().iter().all(|d| !d.reasons.is_empty()));
    Ok(())
}

#[tokio::test]
async fn a_row_with_two_reasons_counts_under_both() -> TestResult {
    let (_app, s, _tmp) = dune().await?;
    let two = s
        .dropped()
        .iter()
        .filter(|d| {
            d.reasons.iter().any(|r| r == "sample")
                && d.reasons.iter().any(|r| r == "no English audio")
        })
        .count();
    assert!(two > 0, "the fixture has samples in other languages");
    let counts: BTreeMap<String, usize> = s.dropped_reasons().into_iter().collect();
    let by_hand = |reason: &str| {
        s.dropped()
            .iter()
            .filter(|d| d.reasons.iter().any(|r| r == reason))
            .count()
    };
    assert_eq!(counts.get("sample"), Some(&by_hand("sample")));
    assert_eq!(
        counts.get("no English audio"),
        Some(&by_hand("no English audio"))
    );
    let total: usize = counts.values().sum();
    assert!(total > DROPPED, "{total} counts for {DROPPED} rows");
    assert_eq!(
        total,
        s.dropped().iter().map(|d| d.reasons.len()).sum::<usize>()
    );
    Ok(())
}

#[tokio::test]
async fn reasons_are_ordered_by_count_then_by_name() -> TestResult {
    let (_app, s, _tmp) = dune().await?;
    let reasons = s.dropped_reasons();
    assert!(reasons.len() >= 4, "{reasons:?}");
    for pair in reasons.windows(2) {
        let ((a, n), (b, m)) = (&pair[0], &pair[1]);
        assert!(n > m || (n == m && a < b), "{reasons:?}");
    }
    let counts = |r: &[(String, usize)]| {
        r.iter()
            .map(|(name, n)| format!("{name} {n}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        counts(&reasons),
        [
            "sample 41",
            "no English audio 10",
            "title mismatch 6",
            "blocked source ts 1"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn reasons_with_equal_counts_are_ordered_by_name() -> TestResult {
    let (app, mut s, _tmp) = dune().await?;
    app.act(
        &mut s,
        Action::Refine("no 720p".to_owned()),
        Arc::new(|_| {}),
    )
    .await?;
    let reasons = s.dropped_reasons();
    // `excluded by request` and `no English audio` both count 10: the name decides.
    assert_eq!(reasons[1], ("excluded by request".to_owned(), 10));
    assert_eq!(reasons[2], ("no English audio".to_owned(), 10));
    Ok(())
}

#[tokio::test]
async fn dropped_is_the_whole_ranking_and_more_does_not_change_it() -> TestResult {
    let (app, mut s, _tmp) = dune().await?;
    let before = names(&s);
    let reasons = s.dropped_reasons();
    app.act(&mut s, Action::More, Arc::new(|_| {})).await?;
    assert_eq!(names(&s), before);
    assert_eq!(s.dropped_reasons(), reasons);
    Ok(())
}

#[tokio::test]
async fn a_refine_that_excludes_rows_keeps_them_dropped_as_excluded_by_request() -> TestResult {
    let (app, mut s, _tmp) = dune().await?;
    assert!(
        s.dropped()
            .iter()
            .all(|d| !d.reasons.iter().any(|r| r == "excluded by request"))
    );
    app.act(
        &mut s,
        Action::Refine("no 2160p".to_owned()),
        Arc::new(|_| {}),
    )
    .await?;
    let excluded: Vec<&str> = s
        .dropped()
        .iter()
        .filter(|d| d.reasons.iter().any(|r| r == "excluded by request"))
        .map(|d| d.candidate.row.name.as_str())
        .collect();
    assert!(
        excluded.iter().any(|n| n.contains("Kebab")),
        "the 2160p Kebab row: {excluded:?}"
    );
    assert!(s.dropped().len() > DROPPED);
    assert!(
        s.dropped_reasons()
            .iter()
            .any(|(r, n)| r == "excluded by request" && *n == excluded.len())
    );
    Ok(())
}
