//! Acceptance tests for G-04, the use case: `start_get` and `act` for a movie, over fakes only.
//! Nothing here touches the network or the clock.

mod support;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use support::{FakeClock, FakeSearch, FakeTransport, fixture_page};
use usenaut_core::config::Config;
use usenaut_core::download::{ProgressEvent, ProgressSink};
use usenaut_core::easynews::SearchPage;
use usenaut_core::error::Error as CoreError;
use usenaut_core::get::{Action, Authorisation, Deps, Session, State, Usenaut};
use usenaut_core::history::{DownloadRecord, History, MediaKind, PickedBy};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::secrets::{EasynewsCredentials, Secret, Secrets};

type TestResult = Result<(), Box<dyn Error>>;

const KEBAB: &str = "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab";
const KEBAB_SIZE: u64 = 24_700_140_865;

struct Rig {
    app: Usenaut,
    search: Arc<FakeSearch>,
    transport: Arc<FakeTransport>,
    tmp: tempfile::TempDir,
}

impl Rig {
    fn movies(&self) -> PathBuf {
        self.tmp.path().join("movies")
    }

    fn kebab_path(&self) -> PathBuf {
        self.movies()
            .join("Dune Part Two (2024)")
            .join("Dune Part Two (2024).mkv")
    }
}

fn noop() -> ProgressSink {
    Arc::new(|_| {})
}

fn dune_page() -> Result<SearchPage, Box<dyn Error>> {
    fixture_page("movie-dune-part-two.json")
}

/// `extra` is appended to a config that already sets `downloads.movies` under the temp dir.
fn rig_with(
    extra: &str,
    page: SearchPage,
    failures: Vec<CoreError>,
) -> Result<Rig, Box<dyn Error>> {
    rig_clocked(extra, page, failures, 1)
}

/// As `rig_with`, with a clock that ticks `step_secs` per reading.
fn rig_clocked(
    extra: &str,
    page: SearchPage,
    failures: Vec<CoreError>,
    step_secs: u64,
) -> Result<Rig, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\nmovies = \"{}/movies\"\n{extra}",
        tmp.path().display()
    ))?;
    let secrets = Secrets {
        easynews: EasynewsCredentials {
            username: "tester".to_owned(),
            password: Secret::new("pw-SENTINEL"),
        },
        tmdb_api_key: None,
    };
    let search = Arc::new(FakeSearch::with_page(page));
    let transport = Arc::new(FakeTransport::failing(failures));
    let app = Usenaut::new(
        config,
        secrets,
        VideoPrefs::defaults()?,
        Deps {
            search: search.clone(),
            transport: transport.clone(),
            clock: Arc::new(FakeClock::new(step_secs)),
            home: tmp.path().join("home"),
        },
    );
    Ok(Rig {
        app,
        search,
        transport,
        tmp,
    })
}

fn rig(extra: &str) -> Result<Rig, Box<dyn Error>> {
    rig_with(extra, dune_page()?, Vec::new())
}

fn names(session: &Session) -> Vec<&str> {
    session
        .shortlist
        .iter()
        .map(|s| s.candidate.row.name.as_str())
        .collect()
}

fn done_path(session: &Session) -> Result<&Path, Box<dyn Error>> {
    match &session.state {
        State::Done(p) => Ok(p),
        other => Err(format!("expected Done, got {other:?}").into()),
    }
}

#[tokio::test]
async fn start_get_preselects_the_kebab_row_and_searches_the_text_unchanged() -> TestResult {
    let r = rig("")?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert_eq!(names(&s).first(), Some(&KEBAB));
    assert_eq!(s.shortlist.len(), 3, "Dune has three survivors");
    assert_eq!(s.preselected, Some(0));
    assert!(s.banners.is_empty());
    assert_eq!(s.state, State::Choosing);
    assert_eq!(r.search.queries(), vec!["dune part two".to_owned()]);
    assert_eq!(r.transport.fetches(), 0);
    Ok(())
}

#[tokio::test]
async fn nothing_is_preselected_without_a_clear_winner() -> TestResult {
    let r = rig("[behaviour]\nclear_winner_margin = 1000000.0\n")?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert_eq!(s.preselected, None);
    assert_eq!(s.shortlist.len(), 3);
    Ok(())
}

#[tokio::test]
async fn pick_writes_the_plex_path_through_the_transport() -> TestResult {
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(r.kebab_path()));
    assert!(r.kebab_path().is_file());

    let seen = r.transport.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].dest_dir, r.movies().join("Dune Part Two (2024)"));
    assert_eq!(seen[0].file_name, "Dune Part Two (2024).mkv");
    assert_eq!(seen[0].expected_size, KEBAB_SIZE);
    assert_eq!(seen[0].username, "tester");
    assert!(
        seen[0]
            .url
            .starts_with("https://members.easynews.com/dl/auto/443/"),
        "the download URL is built from the page's downURL, farm and port"
    );
    assert!(seen[0].url.contains("SIGSENTINEL-1"));
    Ok(())
}

#[tokio::test]
async fn on_clear_winner_ask_never_fetches_before_pick_whoever_authorised() -> TestResult {
    for auth in [Authorisation::Asked, Authorisation::PreAuthorised] {
        let r = rig("[behaviour]\non_clear_winner = \"ask\"\n")?;
        let mut s = r.app.start_get("dune part two", auth, noop()).await?;
        assert_eq!(s.state, State::Choosing, "{auth:?}");
        assert_eq!(r.transport.fetches(), 0, "{auth:?}");
        r.app.act(&mut s, Action::Pick(0), noop()).await?;
        assert_eq!(r.transport.fetches(), 1, "{auth:?}");
    }
    Ok(())
}

#[tokio::test]
async fn auto_with_a_clear_winner_fetches_only_when_pre_authorised() -> TestResult {
    let r = rig("[behaviour]\non_clear_winner = \"auto\"\n")?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::PreAuthorised, noop())
        .await?;
    assert_eq!(done_path(&s)?, r.kebab_path());
    assert_eq!(r.transport.fetches(), 1);

    let r = rig("[behaviour]\non_clear_winner = \"auto\"\n")?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert_eq!(s.state, State::Choosing);
    assert_eq!(r.transport.fetches(), 0);
    Ok(())
}

#[tokio::test]
async fn auto_without_a_clear_winner_never_fetches() -> TestResult {
    for auth in [Authorisation::Asked, Authorisation::PreAuthorised] {
        let r = rig("[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 1000000.0\n")?;
        let s = r.app.start_get("dune part two", auth, noop()).await?;
        assert_eq!(s.state, State::Choosing, "{auth:?}");
        assert_eq!(r.transport.fetches(), 0, "{auth:?}");
    }
    Ok(())
}

#[tokio::test]
async fn an_automatic_fetch_that_fails_is_an_error_from_start_get() -> TestResult {
    let r = rig_with(
        "[behaviour]\non_clear_winner = \"auto\"\n",
        dune_page()?,
        vec![CoreError::SizeMismatch {
            expected: 2,
            actual: 1,
        }],
    )?;
    let res = r
        .app
        .start_get("dune part two", Authorisation::PreAuthorised, noop())
        .await;
    assert!(matches!(
        res,
        Err(CoreError::SizeMismatch {
            expected: 2,
            actual: 1
        })
    ));
    Ok(())
}

#[tokio::test]
async fn skip_ends_skipped_and_later_actions_do_nothing() -> TestResult {
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Skip, noop()).await?;
    assert_eq!(s.state, State::Skipped);
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Skipped);
    assert_eq!(r.transport.fetches(), 0);
    Ok(())
}

#[tokio::test]
async fn a_finished_session_is_never_fetched_twice() -> TestResult {
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    r.app.act(&mut s, Action::Pick(1), noop()).await?;
    assert_eq!(r.transport.fetches(), 1);
    assert_eq!(done_path(&s)?, r.kebab_path());
    Ok(())
}

#[tokio::test]
async fn more_shows_the_next_candidates_and_picks_are_relative_to_the_page() -> TestResult {
    let r = rig("[behaviour]\nmax_choices = 2\n")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let first: Vec<String> = names(&s).iter().map(|n| (*n).to_owned()).collect();
    assert_eq!(first.len(), 2);
    assert_eq!(s.preselected, Some(0));

    r.app.act(&mut s, Action::More, noop()).await?;
    assert_eq!(s.shortlist.len(), 1);
    assert!(!first.iter().any(|n| n == names(&s)[0]));
    assert_eq!(s.preselected, None, "only the first page preselects");
    assert_eq!(s.state, State::Choosing);

    // Past the last page there is nothing more: the page stays as it is.
    let third = s.shortlist[0].candidate.row.hash.clone();
    r.app.act(&mut s, Action::More, noop()).await?;
    assert_eq!(s.shortlist.len(), 1);
    assert_eq!(s.shortlist[0].candidate.row.hash, third);

    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(
        r.transport.seen()[0].expected_size,
        s.shortlist[0].candidate.row.raw_size
    );
    assert_ne!(r.transport.seen()[0].expected_size, KEBAB_SIZE);
    Ok(())
}

#[tokio::test]
async fn explain_gives_the_breakdown_and_the_three_nearest_dropped_rows() -> TestResult {
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert!(s.explanation.is_none());
    r.app.act(&mut s, Action::Explain(0), noop()).await?;
    let lines = s.explanation.clone().ok_or("no explanation")?;
    let total = format!("= {} total", s.shortlist[0].score);
    let at = lines
        .iter()
        .position(|l| l.contains(&total))
        .ok_or("no total line")?;
    for part in &s.shortlist[0].parts {
        assert!(
            lines
                .iter()
                .any(|l| l.contains(&part.component.to_string())),
            "missing component {}",
            part.component
        );
    }
    let after = &lines[at + 1..];
    assert_eq!(after[0], "nearest dropped:");
    assert_eq!(after.len(), 4, "three dropped rows follow the heading");
    assert!(
        after[1..]
            .iter()
            .all(|l| l.contains('[') && l.contains(']'))
    );
    assert_eq!(s.state, State::Choosing);
    assert_eq!(r.transport.fetches(), 0);

    let out_of_range = r.app.act(&mut s, Action::Explain(3), noop()).await;
    assert!(matches!(
        out_of_range,
        Err(CoreError::NoSuchChoice { number: 4 })
    ));
    let out_of_range = r.app.act(&mut s, Action::Pick(3), noop()).await;
    assert!(matches!(
        out_of_range,
        Err(CoreError::NoSuchChoice { number: 4 })
    ));
    assert_eq!(s.state, State::Choosing);
    assert_eq!(r.transport.fetches(), 0);
    Ok(())
}

#[tokio::test]
async fn a_stale_sig_re_searches_once_and_retries_with_the_fresh_one() -> TestResult {
    let r = rig_with("", dune_page()?, vec![CoreError::AuthOrStaleSig])?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(done_path(&s)?, r.kebab_path());
    assert_eq!(
        r.search.queries(),
        vec!["dune part two".to_owned(), "dune part two".to_owned()]
    );
    let seen = r.transport.seen();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].url.contains("SIGSENTINEL-1"));
    assert!(seen[1].url.contains("SIGSENTINEL-2"));
    assert!(!seen[1].url.contains("SIGSENTINEL-1"));
    let hash = &s.shortlist[0].candidate.row.hash;
    assert!(seen[1].url.contains(&format!("{hash}.mkv")));
    assert_eq!(seen[1].expected_size, KEBAB_SIZE);
    Ok(())
}

#[tokio::test]
async fn two_refusals_are_auth_expired_without_the_sig_in_the_text() -> TestResult {
    let r = rig_with(
        "",
        dune_page()?,
        vec![CoreError::AuthOrStaleSig, CoreError::AuthOrStaleSig],
    )?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let err = r
        .app
        .act(&mut s, Action::Pick(0), noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(matches!(err, CoreError::AuthExpired), "{err:?}");
    let text = err.to_string();
    assert!(text.contains("secrets.toml") && text.contains("usenaut doctor"));
    assert!(text.contains("rejected or has expired"));
    for shown in [text, format!("{err:?}"), format!("{:?}", s.state)] {
        assert!(!shown.contains("SIGSENTINEL"), "{shown}");
    }
    assert_eq!(s.state, State::Failed(err.to_string()));
    assert_eq!(r.search.calls(), 2, "one search, one re-search");
    assert_eq!(r.transport.fetches(), 2, "one fetch, one retry");
    Ok(())
}

#[tokio::test]
async fn other_failures_are_not_retried() -> TestResult {
    let r = rig_with(
        "",
        dune_page()?,
        vec![CoreError::SizeMismatch {
            expected: 5,
            actual: 4,
        }],
    )?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let err = r.app.act(&mut s, Action::Pick(0), noop()).await.err();
    assert!(matches!(
        err,
        Some(CoreError::SizeMismatch {
            expected: 5,
            actual: 4
        })
    ));
    assert_eq!(r.search.calls(), 1);
    assert_eq!(r.transport.fetches(), 1);
    assert!(matches!(s.state, State::Failed(_)));
    Ok(())
}

#[tokio::test]
async fn an_existing_target_is_never_overwritten() -> TestResult {
    let r = rig("")?;
    let dir = r.movies().join("Dune Part Two (2024)");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("Dune Part Two (2024).mkv"), "original")?;

    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(done_path(&s)?, dir.join("Dune Part Two (2024) (2).mkv"));
    assert_eq!(
        std::fs::read_to_string(dir.join("Dune Part Two (2024).mkv"))?,
        "original"
    );
    assert_eq!(
        r.transport.seen()[0].file_name,
        "Dune Part Two (2024) (2).mkv"
    );

    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(done_path(&s)?, dir.join("Dune Part Two (2024) (3).mkv"));
    Ok(())
}

#[tokio::test]
async fn tv_requests_are_not_supported_yet_and_search_nothing() -> TestResult {
    let r = rig("")?;
    for text in ["babylon 5 s03e01", "babylon 5 s03", "babylon 5 s03e01-e03"] {
        let err = r
            .app
            .start_get(text, Authorisation::Asked, noop())
            .await
            .err()
            .ok_or("expected an error")?;
        assert!(matches!(err, CoreError::Unsupported { .. }), "{text}");
        assert!(err.to_string().contains("TV is not supported yet"));
    }
    assert_eq!(r.search.calls(), 0);
    Ok(())
}

#[tokio::test]
async fn the_year_is_the_requests_else_the_most_common_among_all_returned_rows() -> TestResult {
    // Only samples carry 2024 in the fixture, and one survivor says 2025: the common year
    // comes from rows the filter dropped.
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two 2025", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(
        done_path(&s)?,
        r.movies()
            .join("Dune Part Two (2025)")
            .join("Dune Part Two (2025).mkv")
    );
    Ok(())
}

#[tokio::test]
async fn with_no_year_anywhere_the_template_drops_it() -> TestResult {
    let mut page = dune_page()?;
    page.rows.retain(|r| r.name == KEBAB);
    assert_eq!(page.rows.len(), 1);
    let r = rig_with("", page, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(
        done_path(&s)?,
        r.movies().join("Dune Part Two").join("Dune Part Two.mkv")
    );
    Ok(())
}

#[tokio::test]
async fn names_are_sanitised_and_the_download_directory_is_tilde_expanded() -> TestResult {
    for (text, dir_name) in [
        ("dune: part two 2024", "Dune - Part Two (2024)"),
        ("dune part/two 2024", "Dune Parttwo (2024)"),
    ] {
        let mut page = dune_page()?;
        // Names match the title whatever the punctuation, so the rows still rank.
        page.rows.retain(|r| r.name == KEBAB);
        let r = rig_with("", page, Vec::new())?;
        let mut s = r.app.start_get(text, Authorisation::Asked, noop()).await?;
        r.app.act(&mut s, Action::Pick(0), noop()).await?;
        let path = done_path(&s)?.to_path_buf();
        let rel = path.strip_prefix(r.movies())?;
        assert_eq!(rel.components().count(), 2, "{rel:?}");
        assert_eq!(rel.parent(), Some(Path::new(dir_name)), "{text}");
        assert_eq!(
            rel.file_name().and_then(|n| n.to_str()),
            Some(format!("{dir_name}.mkv").as_str())
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_leading_tilde_in_the_movies_directory_is_the_home_directory() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str("[downloads]\nmovies = \"~/Films\"\n")?;
    let secrets = Secrets {
        easynews: EasynewsCredentials {
            username: "tester".to_owned(),
            password: Secret::new("pw-SENTINEL"),
        },
        tmdb_api_key: None,
    };
    let transport = Arc::new(FakeTransport::failing(Vec::new()));
    let app = Usenaut::new(
        config,
        secrets,
        VideoPrefs::defaults()?,
        Deps {
            search: Arc::new(FakeSearch::with_page(dune_page()?)),
            transport: transport.clone(),
            clock: Arc::new(FakeClock::new(1)),
            home: tmp.path().to_path_buf(),
        },
    );
    let mut s = app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(
        transport.seen()[0].dest_dir,
        tmp.path().join("Films").join("Dune Part Two (2024)")
    );
    Ok(())
}

#[tokio::test]
async fn progress_rate_comes_from_the_injected_clock() -> TestResult {
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let events: Arc<Mutex<Vec<ProgressEvent>>> = Arc::default();
    let sink: ProgressSink = {
        let events = events.clone();
        Arc::new(move |e| {
            if let Ok(mut v) = events.lock() {
                v.push(e);
            }
        })
    };
    r.app.act(&mut s, Action::Pick(0), sink).await?;
    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    // The fake transport reports 1000 of 1000 bytes; the fake clock ticks a second per
    // reading, so the first reading starts the fetch and the next one stamps the event.
    assert_eq!(
        got,
        vec![ProgressEvent {
            bytes_done: 1000,
            total: 1000,
            bytes_per_sec: 1000.0
        }]
    );
    Ok(())
}

/// The rates the use case reports for the fake transport's one 1000-of-1000-bytes event,
/// with a clock ticking `step_secs` per reading.
async fn rates_with_clock_step(step_secs: u64) -> Result<Vec<f64>, Box<dyn Error>> {
    let r = rig_clocked("", dune_page()?, Vec::new(), step_secs)?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let events: Arc<Mutex<Vec<ProgressEvent>>> = Arc::default();
    let sink: ProgressSink = {
        let events = events.clone();
        Arc::new(move |e| {
            if let Ok(mut v) = events.lock() {
                v.push(e);
            }
        })
    };
    r.app.act(&mut s, Action::Pick(0), sink).await?;
    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    Ok(got.iter().map(|e| e.bytes_per_sec).collect())
}

#[tokio::test]
async fn the_rate_is_bytes_over_the_clocks_elapsed_time_and_zero_when_none_passed() -> TestResult {
    assert_eq!(rates_with_clock_step(4).await?, vec![250.0]);
    assert_eq!(rates_with_clock_step(0).await?, vec![0.0]);
    Ok(())
}

/// The rates reported for a fake transport that reports `bytes_done` (of 1000), with a clock
/// ticking one second per reading: the fetch begins at reading 0, event `i` is stamped `i + 1`.
async fn rates_for_reports(bytes_done: Vec<u64>) -> Result<Vec<f64>, Box<dyn Error>> {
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
    };
    let app = Usenaut::new(
        config,
        secrets,
        VideoPrefs::defaults()?,
        Deps {
            search: Arc::new(FakeSearch::with_page(dune_page()?)),
            transport: Arc::new(FakeTransport::failing(Vec::new()).reporting(bytes_done)),
            clock: Arc::new(FakeClock::new(1)),
            home: tmp.path().join("home"),
        },
    );
    let mut s = app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let events: Arc<Mutex<Vec<ProgressEvent>>> = Arc::default();
    let sink: ProgressSink = {
        let events = events.clone();
        Arc::new(move |e| {
            if let Ok(mut v) = events.lock() {
                v.push(e);
            }
        })
    };
    app.act(&mut s, Action::Pick(0), sink).await?;
    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    Ok(got.iter().map(|e| e.bytes_per_sec).collect())
}

#[tokio::test]
async fn bytes_already_on_disk_when_a_fetch_resumes_are_not_counted_in_its_rate() -> TestResult {
    // First event at 0: a fresh fetch, so all bytes count. Events are stamped 1 s and 2 s.
    assert_eq!(rates_for_reports(vec![0, 1000]).await?, vec![0.0, 500.0]);
    // First event part way in: those 250 bytes were there already, 750 came in 2 s.
    assert_eq!(rates_for_reports(vec![250, 1000]).await?, vec![0.0, 375.0]);
    // A first event that is the whole file fetched nothing new in the baseline's sense.
    assert_eq!(rates_for_reports(vec![1000]).await?, vec![1000.0]);
    Ok(())
}

#[tokio::test]
async fn more_with_exactly_one_page_of_candidates_has_nothing_more() -> TestResult {
    let r = rig("[behaviour]\nmax_choices = 3\n")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert_eq!(s.shortlist.len(), 3);
    r.app.act(&mut s, Action::More, noop()).await?;
    assert_eq!(s.shortlist.len(), 3, "an empty page is not a next page");
    assert_eq!(s.preselected, Some(0));
    Ok(())
}

#[tokio::test]
async fn no_results_and_no_candidates_end_failed_with_a_reason() -> TestResult {
    let r = rig_with("", fixture_page("search-empty.json")?, Vec::new())?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::PreAuthorised, noop())
        .await?;
    assert_eq!(s.state, State::Failed("no results".to_owned()));
    assert!(s.shortlist.is_empty());
    assert_eq!(s.preselected, None);

    let r = rig("[behaviour]\non_clear_winner = \"auto\"\n")?;
    let s = r
        .app
        .start_get("zzz qqq", Authorisation::PreAuthorised, noop())
        .await?;
    assert_eq!(
        s.state,
        State::Failed("no candidates passed the filter".to_owned())
    );
    assert_eq!(r.transport.fetches(), 0);
    Ok(())
}

#[tokio::test]
async fn a_refusal_when_the_fresh_search_no_longer_lists_the_release_is_release_gone() -> TestResult
{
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
    };
    let search = Arc::new(
        FakeSearch::with_page(dune_page()?).then_returning(fixture_page("search-empty.json")?),
    );
    let transport = Arc::new(FakeTransport::failing(vec![CoreError::AuthOrStaleSig]));
    let app = Usenaut::new(
        config,
        secrets,
        VideoPrefs::defaults()?,
        Deps {
            search: search.clone(),
            transport: transport.clone(),
            clock: Arc::new(FakeClock::new(1)),
            home: tmp.path().to_path_buf(),
        },
    );
    let mut s = app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let err = app
        .act(&mut s, Action::Pick(0), noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(matches!(err, CoreError::ReleaseGone), "{err:?}");
    assert_eq!(
        err.to_string(),
        "the release is no longer listed on Easynews"
    );
    assert_eq!(search.calls(), 2);
    assert_eq!(transport.fetches(), 1, "nothing to retry with");
    assert_eq!(s.state, State::Failed(err.to_string()));
    Ok(())
}

// ---- G-06: history ----

/// `rig_with`, with a history on a temp database; returns the rig and the database's path.
fn hist_rig(
    extra: &str,
    page: SearchPage,
    failures: Vec<CoreError>,
) -> Result<(Rig, PathBuf), Box<dyn Error>> {
    let mut r = rig_with(extra, page, failures)?;
    let db = r.tmp.path().join("history.sqlite");
    r.app = r.app.with_history(History::open(&db)?);
    Ok((r, db))
}

/// Seed `db` with an earlier download of Dune Part Two (2024).
fn seed_dune(db: &Path) -> TestResult {
    History::open(db)?.record_download(&DownloadRecord {
        at: "2026-11-01 20:15".to_owned(),
        choice: None,
        kind: MediaKind::Movie,
        title: "Dune Part Two".to_owned(),
        year: Some(2024),
        season: None,
        episode: None,
        path: PathBuf::from("/old/Dune Part Two (2024).mkv"),
        size: 1,
        release: "Dune.Part.Two.old.mkv".to_owned(),
        group: None,
        score: 1,
        breakdown: Vec::new(),
    })?;
    Ok(())
}

fn count(db: &Path, table: &str) -> Result<i64, Box<dyn Error>> {
    let conn = rusqlite::Connection::open(db)?;
    Ok(conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
}

/// The one value `sql` selects from the database at `db`.
fn cell<T: rusqlite::types::FromSql>(db: &Path, sql: &str) -> Result<T, Box<dyn Error>> {
    let conn = rusqlite::Connection::open(db)?;
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
}

/// The shortlist on show as the names and scores history records.
fn on_show(s: &Session) -> Vec<(String, i32)> {
    s.shortlist
        .iter()
        .map(|c| (c.candidate.row.name.clone(), c.score))
        .collect()
}

#[tokio::test]
async fn a_history_hit_sets_previous_and_a_pick_waits_for_the_confirmation() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    seed_dune(&db)?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let previous = s.previous.clone().ok_or("no previous")?;
    assert_eq!(
        previous.path,
        PathBuf::from("/old/Dune Part Two (2024).mkv")
    );
    assert_eq!(previous.release, "Dune.Part.Two.old.mkv");
    assert_eq!(previous.at, "2026-11-01 20:15");
    assert_eq!(s.history_warning, None);

    for action in [Action::Pick(0), Action::PickVia(0, PickedBy::Typed)] {
        r.app.act(&mut s, action, noop()).await?;
        assert_eq!(s.state, State::Choosing);
        assert_eq!(r.transport.fetches(), 0);
    }
    r.app.act(&mut s, Action::ConfirmRedownload, noop()).await?;
    assert_eq!(s.state, State::Choosing, "confirming is not picking");
    assert_eq!(r.transport.fetches(), 0);
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(r.kebab_path()));
    assert_eq!(r.transport.fetches(), 1);
    Ok(())
}

#[tokio::test]
async fn a_hit_is_found_by_the_derived_title_and_year_not_the_request_text() -> TestResult {
    // Seeded as "Dune Part Two" 2024; asked for in capitals, with the year of the request.
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    seed_dune(&db)?;
    let s = r
        .app
        .start_get("DUNE PART TWO 2024", Authorisation::Asked, noop())
        .await?;
    assert!(s.previous.is_some());

    // A different year is a different film.
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    seed_dune(&db)?;
    let s = r
        .app
        .start_get("dune part two 2023", Authorisation::Asked, noop())
        .await?;
    assert!(s.previous.is_none());
    Ok(())
}

#[tokio::test]
async fn a_hit_never_fetches_at_once_even_when_pre_authorised_auto_and_clear() -> TestResult {
    let (r, db) = hist_rig(
        "[behaviour]\non_clear_winner = \"auto\"\n",
        dune_page()?,
        Vec::new(),
    )?;
    seed_dune(&db)?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::PreAuthorised, noop())
        .await?;
    assert_eq!(s.state, State::Choosing);
    assert!(s.previous.is_some());
    assert_eq!(r.transport.fetches(), 0);
    assert_eq!(count(&db, "choices")?, 0);
    Ok(())
}

#[tokio::test]
async fn without_a_hit_or_without_history_nothing_changes() -> TestResult {
    // History attached, nothing recorded earlier: no previous, and a pick fetches at once.
    let (r, _db) = hist_rig("", dune_page()?, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert!(s.previous.is_none());
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(r.transport.fetches(), 1);

    // No history at all behaves as before.
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert!(s.previous.is_none() && s.history_warning.is_none());
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(r.transport.fetches(), 1);
    assert!(s.history_warning.is_none());
    Ok(())
}

#[tokio::test]
async fn a_completed_pick_writes_one_choice_and_one_download_linked_to_it() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert_eq!(
        count(&db, "choices")?,
        0,
        "nothing is recorded before a pick"
    );
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(count(&db, "choices")?, 1);
    assert_eq!(count(&db, "downloads")?, 1);
    assert_eq!(s.history_warning, None);

    let h = History::open(&db)?;
    let e = h.explain(&r.kebab_path())?.ok_or("no explanation")?;
    assert_eq!(
        e.request.as_deref(),
        Some("dune part two"),
        "linked to its choice"
    );
    assert_eq!(e.overrode, Some(false));
    assert_eq!(
        e.release,
        format!("{KEBAB}.mkv"),
        "the full file name, extension included"
    );
    let prev = h
        .previous_download(MediaKind::Movie, "dune part two", Some(2024), None, None)?
        .ok_or("not found by title and year")?;
    assert_eq!(prev.path, r.kebab_path());

    let get = |column: &str| format!("SELECT {column} FROM downloads");
    assert_eq!(cell::<String>(&db, &get("kind"))?.to_lowercase(), "movie");
    assert_eq!(cell::<String>(&db, &get("title"))?, "Dune Part Two");
    assert_eq!(cell::<Option<i64>>(&db, &get("year"))?, Some(2024));
    assert_eq!(
        cell::<i64>(&db, &get("size"))?,
        4,
        "the fetched file's byte count, not the search row's size"
    );
    assert_eq!(
        cell::<Option<String>>(&db, &get("grp"))?.as_deref(),
        Some("kebab")
    );
    assert_eq!(cell::<Option<i64>>(&db, &get("season"))?, None);
    assert_eq!(cell::<Option<i64>>(&db, &get("episode"))?, None);
    assert_eq!(
        cell::<i64>(&db, &get("score"))?,
        i64::from(s.shortlist[0].score)
    );
    Ok(())
}

#[tokio::test]
async fn the_recorded_breakdown_is_the_score_parts_and_total_and_nothing_else() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Explain(0), noop()).await?;
    let lines = s.explanation.clone().ok_or("no explanation")?;
    let total = format!("= {} total", s.shortlist[0].score);
    let at = lines
        .iter()
        .position(|l| *l == total)
        .ok_or("no total line")?;
    let expected: Vec<String> = lines[..=at].to_vec();

    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    let e = History::open(&db)?
        .explain(&r.kebab_path())?
        .ok_or("no explanation")?;
    assert_eq!(e.breakdown, expected);
    let joined = e.breakdown.join("\n");
    assert!(!joined.contains("nearest dropped"), "{joined}");
    for other in names(&s) {
        assert!(!joined.contains(other), "{other} is in {joined}");
    }
    Ok(())
}

/// The Dune page with a fourth survivor, so two pages of two exist.
fn four_survivors_page() -> Result<SearchPage, Box<dyn Error>> {
    let mut page = dune_page()?;
    let mut extra = page
        .rows
        .iter()
        .find(|row| row.name.starts_with("Dune.Part.Two.English.HDTS"))
        .ok_or("no template row")?
        .clone();
    extra.name = "Dune.Part.Two.2024.1080p.WEB-DL.H.264-Fourth".to_owned();
    extra.hash = "fourthfourthfourthfourthfourthfo".to_owned();
    page.rows.push(extra);
    Ok(page)
}

#[tokio::test]
async fn a_pick_on_the_second_page_records_its_absolute_rank_and_every_page_shown() -> TestResult {
    let (r, db) = hist_rig(
        "[behaviour]\nmax_choices = 2\n",
        four_survivors_page()?,
        Vec::new(),
    )?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    let first_page = on_show(&s);
    assert_eq!(first_page.len(), 2);
    r.app.act(&mut s, Action::More, noop()).await?;
    let second_page = on_show(&s);
    assert_eq!(second_page.len(), 2, "the page has four survivors");
    r.app.act(&mut s, Action::Pick(1), noop()).await?;
    assert!(matches!(s.state, State::Done(_)));

    let overrides = History::open(&db)?.recent_overrides(5)?;
    assert_eq!(overrides.len(), 1);
    let c = &overrides[0];
    assert_eq!(c.picked_rank, 3);
    assert!(c.overrode);
    assert_eq!(c.picked_by, PickedBy::Typed);
    let both: Vec<(String, i32)> = first_page.iter().chain(&second_page).cloned().collect();
    let shown: Vec<(String, i32)> = c.shown.iter().map(|r| (r.name.clone(), r.score)).collect();
    assert_eq!(shown, both, "both pages, in rank order");
    assert_eq!(
        (c.top.name.as_str(), c.top.score),
        (first_page[0].0.as_str(), first_page[0].1)
    );
    assert_eq!(c.margin, Some(first_page[0].1 - first_page[1].1));
    assert_eq!(c.request, "dune part two");
    assert_eq!(c.authorisation, Authorisation::Asked);
    // The file that was fetched is the one picked, not the top.
    assert_eq!(
        r.transport.seen()[0].expected_size,
        s.shortlist[1].candidate.row.raw_size
    );
    Ok(())
}

#[tokio::test]
async fn pick_via_records_how_the_pick_was_made() -> TestResult {
    for by in [
        PickedBy::PickFlag,
        PickedBy::EnterOnPreselected,
        PickedBy::Typed,
    ] {
        let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
        let mut s = r
            .app
            .start_get("dune part two", Authorisation::Asked, noop())
            .await?;
        r.app.act(&mut s, Action::PickVia(1, by), noop()).await?;
        assert!(matches!(s.state, State::Done(_)), "{by:?}");
        let got = History::open(&db)?.recent_overrides(5)?;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].picked_by, by);
        assert_eq!(got[0].picked_rank, 1);
    }
    Ok(())
}

#[tokio::test]
async fn an_automatic_fetch_records_auto_the_authorisation_and_the_preference() -> TestResult {
    let (r, db) = hist_rig(
        "[behaviour]\non_clear_winner = \"auto\"\n",
        dune_page()?,
        Vec::new(),
    )?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::PreAuthorised, noop())
        .await?;
    assert_eq!(done_path(&s)?, r.kebab_path());
    assert_eq!(count(&db, "choices")?, 1);
    assert_eq!(count(&db, "downloads")?, 1);
    let ints = |column: &str| cell::<i64>(&db, &format!("SELECT {column} FROM choices"));
    let texts = |column: &str| cell::<String>(&db, &format!("SELECT {column} FROM choices"));
    assert_eq!(ints("picked_rank")?, 0);
    assert_eq!(ints("overrode")?, 0);
    assert_eq!(ints("clear_winner")?, 1);
    assert_eq!(texts("picked_by")?, "auto");
    assert_eq!(texts("authorisation")?, "pre_authorised");
    assert_eq!(texts("on_clear_winner")?, "auto");
    Ok(())
}

/// The bytes of the database file, and its write-ahead log if it has one.
fn raw_bytes(db: &Path) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut bytes = std::fs::read(db)?;
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    if wal.exists() {
        bytes.extend(std::fs::read(wal)?);
    }
    Ok(bytes)
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

#[tokio::test]
async fn the_history_file_never_holds_a_sig_a_url_or_the_password() -> TestResult {
    let mut page = dune_page()?;
    for row in &mut page.rows {
        row.sig = Secret::new("ROWSIG-SENTINEL");
    }
    let (r, db) = hist_rig("", page, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert!(matches!(s.state, State::Done(_)));
    assert_eq!(count(&db, "downloads")?, 1);

    let bytes = raw_bytes(&db)?;
    assert!(
        contains(&bytes, KEBAB),
        "the picked release's name is recorded"
    );
    for secret in [
        "ROWSIG-SENTINEL",
        "SIGSENTINEL",
        "pw-SENTINEL",
        "members.easynews.com",
        "https://",
    ] {
        assert!(!contains(&bytes, secret), "{secret} is in the history file");
    }
    Ok(())
}

#[tokio::test]
async fn a_failed_or_interrupted_pick_records_nothing() -> TestResult {
    for failure in [
        CoreError::SizeMismatch {
            expected: 5,
            actual: 4,
        },
        CoreError::Interrupted {
            bytes_done: 1,
            total: 4,
        },
    ] {
        let (r, db) = hist_rig("", dune_page()?, vec![failure])?;
        let mut s = r
            .app
            .start_get("dune part two", Authorisation::Asked, noop())
            .await?;
        assert!(r.app.act(&mut s, Action::Pick(0), noop()).await.is_err());
        assert_eq!(r.transport.fetches(), 1);
        assert_eq!(count(&db, "choices")?, 0);
        assert_eq!(count(&db, "downloads")?, 0);
    }

    // An automatic fetch that fails records nothing either.
    let (r, db) = hist_rig(
        "[behaviour]\non_clear_winner = \"auto\"\n",
        dune_page()?,
        vec![CoreError::SizeMismatch {
            expected: 5,
            actual: 4,
        }],
    )?;
    assert!(
        r.app
            .start_get("dune part two", Authorisation::PreAuthorised, noop())
            .await
            .is_err()
    );
    assert_eq!(count(&db, "choices")?, 0);
    assert_eq!(count(&db, "downloads")?, 0);
    Ok(())
}

fn drop_tables(db: &Path, tables: &[&str]) -> TestResult {
    let conn = rusqlite::Connection::open(db)?;
    for t in tables {
        conn.execute(&format!("DROP TABLE {t}"), [])?;
    }
    Ok(())
}

#[tokio::test]
async fn a_history_that_cannot_be_used_warns_but_never_fails_the_get() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    drop_tables(&db, &["downloads", "choices"])?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert_eq!(s.state, State::Choosing, "the shortlist still shows");
    assert_eq!(s.shortlist.len(), 3);
    assert!(s.history_warning.is_some(), "the failed lookup is reported");
    assert!(s.previous.is_none());

    s.history_warning = None;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(r.kebab_path()));
    assert!(s.history_warning.is_some(), "the failed record is reported");
    assert!(r.kebab_path().is_file());
    let warning = s.history_warning.clone().unwrap_or_default();
    assert!(
        !warning.contains("SIGSENTINEL") && !warning.contains("pw-SENTINEL"),
        "{warning}"
    );
    Ok(())
}

#[tokio::test]
async fn the_latest_history_failure_is_the_one_kept() -> TestResult {
    // The lookup works (its table is there); recording the choice then fails on its own.
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    drop_tables(&db, &["choices"])?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    assert_eq!(s.history_warning, None);
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(r.kebab_path()));
    let warning = s.history_warning.ok_or("no warning")?;
    assert!(warning.contains("choices"), "{warning}");
    Ok(())
}

#[tokio::test]
async fn the_shown_list_is_every_row_up_to_the_page_picked_from() -> TestResult {
    // Pages of three over four survivors: a pick from the first page saw three rows, one
    // from the second saw all four.
    let extra = "[behaviour]\nmax_choices = 3\n";
    let (r, db) = hist_rig(extra, four_survivors_page()?, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(1), noop()).await?;
    let got = History::open(&db)?.recent_overrides(5)?;
    assert_eq!((got[0].shown.len(), got[0].picked_rank), (3, 1));

    let (r, db) = hist_rig(extra, four_survivors_page()?, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::More, noop()).await?;
    assert_eq!(s.shortlist.len(), 1);
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    let got = History::open(&db)?.recent_overrides(5)?;
    assert_eq!((got[0].shown.len(), got[0].picked_rank), (4, 3));
    Ok(())
}

#[tokio::test]
async fn a_pick_is_stamped_with_the_current_utc_minute() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    let e = History::open(&db)?
        .explain(&r.kebab_path())?
        .ok_or("no explanation")?;
    let shape: String =
        e.at.chars()
            .map(|c| if c.is_ascii_digit() { '9' } else { c })
            .collect();
    assert_eq!(shape, "9999-99-99 99:99", "{}", e.at);
    assert!(e.at.as_str() >= "2026-12-10 00:00", "{}", e.at);
    Ok(())
}

#[tokio::test]
async fn would_fetch_at_once_follows_the_authorisation_the_preference_and_the_winner() -> TestResult
{
    let auto = "[behaviour]\non_clear_winner = \"auto\"\n";
    let ask = "[behaviour]\non_clear_winner = \"ask\"\n";
    let unclear = "[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 1000000.0\n";
    for (extra, auth, expected) in [
        (auto, Authorisation::PreAuthorised, true),
        (auto, Authorisation::Asked, false),
        (ask, Authorisation::PreAuthorised, false),
        (unclear, Authorisation::PreAuthorised, false),
    ] {
        // A hit, so `start_get` itself fetches nothing whatever the answer is.
        let (r, db) = hist_rig(extra, dune_page()?, Vec::new())?;
        seed_dune(&db)?;
        let s = r.app.start_get("dune part two", auth, noop()).await?;
        assert_eq!(s.state, State::Choosing);
        assert_eq!(r.app.would_fetch_at_once(&s), expected, "{extra} {auth:?}");
    }
    Ok(())
}
