//! Acceptance tests for G-04, the use case: `start_get` and `act` for a movie, over fakes only.
//! Nothing here touches the network or the clock.

#[path = "support/fake_llm.rs"]
mod fake_llm;
#[path = "support/fake_tmdb.rs"]
mod fake_tmdb;
mod support;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fake_llm::FakeLlm;
use fake_tmdb::FakeTmdb;
use serde_json::{Value, json};
use support::{FakeClock, FakeMetadata, FakeSearch, FakeTransport, FixedCalendar, fixture_page};
use usenaut_core::config::Config;
use usenaut_core::download::{FileProgress, ProgressEvent, ProgressSink};
use usenaut_core::easynews::SearchPage;
use usenaut_core::error::Error as CoreError;
use usenaut_core::get::{Action, Authorisation, Deps, Session, State, Usenaut};
use usenaut_core::history::{DownloadRecord, History, MediaKind, PickedBy};
use usenaut_core::llm::{Advice, AdviceSource, LlmClient, RulesOnlyReason, Unreachable};
use usenaut_core::metadata::{MetadataProvider, MovieMatch};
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
    rig_full(extra, page, failures, step_secs, None)
}

/// As `rig_clocked`, with an LLM (or none).
fn rig_full(
    extra: &str,
    page: SearchPage,
    failures: Vec<CoreError>,
    step_secs: u64,
    llm: Option<Arc<dyn LlmClient>>,
) -> Result<Rig, Box<dyn Error>> {
    rig_meta(
        extra,
        page,
        failures,
        step_secs,
        llm,
        Arc::new(FakeMetadata::failing()),
    )
}

/// As `rig_full`, with a metadata provider.
fn rig_meta(
    extra: &str,
    page: SearchPage,
    failures: Vec<CoreError>,
    step_secs: u64,
    llm: Option<Arc<dyn LlmClient>>,
    metadata: Arc<dyn MetadataProvider>,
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
        indexer_api_key: None,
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
            llm,
            metadata,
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        let mut s = r
            .app
            .start_get("dune part two", auth, noop())
            .await?
            .into_session()?;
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
        .await?
        .into_session()?;
    assert_eq!(done_path(&s)?, r.kebab_path());
    assert_eq!(r.transport.fetches(), 1);

    let r = rig("[behaviour]\non_clear_winner = \"auto\"\n")?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(s.state, State::Choosing);
    assert_eq!(r.transport.fetches(), 0);
    Ok(())
}

#[tokio::test]
async fn auto_without_a_clear_winner_never_fetches() -> TestResult {
    for auth in [Authorisation::Asked, Authorisation::PreAuthorised] {
        let r = rig("[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 1000000.0\n")?;
        let s = r
            .app
            .start_get("dune part two", auth, noop())
            .await?
            .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(done_path(&s)?, dir.join("Dune Part Two (2024) (3).mkv"));
    Ok(())
}

#[tokio::test]
async fn episode_ranges_are_not_supported_yet_and_search_nothing() -> TestResult {
    let r = rig("")?;
    let err = r
        .app
        .start_get("babylon 5 s03e01-e03", Authorisation::Asked, noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(matches!(err, CoreError::Unsupported { .. }));
    assert!(
        err.to_string()
            .contains("TV episode ranges are not supported yet"),
        "{err}"
    );
    assert_eq!(r.search.calls(), 0);
    Ok(())
}

#[tokio::test]
async fn a_movie_get_checks_for_a_show_without_asking_for_episodes() -> TestResult {
    let today = FixedCalendar(usenaut_core::metadata::Date {
        year: 2026,
        month: 12,
        day: 9,
    });
    let show = usenaut_core::metadata::ShowMatch {
        tvmaze_id: 475,
        name: "Babylon 5".to_owned(),
        premiered_year: Some(1993),
        status: "Ended".to_owned(),
    };
    let episode = usenaut_core::metadata::Episode {
        season: 1,
        number: 1,
        name: "Pilot".to_owned(),
        airdate: Some(usenaut_core::metadata::Calendar::today(&today)),
        runtime_mins: Some(60),
        aired: true,
    };
    let fakes = [
        FakeMetadata::failing(),
        FakeMetadata::no_match(),
        FakeMetadata::with_show(show, vec![episode]),
    ];
    for fake in fakes {
        let fake = Arc::new(fake);
        let tmp = tempfile::tempdir()?;
        let app = Usenaut::new(
            Config::default(),
            Secrets {
                easynews: EasynewsCredentials {
                    username: "tester".to_owned(),
                    password: Secret::new("pw-SENTINEL"),
                },
                tmdb_api_key: None,
                indexer_api_key: None,
            },
            VideoPrefs::defaults()?,
            Deps {
                search: Arc::new(FakeSearch::by_query(vec![("dune part two", dune_page()?)])),
                transport: Arc::new(FakeTransport::failing(Vec::new())),
                clock: Arc::new(FakeClock::new(1)),
                home: tmp.path().to_path_buf(),
                llm: None,
                metadata: fake.clone(),
            },
        );
        let s = app
            .start_get("dune part two", Authorisation::Asked, noop())
            .await?
            .into_session()?;
        assert!(!s.shortlist.is_empty());
        // Classification looks up the show name once. A film asks for no episodes.
        assert_eq!(fake.calls(), 1);
        assert!(s.banners.is_empty(), "{:?}", s.banners);
        assert!(s.reading_reason().is_some());
    }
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        let mut s = r
            .app
            .start_get(text, Authorisation::Asked, noop())
            .await?
            .into_session()?;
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
        indexer_api_key: None,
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
            llm: None,
            metadata: Arc::new(FakeMetadata::failing()),
        },
    );
    let mut s = app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
            bytes_per_sec: 1000.0,
            files: vec![FileProgress {
                name: "Dune Part Two (2024).mkv".to_owned(),
                bytes_done: 1000,
                total: 1000
            }],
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
        .await?
        .into_session()?;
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
        indexer_api_key: None,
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
            llm: None,
            metadata: Arc::new(FakeMetadata::failing()),
        },
    );
    let mut s = app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
    assert_eq!(s.state, State::Failed("no results".to_owned()));
    assert!(s.shortlist.is_empty());
    assert_eq!(s.preselected, None);

    let r = rig("[behaviour]\non_clear_winner = \"auto\"\n")?;
    let s = r
        .app
        .start_get("zzz qqq", Authorisation::PreAuthorised, noop())
        .await?
        .into_session()?;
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
        indexer_api_key: None,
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
            llm: None,
            metadata: Arc::new(FakeMetadata::failing()),
        },
    );
    let mut s = app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
    assert!(s.previous.is_some());

    // A year one off is a mistyped year, the same film; a year further off is another film.
    for (text, found) in [("dune part two 2023", true), ("dune part two 2021", false)] {
        let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
        seed_dune(&db)?;
        let s = r
            .app
            .start_get(text, Authorisation::Asked, noop())
            .await?
            .into_session()?;
        assert_eq!(s.previous.is_some(), found, "{text}");
    }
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
    assert!(s.previous.is_none());
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(r.transport.fetches(), 1);

    // No history at all behaves as before.
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
            .await?
            .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
            .await?
            .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
    r.app.act(&mut s, Action::Pick(1), noop()).await?;
    let got = History::open(&db)?.recent_overrides(5)?;
    assert_eq!((got[0].shown.len(), got[0].picked_rank), (3, 1));

    let (r, db) = hist_rig(extra, four_survivors_page()?, Vec::new())?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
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
        .await?
        .into_session()?;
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
        let s = r
            .app
            .start_get("dune part two", auth, noop())
            .await?
            .into_session()?;
        assert_eq!(s.state, State::Choosing);
        assert_eq!(r.app.would_fetch_at_once(&s), expected, "{extra} {auth:?}");
    }
    Ok(())
}

// ---- G-07: the LLM as an adviser, Refine, and the offline banner ----

const ILD: &str = "Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-ildragonero2";
const OFFLINE: &str = "LLM offline: rule-based ranking";
const DISCARDED: &str = "LLM advice discarded: rule-based ranking";

fn llm_rig(extra: &str, llm: &Arc<FakeLlm>) -> Result<Rig, Box<dyn Error>> {
    let llm: Arc<dyn LlmClient> = llm.clone();
    rig_full(extra, dune_page()?, Vec::new(), 1, Some(llm))
}

fn margin(m: u32) -> String {
    format!("[behaviour]\nclear_winner_margin = {m}.0\n")
}

/// The valid re-order of the two near-ties: c2 (ildragonero2) first.
fn reorder() -> Value {
    json!({"picks": [{"id": "c2", "reason": "B reason"}, {"id": "c1", "reason": "A reason"}]})
}

/// The `c<N>` ids a prompt names, sorted.
fn prompt_ids(prompt: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let re = regex::Regex::new(r"\bc\d+\b")?;
    let mut ids: Vec<String> = re
        .find_iter(prompt)
        .map(|m| m.as_str().to_owned())
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

fn resolutions(s: &Session) -> Vec<Option<u16>> {
    s.shortlist.iter().map(|c| c.candidate.resolution).collect()
}

#[tokio::test]
async fn refine_no_2160p_re_ranks_the_rows_already_found_with_the_llm_down() -> TestResult {
    let fake = Arc::new(FakeLlm::down());
    let r = llm_rig("", &fake)?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(resolutions(&s), [Some(2160), Some(1080), Some(720)]);
    r.app
        .act(&mut s, Action::Refine("no 2160p".to_owned()), noop())
        .await?;
    assert_eq!(names(&s), [ILD, "Dune - Part two"]);
    assert_eq!(resolutions(&s), [Some(1080), Some(720)]);
    assert_eq!(s.request().overrides.exclude_resolutions, [2160]);
    assert_eq!(s.state, State::Choosing);
    assert_eq!(r.search.calls(), 1, "no second search");
    assert!(fake.calls().is_empty(), "the regex understood it");
    assert!(s.banners.is_empty(), "{:?}", s.banners);

    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(
        r.transport.seen()[0].expected_size,
        s.shortlist[0].candidate.row.raw_size
    );
    assert_ne!(r.transport.seen()[0].expected_size, KEBAB_SIZE);
    Ok(())
}

/// The Dune page with a twin of ildragonero2's row, so removing Kebab leaves two even rows.
fn twin_page() -> Result<SearchPage, Box<dyn Error>> {
    let mut page = dune_page()?;
    let mut twin = page
        .rows
        .iter()
        .find(|row| row.name == ILD)
        .ok_or("no ildragonero2 row")?
        .clone();
    twin.name = ILD.replace("ildragonero2", "ildragonero3");
    twin.hash = "twintwintwintwintwintwintwintwi".to_owned();
    page.rows.push(twin);
    Ok(page)
}

#[tokio::test]
async fn a_refine_that_removes_the_clear_winner_leaves_nothing_preselected_on_page_0() -> TestResult
{
    // 51 - 37 = 14 is exactly the margin: Kebab is a clear winner until it is removed.
    let r = rig_full(
        &format!("{}max_choices = 2\n", margin(14)),
        twin_page()?,
        Vec::new(),
        1,
        None,
    )?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(s.preselected, Some(0));
    r.app.act(&mut s, Action::More, noop()).await?;
    assert_eq!(s.preselected, None);
    assert!(names(&s)[0].contains("ildragonero3"), "{:?}", names(&s));

    r.app
        .act(&mut s, Action::Refine("no 2160p".to_owned()), noop())
        .await?;
    assert_eq!(s.shortlist.len(), 2, "back on page 0, two to a page");
    assert_eq!(s.shortlist[0].score, s.shortlist[1].score);
    assert_eq!(s.preselected, None, "the new #1 is no clear winner");
    assert_eq!(s.state, State::Choosing);
    assert!(names(&s)[0].contains("ildragonero2"), "{:?}", names(&s));

    // An explanation made before a Refine is made again from the new ranking.
    r.app.act(&mut s, Action::Explain(0), noop()).await?;
    r.app
        .act(&mut s, Action::Refine("no 720p".to_owned()), noop())
        .await?;
    let lines = s.explanation.clone().unwrap_or_default();
    assert!(
        lines.iter().any(|l| l.contains("total")),
        "recomputed: {lines:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_refine_that_leaves_one_survivor_makes_it_the_clear_winner() -> TestResult {
    let r = rig("[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 1000000.0\n")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::PreAuthorised, noop())
        .await?
        .into_session()?;
    assert_eq!(s.preselected, None);
    assert!(!r.app.would_fetch_at_once(&s));
    r.app
        .act(&mut s, Action::Refine("no 2160p".to_owned()), noop())
        .await?;
    assert_eq!(
        s.preselected, None,
        "37 against 13 is no clear winner at that margin"
    );
    assert!(!r.app.would_fetch_at_once(&s));
    r.app
        .act(&mut s, Action::Refine("no 720p".to_owned()), noop())
        .await?;
    assert_eq!(s.shortlist.len(), 1);
    assert_eq!(s.preselected, Some(0));
    assert!(
        r.app.would_fetch_at_once(&s),
        "in step with the new clear winner"
    );
    Ok(())
}

#[tokio::test]
async fn with_the_llm_down_the_clause_is_ignored_one_banner_says_so_and_pick_still_downloads()
-> TestResult {
    let fake = Arc::new(FakeLlm::down());
    let r = llm_rig("", &fake)?;
    let mut s = r
        .app
        .start_get("dune part two but not 4k", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(r.search.queries(), ["dune part two"]);
    assert_eq!(
        s.listing().lead,
        [format!("{OFFLINE} (ignored: \"but not 4k\")")]
    );
    assert!(!s.banners.iter().any(|line| line.starts_with(OFFLINE)));
    assert_eq!(s.ignored_clause.as_deref(), Some("but not 4k"));
    assert_eq!(
        names(&s).first(),
        Some(&KEBAB),
        "the clause was ignored, so Kebab stays"
    );
    assert_eq!(
        fake.calls().len(),
        1,
        "one call; the advice step is skipped"
    );
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(r.kebab_path()));
    assert_eq!(r.transport.fetches(), 1);
    Ok(())
}

#[tokio::test]
async fn an_llm_that_understood_the_clause_removes_the_rows_it_excludes() -> TestResult {
    let answer = json!({"kind": "Movie", "title": "dune part two", "latest_season": false,
        "overrides": {"exclude_resolutions": ["2160p"], "max_resolution": null, "max_size_gb": null}});
    let fake = Arc::new(FakeLlm::by_schema(Some(answer), None));
    let r = llm_rig("", &fake)?;
    let s = r
        .app
        .start_get("dune part two but not 4k", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(r.search.queries(), ["dune part two"], "never the clause");
    assert_eq!(names(&s), [ILD, "Dune - Part two"]);
    assert!(s.banners.is_empty());
    assert_eq!(s.request().overrides.exclude_resolutions, [2160]);
    assert_eq!(s.ignored_clause, None);
    assert_eq!(fake.calls().len(), 1, "a clear winner needs no advice call");
    assert_eq!(s.advice, None);
    Ok(())
}

#[tokio::test]
async fn near_ties_are_sent_in_one_call_and_a_valid_reorder_is_shown_with_its_reasons() -> TestResult
{
    let fake = Arc::new(FakeLlm::by_schema(None, Some(reorder())));
    let r = llm_rig(&margin(20), &fake)?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].schema_name, "advice");
    assert_eq!(
        prompt_ids(&calls[0].user)?,
        ["c1", "c2"],
        "the avi at 13 is outside the margin"
    );
    assert!(calls[0].system.to_lowercase().contains("untrusted"));
    assert!(calls[0].schema.to_string().contains("picks"));
    assert_eq!(names(&s), [ILD, KEBAB, "Dune - Part two"]);
    assert_eq!(
        s.advice,
        Some(Advice {
            source: AdviceSource::Llm,
            order: vec![1, 0],
            reasons: vec!["B reason".to_owned(), "A reason".to_owned()],
            suspicious: vec![None, None],
        })
    );
    assert_eq!(s.reason(0), Some("B reason"));
    assert_eq!(s.reason(1), Some("A reason"));
    assert_eq!(s.reason(2), None);
    assert!(s.banners.is_empty());
    assert_eq!(s.preselected, None, "advice never makes a clear winner");
    assert_eq!(s.shortlist[0].score, 37);
    assert_eq!(s.shortlist[1].score, 51, "scores are not changed");

    // The cap, not the margin, limits what is sent.
    let fake = Arc::new(FakeLlm::by_schema(None, Some(reorder())));
    let r = llm_rig(&format!("{}max_choices = 2\n", margin(40)), &fake)?;
    r.app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(prompt_ids(&fake.calls()[0].user)?, ["c1", "c2"]);
    Ok(())
}

#[tokio::test]
async fn a_flagged_near_tie_sinks_and_the_session_keeps_its_reason_and_flag_with_the_row()
-> TestResult {
    let answer = json!({"picks": [
        {"id": "c2", "reason": "B reason", "suspicious": "fake: .exe inside"},
        {"id": "c1", "reason": "A reason", "suspicious": null}]});
    let fake = Arc::new(FakeLlm::by_schema(None, Some(answer)));
    let r = llm_rig(&margin(20), &fake)?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    // c2 is ildragonero2: it is flagged, so it sinks below Kebab even though advised first.
    assert_eq!(names(&s), [KEBAB, ILD, "Dune - Part two"]);
    assert_eq!(
        s.shortlist[1].score, 22,
        "37 less the default penalty of 15"
    );
    assert_eq!(s.reason(0), Some("A reason"));
    assert_eq!(s.reason(1), Some("B reason"));
    assert_eq!(s.suspicious(0), None);
    assert_eq!(s.suspicious(1), Some("fake: .exe inside"));
    assert_eq!(s.suspicious(2), None);
    Ok(())
}

#[tokio::test]
async fn advice_that_repeats_an_id_is_discarded_with_a_banner_and_the_rule_order_stays()
-> TestResult {
    let repeated = json!({"picks": [{"id": "c1", "reason": "x"}, {"id": "c1", "reason": "y"}]});
    let fake = Arc::new(FakeLlm::by_schema(None, Some(repeated)));
    let r = llm_rig(&margin(20), &fake)?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(names(&s), [KEBAB, ILD, "Dune - Part two"]);
    assert_eq!(s.banners, [DISCARDED]);
    assert_eq!(
        s.advice.as_ref().map(|a| a.source),
        Some(AdviceSource::RulesOnly(RulesOnlyReason::Invalid))
    );
    assert_eq!(s.reason(0), None);
    Ok(())
}

#[tokio::test]
async fn a_margin_equal_to_the_gap_is_a_clear_winner_with_no_advice_call() -> TestResult {
    let fake = Arc::new(FakeLlm::by_schema(None, Some(reorder())));
    let r = llm_rig(&margin(14), &fake)?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(fake.calls().is_empty());
    assert_eq!(s.advice, None);
    assert_eq!(s.reason(0), None);
    assert_eq!(s.preselected, Some(0));
    assert_eq!(names(&s).first(), Some(&KEBAB));
    Ok(())
}

#[tokio::test]
async fn a_down_llm_costs_one_call_for_the_whole_session() -> TestResult {
    let fake = Arc::new(FakeLlm::down());
    let r = llm_rig(&margin(20), &fake)?;
    let mut s = r
        .app
        .start_get("dune part two but not 4k", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    r.app
        .act(&mut s, Action::Refine("nothing huge".to_owned()), noop())
        .await?;
    assert_eq!(
        fake.calls().len(),
        1,
        "the advice and the Refine calls are skipped"
    );
    assert_eq!(
        s.listing().lead,
        [format!("{OFFLINE} (ignored: \"but not 4k\")")]
    );
    assert!(!s.banners.iter().any(|line| line.starts_with(OFFLINE)));
    assert_eq!(
        s.advice.as_ref().map(|a| a.source),
        Some(AdviceSource::RulesOnly(RulesOnlyReason::Unreachable))
    );
    Ok(())
}

#[tokio::test]
async fn the_history_measures_a_pick_against_the_advised_order() -> TestResult {
    let fake = Arc::new(FakeLlm::by_schema(None, Some(reorder())));
    let mut r = llm_rig(&margin(20), &fake)?;
    let db = r.tmp.path().join("history.sqlite");
    r.app = r.app.with_history(History::open(&db)?);
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    r.app.act(&mut s, Action::Pick(1), noop()).await?;
    let got = History::open(&db)?.recent_overrides(5)?;
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].picked_rank, 1);
    assert!(got[0].overrode);
    assert_eq!(got[0].top.name, ILD, "the advised #1");
    assert_eq!(got[0].top.score, 37);
    assert_eq!(got[0].margin, Some(-14));
    assert_eq!(got[0].shown[0].name, ILD);
    assert_eq!(got[0].request, "dune part two");
    Ok(())
}

#[tokio::test]
async fn an_unreachable_client_gives_rules_only_with_its_banner_and_pick_still_downloads()
-> TestResult {
    let llm: Arc<dyn LlmClient> = Arc::new(Unreachable);
    let r = rig_full(&margin(20), dune_page()?, Vec::new(), 1, Some(llm))?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(
        s.advice.as_ref().map(|a| a.source),
        Some(AdviceSource::RulesOnly(RulesOnlyReason::Unreachable))
    );
    assert_eq!(s.banners, [OFFLINE]);
    assert_eq!(names(&s).first(), Some(&KEBAB));
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(r.kebab_path()));
    Ok(())
}

#[tokio::test]
async fn no_llm_at_all_is_silent_and_a_request_is_searched_without_its_year() -> TestResult {
    let r = rig("")?;
    let s = r
        .app
        .start_get("dune part two 2024", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(r.search.queries(), ["dune part two"]);
    assert!(s.banners.is_empty());
    assert_eq!(s.advice, None);
    assert_eq!(s.ignored_clause, None);

    let r = rig(&margin(20))?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(s.banners.is_empty(), "off by choice says nothing");
    assert_eq!(
        s.advice.as_ref().map(|a| a.source),
        Some(AdviceSource::RulesOnly(RulesOnlyReason::Disabled))
    );

    let r = rig("")?;
    let s = r
        .app
        .start_get("dune part two but not 4k", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(s.banners.is_empty());
    assert_eq!(s.ignored_clause.as_deref(), Some("but not 4k"));
    assert_eq!(r.search.queries(), ["dune part two"]);
    Ok(())
}

#[tokio::test]
async fn an_explanation_follows_its_row_through_a_refine_and_goes_with_a_removed_row() -> TestResult
{
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    // ildragonero2 (37) is row 2 now; after the Refine it is still row 2 of [Kebab, ild].
    r.app.act(&mut s, Action::Explain(1), noop()).await?;
    r.app
        .act(&mut s, Action::Refine("no 720p".to_owned()), noop())
        .await?;
    let lines = s.explanation.clone().ok_or("the explanation was dropped")?;
    assert!(lines.iter().any(|l| l == "= 37 total"), "{lines:?}");

    // Kebab (51) is explained, then removed by the Refine: there is no explanation left.
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    r.app.act(&mut s, Action::Explain(0), noop()).await?;
    assert!(s.explanation.is_some());
    r.app
        .act(&mut s, Action::Refine("no 2160p".to_owned()), noop())
        .await?;
    assert_eq!(s.explanation, None);
    Ok(())
}

#[tokio::test]
async fn a_refine_that_leaves_nothing_keeps_the_list_and_still_downloads() -> TestResult {
    let r = rig("")?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let before = names(&s).into_iter().map(str::to_owned).collect::<Vec<_>>();
    let text = "no 2160p no 1080p no 720p";
    r.app
        .act(&mut s, Action::Refine(text.to_owned()), noop())
        .await?;
    assert_eq!(s.state, State::Choosing);
    assert_eq!(names(&s), before);
    let note = format!("nothing matched \"{text}\"; kept the list");
    assert!(s.banners.contains(&note), "{:?}", s.banners);
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(r.kebab_path()));
    Ok(())
}

// ---- G-08: TMDB names the movie and checks its runtime ----

const NO_KEY: &str = "metadata unavailable: names from the request";
const YEAR_FIXED: &str = "year fixed: you typed 2023, TMDB has Dune: Part Two as 2024";
const SWAPPED: &str = "TMDB has no \"dune prat two\"; using \"Dune: Part Two (2024)\"";
const NOT_FOUND: &str = "not found on TMDB: names from the request";
const YES_IGNORED: &str = "--yes ignored: the title was changed, confirm the pick";

fn dune_match() -> MovieMatch {
    MovieMatch {
        released: true,
        tmdb_id: 693_134,
        title: "Dune: Part Two".to_owned(),
        year: Some(2024),
        popularity: 82.7,
        runtime_mins: Some(167),
    }
}

/// A TMDB that knows `dune part two` and nothing else (so `dune prat two` finds nothing).
fn tmdb() -> Arc<FakeTmdb> {
    Arc::new(FakeTmdb::with_movies(vec![(
        "dune part two",
        vec![dune_match()],
    )]))
}

fn tmdb_rig(
    extra: &str,
    page: SearchPage,
    llm: Option<Arc<dyn LlmClient>>,
    metadata: &Arc<FakeTmdb>,
) -> Result<Rig, Box<dyn Error>> {
    rig_meta(extra, page, Vec::new(), 1, llm, metadata.clone())
}

fn tmdb_path(r: &Rig) -> PathBuf {
    r.movies()
        .join("Dune - Part Two (2024)")
        .join("Dune - Part Two (2024).mkv")
}

async fn start(r: &Rig, text: &str, auth: Authorisation) -> Result<Session, Box<dyn Error>> {
    Ok(r.app.start_get(text, auth, noop()).await?.into_session()?)
}

/// An LLM that answers `did_you_mean` calls with `titles` and fails every other call.
fn suggesting(titles: &[&str]) -> FakeLlm {
    let answer = json!({ "titles": titles });
    FakeLlm::new(move |call| {
        if call.schema_name == "did_you_mean" {
            Ok(answer.clone())
        } else {
            Err(fake_llm::unreachable_error())
        }
    })
}

fn did_you_mean_calls(fake: &FakeLlm) -> Vec<fake_llm::Call> {
    fake.calls()
        .into_iter()
        .filter(|c| c.schema_name == "did_you_mean")
        .collect()
}

#[tokio::test]
async fn tmdb_names_the_folder_and_the_search_is_the_canonical_title() -> TestResult {
    let meta = tmdb();
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let mut s = start(&r, "dune part two", Authorisation::Asked).await?;
    assert!(s.banners.is_empty(), "{:?}", s.banners);
    assert_eq!(r.search.queries(), ["dune part two"]);
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(tmdb_path(&r)));
    assert!(tmdb_path(&r).is_file());
    Ok(())
}

#[tokio::test]
async fn the_tmdb_fake_is_keyed_by_normalised_query() -> TestResult {
    let meta = tmdb();
    for same in ["dune part two", "Dune: Part Two", "  DUNE  part-two "] {
        let found = meta.find_movie(same, None).await?;
        assert_eq!(found, Some(vec![dune_match()]), "{same:?}");
    }
    assert_eq!(meta.find_movie("dune prat two", None).await?, Some(vec![]));
    Ok(())
}

/// A row that passes every rule but one hour long, a clone of the Kebab row.
fn short_page() -> Result<SearchPage, Box<dyn Error>> {
    let mut page = dune_page()?;
    let mut row = page
        .rows
        .iter()
        .find(|r| r.name == KEBAB)
        .cloned()
        .ok_or("no Kebab row")?;
    row.hash = "shorthash".to_owned();
    row.name = format!("{KEBAB}-short");
    row.runtime_secs = Some(3600);
    page.rows.push(row);
    Ok(page)
}

#[tokio::test]
async fn a_row_far_from_the_tmdb_runtime_is_dropped_as_a_runtime_mismatch() -> TestResult {
    let short = format!("{KEBAB}-short");
    // Without a runtime to compare, the row is a candidate.
    let r = rig_with("", short_page()?, Vec::new())?;
    let s = start(&r, "dune part two", Authorisation::Asked).await?;
    assert!(names(&s).contains(&short.as_str()), "{:?}", names(&s));

    let meta = tmdb();
    let r = tmdb_rig("", short_page()?, None, &meta)?;
    let mut s = start(&r, "dune part two", Authorisation::Asked).await?;
    assert!(!names(&s).contains(&short.as_str()), "{:?}", names(&s));
    r.app.act(&mut s, Action::Explain(0), noop()).await?;
    let explained = s.explanation.clone().unwrap_or_default().join("\n");
    assert!(
        explained.contains(&short) && explained.contains("runtime mismatch"),
        "{explained}"
    );

    // A refine re-ranks with the filter still on.
    r.app
        .act(&mut s, Action::Refine("no 720p".to_owned()), noop())
        .await?;
    assert!(!names(&s).contains(&short.as_str()), "{:?}", names(&s));
    Ok(())
}

#[tokio::test]
async fn with_no_tmdb_key_the_banner_says_so_and_the_request_names_the_files() -> TestResult {
    let meta = Arc::new(FakeTmdb::failing());
    let r = rig_meta("", dune_page()?, Vec::new(), 1, None, meta)?;
    let mut s = start(&r, "dune part two", Authorisation::Asked).await?;
    assert!(s.banners.contains(&NO_KEY.to_owned()), "{:?}", s.banners);
    assert_eq!(r.search.queries(), ["dune part two"]);
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(r.kebab_path()));
    Ok(())
}

#[tokio::test]
async fn a_typed_year_that_tmdb_corrects_is_fixed_and_said() -> TestResult {
    let meta = tmdb();
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let plain = start(&r, "dune part two", Authorisation::Asked).await?;
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let mut s = start(&r, "dune part two 2023", Authorisation::Asked).await?;
    assert_eq!(names(&s), names(&plain));
    assert!(
        s.banners.contains(&YEAR_FIXED.to_owned()),
        "{:?}",
        s.banners
    );
    assert!(!plain.banners.iter().any(|b| b.starts_with("year fixed")));
    assert_eq!(
        meta.queries().last(),
        Some(&("dune part two".to_owned(), Some(2023))),
        "the year is passed as a hint"
    );
    assert_eq!(r.search.queries(), ["dune part two"]);
    assert!(!s.title_swapped(), "a fixed year is not a swapped title");
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(tmdb_path(&r)));
    Ok(())
}

#[tokio::test]
async fn did_you_mean_lets_the_llm_propose_and_tmdb_decide() -> TestResult {
    let meta = tmdb();
    let llm = Arc::new(suggesting(&["dune part two"]));
    let r = tmdb_rig("", dune_page()?, Some(llm.clone()), &meta)?;
    let mut s = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(s.banners.contains(&SWAPPED.to_owned()), "{:?}", s.banners);
    assert!(s.title_swapped());
    assert_eq!(r.search.queries(), ["dune part two"]);
    assert_eq!(
        meta.queries(),
        [
            ("dune prat two".to_owned(), None),
            ("dune part two".to_owned(), None)
        ]
    );
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(tmdb_path(&r)));

    let calls = did_you_mean_calls(&llm);
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert!(call.user.contains("dune prat two"), "{}", call.user);
    for leaked in [KEBAB, "SIGSENTINEL", "http", "Kebab", ".mkv"] {
        assert!(
            !call.user.contains(leaked) && !call.system.contains(leaked),
            "{leaked}"
        );
    }
    assert_eq!(call.schema["type"], "object");
    assert_eq!(call.schema["properties"]["titles"]["maxItems"], 3);
    Ok(())
}

#[tokio::test]
async fn did_you_mean_names_the_other_suggestions_and_prefers_the_most_popular() -> TestResult {
    let other = MovieMatch {
        released: true,
        tmdb_id: 1,
        title: "Dune".to_owned(),
        year: Some(2021),
        popularity: 10.0,
        runtime_mins: Some(155),
    };
    let meta = Arc::new(FakeTmdb::with_movies(vec![
        ("dune", vec![other]),
        ("dune part two", vec![dune_match()]),
    ]));
    let llm = Arc::new(suggesting(&["dune", "dune part two"]));
    let r = tmdb_rig("", dune_page()?, Some(llm), &meta)?;
    let s = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(s.banners.contains(&SWAPPED.to_owned()), "{:?}", s.banners);
    assert!(
        s.banners
            .iter()
            .any(|b| b.starts_with("also possible:") && b.contains("Dune (2021)")),
        "{:?}",
        s.banners
    );
    Ok(())
}

#[tokio::test]
async fn nothing_on_tmdb_and_a_down_llm_keeps_the_request_names_and_says_both() -> TestResult {
    let meta = tmdb();
    let llm: Arc<dyn LlmClient> = Arc::new(FakeLlm::down());
    let r = tmdb_rig("", dune_page()?, Some(llm), &meta)?;
    let s = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(s.banners.contains(&NOT_FOUND.to_owned()), "{:?}", s.banners);
    assert!(s.banners.contains(&OFFLINE.to_owned()), "{:?}", s.banners);
    assert!(!s.title_swapped());
    // Nothing the search found matches the typed title, so step 3 searches archives for the same
    // words: every search is for the request's own words.
    assert_eq!(r.search.queries(), ["dune prat two", "dune prat two"]);
    Ok(())
}

#[tokio::test]
async fn nothing_on_tmdb_with_the_llm_disabled_says_only_that() -> TestResult {
    let meta = tmdb();
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let s = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert_eq!(s.banners, [NOT_FOUND]);
    assert_eq!(r.search.queries(), ["dune prat two", "dune prat two"]);
    assert_eq!(meta.queries(), [("dune prat two".to_owned(), None)]);
    Ok(())
}

#[tokio::test]
async fn a_swapped_title_turns_auto_off_but_a_fixed_year_does_not() -> TestResult {
    let auto = "[behaviour]\non_clear_winner = \"auto\"\n";
    let meta = tmdb();
    let llm: Arc<dyn LlmClient> = Arc::new(suggesting(&["dune part two"]));
    let r = tmdb_rig(auto, dune_page()?, Some(llm.clone()), &meta)?;
    let s = start(&r, "dune prat two", Authorisation::PreAuthorised).await?;
    assert_eq!(s.state, State::Choosing, "the swap waits for a choice");
    assert_eq!(r.transport.fetches(), 0);
    assert!(
        s.banners.contains(&YES_IGNORED.to_owned()),
        "{:?}",
        s.banners
    );

    // Without --yes there is nothing to ignore.
    let r = tmdb_rig(auto, dune_page()?, Some(llm), &meta)?;
    let s = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(
        !s.banners.contains(&YES_IGNORED.to_owned()),
        "{:?}",
        s.banners
    );

    // A year fixed alone downloads as auto mode normally does.
    let r = tmdb_rig(auto, dune_page()?, None, &meta)?;
    let s = start(&r, "dune part two 2023", Authorisation::PreAuthorised).await?;
    assert_eq!(done_path(&s)?, tmdb_path(&r));
    assert!(!s.banners.contains(&YES_IGNORED.to_owned()));
    Ok(())
}

#[tokio::test]
async fn a_tmdb_film_with_no_date_is_named_with_the_year_the_rows_agree_on() -> TestResult {
    let undated = MovieMatch {
        year: None,
        ..dune_match()
    };
    let meta = Arc::new(FakeTmdb::with_movies(vec![(
        "dune part two",
        vec![undated],
    )]));
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let mut s = start(&r, "dune part two", Authorisation::Asked).await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(tmdb_path(&r)));
    Ok(())
}

#[tokio::test]
async fn suggestions_equally_popular_go_to_the_first() -> TestResult {
    let dune = MovieMatch {
        released: true,
        tmdb_id: 1,
        title: "Dune".to_owned(),
        year: Some(2021),
        popularity: 50.0,
        runtime_mins: None,
    };
    let part_two = MovieMatch {
        popularity: 50.0,
        ..dune_match()
    };
    let meta = Arc::new(FakeTmdb::with_movies(vec![
        ("dune", vec![dune]),
        ("dune part two", vec![part_two]),
    ]));
    let llm = Arc::new(suggesting(&["dune", "dune part two"]));
    let r = tmdb_rig("", dune_page()?, Some(llm), &meta)?;
    let s = start(&r, "dune prat two", Authorisation::Asked).await?;
    let said = "TMDB has no \"dune prat two\"; using \"Dune (2021)\"";
    assert!(s.banners.contains(&said.to_owned()), "{:?}", s.banners);
    Ok(())
}

// ---- G-08 round 1: the year ranks, an inexact match says so, history compares by words ----

const ILD_NAME: &str = "Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-ildragonero2";

/// Where `name` is on the shortlist, and what `Explain` says of it.
async fn explained(
    r: &Rig,
    s: &mut Session,
    name: &str,
) -> Result<(usize, String), Box<dyn Error>> {
    let at = names(s)
        .iter()
        .position(|n| *n == name)
        .ok_or_else(|| format!("{name} was dropped: {:?}", names(s)))?;
    r.app.act(s, Action::Explain(at), noop()).await?;
    Ok((at, s.explanation.clone().unwrap_or_default().join("\n")))
}

#[tokio::test]
async fn a_row_labelled_with_another_year_stays_and_ranks_below_with_year_differs() -> TestResult {
    // TMDB says 2024; the Dune row labelled 2025 stays, last.
    let meta = tmdb();
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let mut s = start(&r, "dune part two", Authorisation::Asked).await?;
    let (at, why) = explained(&r, &mut s, ILD_NAME).await?;
    assert_eq!(at, s.shortlist.len() - 1, "{:?}", names(&s));
    assert!(why.contains("year differs"), "{why}");
    let (_, other) = explained(&r, &mut s, KEBAB).await?;
    assert!(
        !other.contains("year differs"),
        "no label, no mark: {other}"
    );

    // TMDB unavailable and 2023 typed: the typed year stands in.
    let meta = Arc::new(FakeTmdb::failing());
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let mut s = start(&r, "dune part two 2023", Authorisation::Asked).await?;
    let (at, why) = explained(&r, &mut s, ILD_NAME).await?;
    assert_eq!(at, s.shortlist.len() - 1, "{:?}", names(&s));
    assert!(why.contains("year differs"), "{why}");
    Ok(())
}

#[tokio::test]
async fn a_match_that_is_not_the_typed_title_says_which_it_used() -> TestResult {
    let frozen = MovieMatch {
        released: true,
        tmdb_id: 7,
        title: "Frozen II".to_owned(),
        year: Some(2019),
        popularity: 40.0,
        runtime_mins: None,
    };
    let meta = Arc::new(FakeTmdb::with_movies(vec![("frozen 2", vec![frozen])]));
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let s = start(&r, "frozen 2", Authorisation::Asked).await?;
    let said = "using \"Frozen II (2019)\" for \"frozen 2\"";
    assert!(s.banners.contains(&said.to_owned()), "{:?}", s.banners);

    // An exact match says nothing, and neither does a swap beyond its own banner.
    let meta = tmdb();
    let r = tmdb_rig("", dune_page()?, None, &meta)?;
    let s = start(&r, "dune part two", Authorisation::Asked).await?;
    assert!(
        !s.banners.iter().any(|b| b.starts_with("using ")),
        "{:?}",
        s.banners
    );
    let llm: Arc<dyn LlmClient> = Arc::new(suggesting(&["dune part two"]));
    let r = tmdb_rig("", dune_page()?, Some(llm), &meta)?;
    let s = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(
        !s.banners.iter().any(|b| b.starts_with("using ")),
        "{:?}",
        s.banners
    );
    Ok(())
}

/// A rig with the history at `db`, over `meta`.
fn history_rig(meta: &Arc<FakeTmdb>, db: &Path) -> Result<Rig, Box<dyn Error>> {
    let mut r = tmdb_rig("", dune_page()?, None, meta)?;
    r.app = r.app.with_history(History::open(db)?);
    Ok(r)
}

#[tokio::test]
async fn history_knows_a_film_by_its_words_whichever_spelling_downloaded_it() -> TestResult {
    let db_dir = tempfile::tempdir()?;
    let db = db_dir.path().join("history.sqlite");
    for (first, second) in [
        (Arc::new(FakeTmdb::failing()), tmdb()),
        (tmdb(), Arc::new(FakeTmdb::failing())),
    ] {
        let _ = std::fs::remove_file(&db);
        // Downloaded under one spelling (`Dune Part Two` or `Dune: Part Two`)...
        let r = history_rig(&first, &db)?;
        let mut s = start(&r, "dune part two", Authorisation::Asked).await?;
        r.app.act(&mut s, Action::Pick(0), noop()).await?;
        assert!(matches!(s.state, State::Done(_)));
        // ... and asked for again under the other.
        let r = history_rig(&second, &db)?;
        let mut s = start(&r, "dune part two", Authorisation::Asked).await?;
        assert!(s.previous.is_some(), "the earlier download is found");
        r.app.act(&mut s, Action::Pick(0), noop()).await?;
        assert_eq!(r.transport.fetches(), 0, "nothing downloads");
    }
    Ok(())
}

#[tokio::test]
async fn after_a_swap_an_undated_film_takes_its_year_from_rows_read_under_its_own_title()
-> TestResult {
    let undated = MovieMatch {
        year: None,
        ..dune_match()
    };
    let meta = Arc::new(FakeTmdb::with_movies(vec![(
        "dune part two",
        vec![undated],
    )]));
    let llm: Arc<dyn LlmClient> = Arc::new(suggesting(&["dune part two"]));
    let r = tmdb_rig("", dune_page()?, Some(llm), &meta)?;
    let mut s = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(s.title_swapped());
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(s.state, State::Done(tmdb_path(&r)));
    Ok(())
}

#[tokio::test]
async fn a_film_suggested_twice_is_listed_once() -> TestResult {
    let dune = MovieMatch {
        released: true,
        tmdb_id: 1,
        title: "Dune".to_owned(),
        year: Some(2021),
        popularity: 10.0,
        runtime_mins: None,
    };
    let meta = Arc::new(FakeTmdb::with_movies(vec![
        ("dune", vec![dune]),
        ("dune part two", vec![dune_match()]),
    ]));
    let llm = Arc::new(suggesting(&["dune part two", "dune-part-two", "dune"]));
    let r = tmdb_rig("", dune_page()?, Some(llm), &meta)?;
    let s = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(
        s.banners.contains(&"also possible: Dune (2021)".to_owned()),
        "{:?}",
        s.banners
    );
    Ok(())
}

// ---- G-08 round 2: a year-differing row never wins clearly; history reads years loosely ----

fn dune_2021() -> MovieMatch {
    MovieMatch {
        released: true,
        tmdb_id: 3,
        title: "Dune".to_owned(),
        year: Some(2021),
        popularity: 50.0,
        runtime_mins: None,
    }
}

/// A page whose only row is a Dune labelled 1984.
fn only_1984() -> Result<SearchPage, Box<dyn Error>> {
    let mut page = dune_page()?;
    let mut row = page
        .rows
        .iter()
        .find(|r| r.name == KEBAB)
        .cloned()
        .ok_or("no Kebab row")?;
    row.name = "Dune.1984.2160p.MAX.WEB-DL.DDP5.1.H.265-GRP".to_owned();
    page.rows = vec![row];
    Ok(page)
}

#[tokio::test]
async fn a_year_differing_row_is_never_a_clear_winner_so_auto_and_yes_still_ask() -> TestResult {
    let auto = "[behaviour]\non_clear_winner = \"auto\"\n";
    let meta = Arc::new(FakeTmdb::with_movies(vec![("dune", vec![dune_2021()])]));
    for auth in [Authorisation::PreAuthorised, Authorisation::Asked] {
        let r = tmdb_rig(auto, only_1984()?, None, &meta)?;
        let mut s = start(&r, "dune", auth).await?;
        assert_eq!(s.state, State::Choosing, "{auth:?}");
        assert_eq!(r.transport.fetches(), 0, "{auth:?}: nothing starts");
        assert_eq!(s.preselected, None);
        assert_eq!(s.shortlist.len(), 1);
        r.app.act(&mut s, Action::Explain(0), noop()).await?;
        let why = s.explanation.clone().unwrap_or_default().join("\n");
        assert!(why.contains("year differs"), "{why}");
        assert!(!r.app.would_fetch_at_once(&s));
    }
    // The same row with the year it is labelled with is a clear winner, as before.
    let right = MovieMatch {
        year: Some(1984),
        ..dune_2021()
    };
    let meta = Arc::new(FakeTmdb::with_movies(vec![("dune", vec![right])]));
    let r = tmdb_rig(auto, only_1984()?, None, &meta)?;
    let s = start(&r, "dune", Authorisation::PreAuthorised).await?;
    assert!(matches!(s.state, State::Done(_)), "{:?}", s.state);
    Ok(())
}

#[tokio::test]
async fn history_finds_a_film_whose_typed_year_tmdb_later_fixed() -> TestResult {
    let db_dir = tempfile::tempdir()?;
    let db = db_dir.path().join("history.sqlite");
    for (first, text_first, second, text_second) in [
        (
            Arc::new(FakeTmdb::failing()),
            "dune part two 2023",
            tmdb(),
            "dune part two",
        ),
        (
            tmdb(),
            "dune part two",
            Arc::new(FakeTmdb::failing()),
            "dune part two 2023",
        ),
    ] {
        let _ = std::fs::remove_file(&db);
        let r = history_rig(&first, &db)?;
        let mut s = start(&r, text_first, Authorisation::Asked).await?;
        r.app.act(&mut s, Action::Pick(0), noop()).await?;
        assert!(matches!(s.state, State::Done(_)), "{text_first}");
        let r = history_rig(&second, &db)?;
        let mut s = start(&r, text_second, Authorisation::Asked).await?;
        assert!(s.previous.is_some(), "{text_first} then {text_second}");
        r.app.act(&mut s, Action::Pick(0), noop()).await?;
        assert_eq!(r.transport.fetches(), 0, "nothing downloads");
    }
    Ok(())
}

// ---- HTF-07: the full ladder in get ----------------------------------------------------------

mod full_ladder {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use async_trait::async_trait;
    use usenaut_core::download::{FetchRequest, FetchedFile, Transport};
    use usenaut_core::easynews::{FileType, SearchBackend, SearchQuery};
    use usenaut_core::error::Result as CoreResult;
    use usenaut_core::ladder::{Provenance, Step};
    use usenaut_core::metadata::{AltTitle, Episode, FilmFacts, ShowMatch};
    use usenaut_core::prefs::Bar;

    use super::*;

    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const STEP_1: &str = "transformers revenge of the fallen";
    const RUNTIME_SECS: u64 = 9000;
    const TRYIT: [&str; 3] = [
        "tryit.rar.movie.part1.rar",
        "tryit.rar.movie.part2.rar",
        "tryit.rar.movie.part3.rar",
    ];

    // ---- fakes -------------------------------------------------------------------------------

    /// Answers each `(query, kind)` with its rows and any other search with an empty page;
    /// records every search. A page's `downURL` names the search that made it.
    struct LadderSearch {
        routes: Vec<(String, FileType, Vec<Value>)>,
        calls: Mutex<Vec<(String, FileType)>>,
    }

    impl LadderSearch {
        fn new(video: Vec<(&str, Vec<Value>)>, archive: Vec<(&str, Vec<Value>)>) -> Self {
            let mut routes = Vec::new();
            for (q, rows) in video {
                routes.push((q.to_lowercase(), FileType::Video, rows));
            }
            for (q, rows) in archive {
                routes.push((q.to_lowercase(), FileType::Archive, rows));
            }
            Self {
                routes,
                calls: Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<(String, FileType)> {
            self.calls.lock().map(|c| c.clone()).unwrap_or_default()
        }
    }

    fn farm(text: &str, file_type: FileType) -> String {
        let kind = if file_type == FileType::Archive {
            "archive"
        } else {
            "video"
        };
        format!(
            "https://farm.invalid/{kind}/{}",
            text.to_lowercase().replace(' ', "-")
        )
    }

    #[async_trait]
    impl SearchBackend for LadderSearch {
        async fn search(&self, q: &SearchQuery) -> CoreResult<SearchPage> {
            if let Ok(mut calls) = self.calls.lock() {
                calls.push((q.text.clone(), q.file_type));
            }
            let wanted = q.text.to_lowercase();
            let rows = self
                .routes
                .iter()
                .find(|(query, t, _)| *query == wanted && *t == q.file_type)
                .map(|(_, _, rows)| rows.clone())
                .unwrap_or_default();
            let n = rows.len();
            serde_json::from_value(json!({
                "sid": "s", "results": n, "numPages": 1, "page": 1, "perPage": 250,
                "returned": n, "downURL": farm(&q.text, q.file_type), "dlFarm": "auto",
                "dlPort": 443, "data": rows,
            }))
            .map_err(|e| CoreError::EasynewsRequest {
                message: e.to_string(),
            })
        }
    }

    /// Records every fetch; serves a committed RAR volume's bytes when the file name is one,
    /// else four bytes. The first fetch of `stale_once` fails with a stale signature.
    struct LadderTransport {
        seen: Mutex<Vec<(String, String)>>,
        stale_once: Mutex<Option<String>>,
    }

    impl LadderTransport {
        fn urls(&self) -> Vec<String> {
            self.seen
                .lock()
                .map(|s| s.iter().map(|(u, _)| u.clone()).collect())
                .unwrap_or_default()
        }

        fn files(&self) -> Vec<String> {
            self.seen
                .lock()
                .map(|s| s.iter().map(|(_, f)| f.clone()).collect())
                .unwrap_or_default()
        }
    }

    #[async_trait]
    impl Transport for LadderTransport {
        async fn fetch(
            &self,
            req: FetchRequest,
            _progress: ProgressSink,
        ) -> CoreResult<FetchedFile> {
            if let Ok(mut seen) = self.seen.lock() {
                seen.push((req.url.expose().to_owned(), req.file_name.clone()));
            }
            let stale = self
                .stale_once
                .lock()
                .ok()
                .and_then(|mut s| s.take_if(|f| *f == req.file_name));
            if stale.is_some() {
                return Err(CoreError::AuthOrStaleSig);
            }
            let from = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/rar")
                .join(&req.file_name);
            let bytes = std::fs::read(from).unwrap_or_else(|_| b"fake".to_vec());
            let io = |path: &Path| {
                let path = path.to_path_buf();
                move |source| CoreError::Io { path, source }
            };
            std::fs::create_dir_all(&req.dest_dir).map_err(io(&req.dest_dir))?;
            let path = req.dest_dir.join(&req.file_name);
            std::fs::write(&path, &bytes).map_err(io(&path))?;
            Ok(FetchedFile {
                path,
                bytes: bytes.len() as u64,
            })
        }
    }

    /// A TMDB that knows one film, with its facts, and counts the questions it is asked.
    struct LadderMeta {
        movie: MovieMatch,
        facts: FilmFacts,
        finds: AtomicUsize,
        facts_asked: AtomicUsize,
        /// Set to make `film_facts` fail, as TMDB does when its details are down.
        facts_fail: AtomicBool,
    }

    #[async_trait]
    impl MetadataProvider for LadderMeta {
        async fn find_show(&self, _: &str, _: Option<u16>) -> CoreResult<Vec<ShowMatch>> {
            Ok(Vec::new())
        }
        async fn episodes(&self, _: u32, _: u32) -> CoreResult<Vec<Episode>> {
            Ok(Vec::new())
        }
        async fn seasons(&self, _: u32) -> CoreResult<Vec<u32>> {
            Ok(Vec::new())
        }
        async fn latest_aired_season(&self, _: u32) -> CoreResult<Option<u32>> {
            Ok(None)
        }
        async fn find_movie(&self, _: &str, _: Option<u16>) -> CoreResult<Option<Vec<MovieMatch>>> {
            self.finds.fetch_add(1, Ordering::SeqCst);
            Ok(Some(vec![self.movie.clone()]))
        }
        async fn film_facts(&self, _: u32) -> CoreResult<Option<FilmFacts>> {
            self.facts_asked.fetch_add(1, Ordering::SeqCst);
            if self.facts_fail.load(Ordering::SeqCst) {
                return Err(CoreError::Unsupported {
                    what: "tmdb details are down".to_owned(),
                });
            }
            Ok(Some(self.facts.clone()))
        }
    }

    fn film(
        title: &str,
        year: u16,
        runtime: Option<u32>,
        alternatives: &[&str],
    ) -> Arc<LadderMeta> {
        Arc::new(LadderMeta {
            movie: MovieMatch {
                released: true,
                tmdb_id: 8373,
                title: title.to_owned(),
                year: Some(year),
                popularity: 1.0,
                runtime_mins: runtime,
            },
            facts: FilmFacts {
                tmdb_id: 8373,
                title: title.to_owned(),
                year: Some(year),
                runtime_mins: runtime,
                imdb_id: None,
                original_title: title.to_owned(),
                original_language: "en".to_owned(),
                alternative_titles: alternatives
                    .iter()
                    .map(|t| AltTitle {
                        country: "US".to_owned(),
                        title: (*t).to_owned(),
                    })
                    .collect(),
                collection: Vec::new(),
            },
            finds: AtomicUsize::new(0),
            facts_asked: AtomicUsize::new(0),
            facts_fail: AtomicBool::new(false),
        })
    }

    fn rotf() -> Arc<LadderMeta> {
        film(
            "Transformers: Revenge of the Fallen",
            2009,
            Some(150),
            &["Transformers 2"],
        )
    }

    // ---- rows --------------------------------------------------------------------------------

    fn video(name: &str, hash: &str, gib: f64, runtime: Option<u64>, width: u32) -> Value {
        let mut row = json!({
            "hash": hash, "fn": name, "extension": ".mkv",
            "rawSize": (gib * GIB) as u64,
            "xres": width, "yres": width * 9 / 16, "alangs": ["eng"], "sig": "s",
            "passwd": false, "virus": false, "type": "VIDEO",
        });
        if let Some(secs) = runtime {
            row["runtime"] = json!(secs);
        }
        row
    }

    fn junk() -> Value {
        video(
            "Transformers.Revenge.of.the.Fallen.2009.480p.DVDRip.XviD-GRP",
            "junk",
            1.4,
            Some(RUNTIME_SECS),
            640,
        )
    }

    fn weak_two() -> Value {
        video(
            "Transformers.2.2009.480p.DVDRip.XviD-GRP",
            "weak-two",
            1.4,
            Some(RUNTIME_SECS),
            640,
        )
    }

    fn good_row() -> Value {
        video(
            "Transformers.Revenge.of.the.Fallen.2009.1080p.WEB-DL.x264-GRP",
            "good",
            9.0,
            Some(RUNTIME_SECS),
            1920,
        )
    }

    /// The volumes of one RAR set, `total_gib` in all; the first volume's hash is `<name>-0`.
    fn set_rows(name: &str, volumes: usize, total_gib: f64) -> Vec<Value> {
        (0..volumes)
            .map(|i| {
                let ext = if i == 0 {
                    ".rar".to_owned()
                } else {
                    format!(".r{:02}", i - 1)
                };
                archive_row(
                    name,
                    &ext,
                    &format!("{name}-{i}"),
                    (total_gib * GIB / volumes as f64) as u64,
                )
            })
            .collect()
    }

    fn archive_row(name: &str, ext: &str, hash: &str, size: u64) -> Value {
        json!({
            "hash": hash, "fn": name, "extension": ext, "rawSize": size,
            "runtime": 0, "xres": 0, "yres": 0, "vcodec": "NONE", "alangs": null,
            "passwd": false, "virus": false, "poster": "poster@example.com",
            "subject": format!("\"{name}{ext}\" yEnc (1/1)"), "ts": 1_700_000_000,
            "type": "ARCHIVE", "sig": "s",
        })
    }

    /// The three volumes of the committed RAR5 set `tryit.rar.movie`, as the real sizes.
    fn tryit_volumes() -> Result<Vec<Value>, Box<dyn Error>> {
        TRYIT
            .iter()
            .map(|file| {
                let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/rar")
                    .join(file);
                let size = std::fs::metadata(p)?.len();
                let (name, ext) = file.rsplit_once('.').ok_or("no extension")?;
                Ok(archive_row(
                    name,
                    &format!(".{ext}"),
                    &format!("hash-{file}"),
                    size,
                ))
            })
            .collect()
    }

    // ---- the rig -----------------------------------------------------------------------------

    struct LRig {
        app: Usenaut,
        search: Arc<LadderSearch>,
        transport: Arc<LadderTransport>,
        meta: Arc<LadderMeta>,
        tmp: tempfile::TempDir,
    }

    fn lrig(
        extra: &str,
        search: LadderSearch,
        meta: Arc<LadderMeta>,
        llm: Option<Arc<dyn LlmClient>>,
        stale_once: Option<&str>,
    ) -> Result<LRig, Box<dyn Error>> {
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
            indexer_api_key: None,
        };
        let search = Arc::new(search);
        let transport = Arc::new(LadderTransport {
            seen: Mutex::new(Vec::new()),
            stale_once: Mutex::new(stale_once.map(str::to_owned)),
        });
        let app = Usenaut::new(
            config,
            secrets,
            VideoPrefs::defaults()?,
            Deps {
                search: search.clone(),
                transport: transport.clone(),
                clock: Arc::new(FakeClock::new(1)),
                home: tmp.path().join("home"),
                llm,
                metadata: meta.clone(),
            },
        )
        .with_bar(Some(Bar::P1080));
        Ok(LRig {
            app,
            search,
            transport,
            meta,
            tmp,
        })
    }

    async fn begin(r: &LRig, text: &str, auth: Authorisation) -> Result<Session, Box<dyn Error>> {
        Ok(r.app.start_get(text, auth, noop()).await?.into_session()?)
    }

    fn steps_of(s: &Session) -> Vec<&str> {
        s.steps().iter().map(|r| r.step.as_str()).collect()
    }

    fn index_of(s: &Session, hash: &str) -> Result<usize, Box<dyn Error>> {
        s.shortlist
            .iter()
            .position(|c| c.candidate.row.hash == hash)
            .ok_or_else(|| format!("no {hash} in {:?}", names(s)).into())
    }

    fn phrases(list: &[&str]) -> Arc<dyn LlmClient> {
        let answer = json!({ "phrases": list });
        Arc::new(FakeLlm::new(move |call| {
            if call.schema_name == "title_phrases" {
                Ok(answer.clone())
            } else {
                Err(fake_llm::unreachable_error())
            }
        }))
    }

    // ---- the tests ---------------------------------------------------------------------------

    #[tokio::test]
    async fn widening_a_film_cap_keeps_the_move_as_the_source_of_a_dropped_row() -> TestResult {
        let name = "Test.Movie.2024.1080p.WEB-DL.H264-Alpha";
        let query = "test movie 2024";
        let search = LadderSearch::new(
            vec![(
                query,
                vec![
                    video(name, "above-starting-cap", 9.0, Some(6000), 1920),
                    video(
                        "Test.Movie.2024.720p.WEB-DL.H264-Beta",
                        "within-starting-cap",
                        5.0,
                        Some(6000),
                        1280,
                    ),
                ],
            )],
            vec![],
        );
        let model = Arc::new(FakeLlm::new(|call| match call.schema_name.as_str() {
            "request" => Ok(
                json!({"kind":"Movie","title":"test movie","latest_season":false,
                "overrides":{"max_resolution":"720p","max_size_gb":null,"exclude_resolutions":[],"bar":null}}),
            ),
            "title_phrases" => Ok(json!({"phrases":["unused alternate"]})),
            "next_move" => Ok(
                json!({"move":"m1", "reason":"try the film with its year","question":"","options":[]}),
            ),
            _ => Err(fake_llm::unreachable_error()),
        }));
        let r = lrig(
            "[behaviour]\nmax_agent_steps=1",
            search,
            film("Test Movie", 2024, Some(100), &[]),
            Some(model),
            Some("Test Movie (2024).mkv"),
        )?;
        let mut session = begin(&r, "test movie but max 720p", Authorisation::Asked).await?;
        assert_eq!(session.shortlist.len(), 1, "{:?}", r.search.calls());
        assert_eq!(
            session.shortlist[0].candidate.row.hash,
            "within-starting-cap"
        );
        r.app
            .act(&mut session, Action::Refine("max 1080p".into()), noop())
            .await?;
        let index = index_of(&session, "above-starting-cap")?;
        assert!(
            matches!(session.provenance(index), Some(Provenance::Inkling { step: 1, query: found }) if found == query)
        );
        r.app.act(&mut session, Action::Pick(index), noop()).await?;
        let urls = r.transport.urls();
        assert_eq!(urls.len(), 2);
        assert!(
            urls.iter()
                .all(|url| url.starts_with(&farm(query, FileType::Video)))
        );
        assert_eq!(
            r.search
                .calls()
                .iter()
                .filter(|(q, t)| q == query && *t == FileType::Video)
                .count(),
            2
        );
        Ok(())
    }

    #[tokio::test]
    async fn widening_a_film_cap_keeps_the_move_that_found_the_archive_volumes() -> TestResult {
        let set = "Test.Movie.2024.1080p.WEB-DL.H264-Archive";
        let query = "test movie 2024";
        let search = LadderSearch::new(
            vec![(
                "test movie",
                vec![video(
                    "Test.Movie.2024.720p.WEB-DL.H264-Beta",
                    "within-starting-cap",
                    5.0,
                    Some(6000),
                    1280,
                )],
            )],
            vec![(query, set_rows(set, 3, 9.0))],
        );
        let model = Arc::new(FakeLlm::new(|call| match call.schema_name.as_str() {
            "request" => Ok(
                json!({"kind":"Movie","title":"test movie","latest_season":false,
                "overrides":{"max_resolution":"720p","max_size_gb":null,"exclude_resolutions":[],"bar":null}}),
            ),
            "title_phrases" => Ok(json!({"phrases":["unused alternate"]})),
            "next_move" => {
                let ids = call.schema["properties"]["move"]["enum"]
                    .as_array()
                    .ok_or_else(fake_llm::unreachable_error)?;
                Ok(
                    json!({"move":ids[ids.len()-2], "reason":"check archive sets","question":"","options":[]}),
                )
            }
            _ => Err(fake_llm::unreachable_error()),
        }));
        let r = lrig(
            "[behaviour]\nmax_agent_steps=1",
            search,
            film("Test Movie", 2024, Some(100), &[]),
            Some(model),
            None,
        )?;
        let mut session = begin(&r, "test movie but max 720p", Authorisation::Asked).await?;
        assert_eq!(session.shortlist.len(), 1);
        r.app
            .act(&mut session, Action::Refine("max 1080p".into()), noop())
            .await?;
        let index = index_of(&session, &format!("{set}-0"))?;
        assert!(
            matches!(session.provenance(index), Some(Provenance::Inkling { step: 1, query: found }) if found == query)
        );
        assert_eq!(
            session.shortlist[index]
                .candidate
                .archive
                .as_ref()
                .map(|s| s.volumes.len()),
            Some(3)
        );
        Ok(())
    }

    #[tokio::test]
    async fn the_shortlist_mixes_video_rows_and_sets_and_nothing_meeting_the_bar_still_shows_it()
    -> TestResult {
        let r = lrig(
            "",
            LadderSearch::new(
                vec![(STEP_1, vec![junk()])],
                vec![(
                    STEP_1,
                    set_rows(
                        "Transformers.Revenge.of.the.Fallen.2009.WEB-DL.x264-GRP",
                        3,
                        5.0,
                    ),
                )],
            ),
            rotf(),
            None,
            None,
        )?;
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::Asked,
        )
        .await?;
        assert_eq!(s.state, State::Choosing);
        let sets = s
            .shortlist
            .iter()
            .filter(|c| c.candidate.archive.is_some())
            .count();
        assert_eq!((sets, s.shortlist.len() - sets), (1, 1), "{:?}", names(&s));
        assert_eq!(steps_of(&s), ["1", "2a", "2a", "3"]);
        assert_eq!(
            s.bar_report().lines()[0],
            "nothing meets your 1080p bar",
            "the shortlist is still shown, with the bar's verdict"
        );
        let at = s
            .shortlist
            .iter()
            .position(|c| c.candidate.archive.is_some())
            .ok_or("no set")?;
        assert_eq!(
            s.provenance(at).map(Provenance::kind),
            Some("archive"),
            "a set says it came from an archive search"
        );
        assert!(!s.unchecked(at));
        Ok(())
    }

    #[tokio::test]
    async fn picking_a_set_unpacks_it_from_the_page_and_query_that_found_it() -> TestResult {
        // The film's short title plus its year (`tryit rar movie 2009`) finds a video row, and
        // the archive search for that query finds the set: its own name is no title of the film.
        let meta = film("Tryit Rar Movie: The Sequel", 2009, None, &[]);
        let r = lrig(
            "",
            LadderSearch::new(
                vec![(
                    "tryit rar movie 2009",
                    vec![video(
                        "Tryit.Rar.Movie.2009.480p.DVDRip.XviD-GRP",
                        "tryit-video",
                        1.4,
                        None,
                        640,
                    )],
                )],
                vec![("tryit rar movie 2009", tryit_volumes()?)],
            ),
            meta,
            None,
            None,
        )?;
        let mut s = begin(&r, "tryit rar movie the sequel", Authorisation::Asked).await?;
        let at = index_of(&s, "hash-tryit.rar.movie.part1.rar")?;
        assert!(s.shortlist[at].candidate.archive.is_some());
        let before = r.search.calls().len();
        r.app.act(&mut s, Action::Pick(at), noop()).await?;
        let State::Done(path) = &s.state else {
            return Err(format!("expected Done, got {:?}", s.state).into());
        };
        assert_eq!(
            std::fs::read(path)?,
            (0..262_144_u64)
                .map(|i| (i % 251) as u8)
                .collect::<Vec<u8>>()
        );
        assert_eq!(r.transport.files(), TRYIT.map(str::to_owned).to_vec());
        assert!(
            r.transport
                .urls()
                .iter()
                .all(|u| u.starts_with("https://farm.invalid/archive/tryit-rar-movie-2009/")),
            "{:?}",
            r.transport.urls()
        );
        assert_eq!(
            r.search.calls().len(),
            before,
            "no stale sig, no new search"
        );
        assert!(!r.tmp.path().join("movies/.usenaut-partial").exists());
        Ok(())
    }

    #[tokio::test]
    async fn a_stale_sig_on_a_set_searches_its_archive_query_again_not_step_1s() -> TestResult {
        let meta = film("Tryit Rar Movie: The Sequel", 2009, None, &[]);
        let r = lrig(
            "",
            LadderSearch::new(
                vec![(
                    "tryit rar movie 2009",
                    vec![video(
                        "Tryit.Rar.Movie.2009.480p.DVDRip.XviD-GRP",
                        "tryit-video",
                        1.4,
                        None,
                        640,
                    )],
                )],
                vec![("tryit rar movie 2009", tryit_volumes()?)],
            ),
            meta,
            None,
            Some(TRYIT[0]),
        )?;
        let mut s = begin(&r, "tryit rar movie the sequel", Authorisation::Asked).await?;
        let at = index_of(&s, "hash-tryit.rar.movie.part1.rar")?;
        let before = r.search.calls().len();
        r.app.act(&mut s, Action::Pick(at), noop()).await?;
        assert!(matches!(s.state, State::Done(_)), "{:?}", s.state);
        assert_eq!(
            r.search.calls()[before..],
            [("tryit rar movie 2009".to_owned(), FileType::Archive)],
            "the set's own query, for archives"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_row_found_by_2a_downloads_from_2as_page_and_one_found_by_step_1_from_step_1s()
    -> TestResult {
        let r = lrig(
            "",
            LadderSearch::new(
                vec![
                    (STEP_1, vec![junk()]),
                    ("transformers 2 2009", vec![weak_two()]),
                ],
                vec![],
            ),
            rotf(),
            None,
            None,
        )?;
        let mut s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::Asked,
        )
        .await?;
        let two = index_of(&s, "weak-two")?;
        r.app.act(&mut s, Action::Pick(two), noop()).await?;
        let urls = r.transport.urls();
        assert_eq!(urls.len(), 1);
        assert!(
            urls[0].starts_with("https://farm.invalid/video/transformers-2-2009/"),
            "{}",
            urls[0]
        );

        let r = lrig(
            "",
            LadderSearch::new(
                vec![
                    (STEP_1, vec![junk()]),
                    ("transformers 2 2009", vec![weak_two()]),
                ],
                vec![],
            ),
            rotf(),
            None,
            None,
        )?;
        let mut s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::Asked,
        )
        .await?;
        let one = index_of(&s, "junk")?;
        r.app.act(&mut s, Action::Pick(one), noop()).await?;
        assert!(
            r.transport.urls()[0]
                .starts_with("https://farm.invalid/video/transformers-revenge-of-the-fallen/"),
            "{:?}",
            r.transport.urls()
        );
        Ok(())
    }

    const AUTO: &str = "[behaviour]\non_clear_winner = \"auto\"\n";
    const BELOW: &str = "--yes ignored: the best pick is below your 1080p bar";

    #[tokio::test]
    async fn yes_takes_a_clear_winner_only_when_it_meets_the_bar() -> TestResult {
        // One row, 480p: a clear winner, but not at the 1080p bar.
        let r = lrig(
            AUTO,
            LadderSearch::new(vec![(STEP_1, vec![junk()])], vec![]),
            rotf(),
            None,
            None,
        )?;
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::PreAuthorised,
        )
        .await?;
        assert_eq!(s.state, State::Choosing);
        assert_eq!(r.transport.urls().len(), 0, "nothing downloads");
        assert!(s.banners.contains(&BELOW.to_owned()), "{:?}", s.banners);
        assert_eq!(s.shortlist.len(), 1, "it is asked, with the shortlist");
        assert!(s.yes_explained());

        // The same at the bar downloads, and says nothing of --yes.
        let r = lrig(
            AUTO,
            LadderSearch::new(vec![(STEP_1, vec![good_row()])], vec![]),
            rotf(),
            None,
            None,
        )?;
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::PreAuthorised,
        )
        .await?;
        assert!(matches!(s.state, State::Done(_)), "{:?}", s.state);
        assert_eq!(r.transport.urls().len(), 1);
        assert!(!s.banners.iter().any(|b| b.starts_with("--yes ignored")));
        assert!(!s.yes_explained());

        // Nobody said yes: no note, and no download.
        let r = lrig(
            AUTO,
            LadderSearch::new(vec![(STEP_1, vec![junk()])], vec![]),
            rotf(),
            None,
            None,
        )?;
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::Asked,
        )
        .await?;
        assert!(!s.banners.contains(&BELOW.to_owned()));
        assert_eq!(r.transport.urls().len(), 0);
        Ok(())
    }

    #[tokio::test]
    async fn an_llm_phrase_row_with_no_runtime_is_never_preselected_nor_the_clear_winner()
    -> TestResult {
        let unchecked = video("ROTF.2009.1080p.WEB-DL.x264-GRP", "rotf", 9.0, None, 1920);
        let r = lrig(
            AUTO,
            LadderSearch::new(
                vec![(STEP_1, vec![junk()]), ("rotf 2009", vec![unchecked])],
                vec![],
            ),
            rotf(),
            Some(phrases(&["rotf 2009"])),
            None,
        )?;
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::PreAuthorised,
        )
        .await?;
        assert_eq!(steps_of(&s).iter().filter(|x| **x == "2b").count(), 1);
        let top = &s.shortlist[0];
        assert_eq!(top.candidate.row.hash, "rotf", "it outscores the 480p row");
        assert!(s.unchecked(0));
        assert!(!s.unchecked(index_of(&s, "junk")?));
        assert_eq!(s.preselected, None);
        assert_eq!(
            s.state,
            State::Choosing,
            "not even --yes with auto takes it"
        );
        assert_eq!(r.transport.urls().len(), 0);
        assert!(matches!(
            s.provenance(0),
            Some(Provenance::LlmPhrase(q)) if q == "rotf 2009"
        ));
        Ok(())
    }

    #[tokio::test]
    async fn the_film_is_resolved_once_and_its_facts_fetched_once_however_far_the_ladder_climbs()
    -> TestResult {
        let r = lrig(
            "",
            LadderSearch::new(
                vec![(STEP_1, vec![junk()]), ("rotf 2009", vec![weak_two()])],
                vec![],
            ),
            rotf(),
            Some(phrases(&["rotf 2009"])),
            None,
        )?;
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::Asked,
        )
        .await?;
        assert!(steps_of(&s).contains(&"2b") && steps_of(&s).contains(&"3"));
        assert_eq!(r.meta.finds.load(Ordering::SeqCst), 1);
        assert_eq!(r.meta.facts_asked.load(Ordering::SeqCst), 1);
        assert_eq!(
            r.search.calls()[0],
            (STEP_1.to_owned(), FileType::Video),
            "step 1 searches TMDB's canonical title"
        );
        Ok(())
    }

    #[tokio::test]
    async fn max_step_title_is_todays_single_search() -> TestResult {
        let r = lrig(
            "",
            LadderSearch::new(vec![(STEP_1, vec![junk()])], vec![]),
            rotf(),
            None,
            None,
        )?;
        let app = r.app.with_max_step(Step::Title);
        let s = app
            .start_get(
                "transformers revenge of the fallen",
                Authorisation::Asked,
                noop(),
            )
            .await?
            .into_session()?;
        assert_eq!(steps_of(&s), ["1"]);
        assert_eq!(
            r.search.calls(),
            [(STEP_1.to_owned(), FileType::Video)],
            "one search"
        );
        Ok(())
    }

    // ---- HTF-07 fix round ----------------------------------------------------------------------

    fn seed_rotf(db: &Path) -> TestResult {
        History::open(db)?.record_download(&DownloadRecord {
            at: "2026-11-01 20:15".to_owned(),
            choice: None,
            kind: MediaKind::Movie,
            title: "Transformers: Revenge of the Fallen".to_owned(),
            year: Some(2009),
            season: None,
            episode: None,
            path: PathBuf::from("/old/Transformers Revenge of the Fallen (2009).mkv"),
            size: 1,
            release: "Transformers.old.mkv".to_owned(),
            group: None,
            score: 1,
            breakdown: Vec::new(),
        })?;
        Ok(())
    }

    #[tokio::test]
    async fn a_below_bar_pick_says_so_even_when_an_earlier_download_asks_first() -> TestResult {
        let mut r = lrig(
            AUTO,
            LadderSearch::new(vec![(STEP_1, vec![junk()])], vec![]),
            rotf(),
            None,
            None,
        )?;
        let db = r.tmp.path().join("history.sqlite");
        seed_rotf(&db)?;
        r.app = r.app.with_history(History::open(&db)?);
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::PreAuthorised,
        )
        .await?;
        assert!(s.previous.is_some(), "the earlier download is found");
        assert!(s.banners.contains(&BELOW.to_owned()), "{:?}", s.banners);
        assert!(s.yes_explained());
        assert!(
            !r.app.would_fetch_at_once(&s),
            "a pick below the bar is not made for an adapter either"
        );
        assert_eq!(r.transport.urls().len(), 0);

        // At the bar the same session would fetch at once, were it not for the earlier download.
        let mut r = lrig(
            AUTO,
            LadderSearch::new(vec![(STEP_1, vec![good_row()])], vec![]),
            rotf(),
            None,
            None,
        )?;
        let db = r.tmp.path().join("history.sqlite");
        seed_rotf(&db)?;
        r.app = r.app.with_history(History::open(&db)?);
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::PreAuthorised,
        )
        .await?;
        assert!(s.previous.is_some());
        assert!(!s.banners.contains(&BELOW.to_owned()), "{:?}", s.banners);
        assert!(r.app.would_fetch_at_once(&s));
        Ok(())
    }

    #[tokio::test]
    async fn a_film_whose_details_cannot_be_read_says_what_the_climb_lost() -> TestResult {
        let meta = rotf();
        meta.facts_fail.store(true, Ordering::SeqCst);
        let r = lrig(
            "",
            LadderSearch::new(vec![(STEP_1, vec![good_row()])], vec![]),
            meta,
            None,
            None,
        )?;
        let s = begin(
            &r,
            "transformers revenge of the fallen",
            Authorisation::Asked,
        )
        .await?;
        let said = "metadata unavailable: TMDB's alternative titles could not be read, \
                    variants use the film's title only";
        assert_eq!(
            s.banners.iter().filter(|b| b.as_str() == said).count(),
            1,
            "{:?}",
            s.banners
        );
        assert!(
            !s.banners
                .iter()
                .any(|b| b == "metadata unavailable: names from the request"),
            "the names come from TMDB here: {:?}",
            s.banners
        );
        assert_eq!(steps_of(&s), ["1"]);
        Ok(())
    }

    #[tokio::test]
    async fn step_1_searches_the_title_tmdb_gave_not_the_typo_typed() -> TestResult {
        let r = lrig(
            "",
            LadderSearch::new(vec![(STEP_1, vec![good_row()])], vec![]),
            rotf(),
            None,
            None,
        )?;
        let s = begin(
            &r,
            "transformers revenge of the falen",
            Authorisation::Asked,
        )
        .await?;
        assert_eq!(
            r.search.calls().first(),
            Some(&(STEP_1.to_owned(), FileType::Video)),
            "{:?}",
            r.search.calls()
        );
        assert_eq!(steps_of(&s), ["1"]);
        Ok(())
    }

    #[tokio::test]
    async fn each_volume_of_a_set_is_fetched_and_retried_from_the_search_that_returned_it()
    -> TestResult {
        // Parts 1 and 2 come back for the step-1 text, and all three for the variant; part 3 is
        // returned only by the variant's archive search.
        let volumes = tryit_volumes()?;
        let meta = film("Tryit Rar Movie: The Sequel", 2009, None, &[]);
        let r = lrig(
            "",
            LadderSearch::new(
                vec![(
                    "tryit rar movie 2009",
                    vec![video(
                        "Tryit.Rar.Movie.2009.480p.DVDRip.XviD-GRP",
                        "tryit-video",
                        1.4,
                        None,
                        640,
                    )],
                )],
                vec![
                    ("tryit rar movie the sequel", volumes[..2].to_vec()),
                    ("tryit rar movie 2009", volumes.clone()),
                ],
            ),
            meta,
            None,
            Some(TRYIT[2]),
        )?;
        let mut s = begin(&r, "tryit rar movie the sequel", Authorisation::Asked).await?;
        let at = index_of(&s, "hash-tryit.rar.movie.part1.rar")?;
        let before = r.search.calls().len();
        r.app.act(&mut s, Action::Pick(at), noop()).await?;
        assert!(matches!(s.state, State::Done(_)), "{:?}", s.state);
        assert_eq!(
            r.search.calls()[before..],
            [("tryit rar movie 2009".to_owned(), FileType::Archive)],
            "part 3's own query, for archives, not the first volume's"
        );
        let urls = r.transport.urls();
        assert!(
            urls[0].starts_with("https://farm.invalid/archive/tryit-rar-movie-the-sequel/"),
            "{urls:?}"
        );
        assert!(
            urls[2].starts_with("https://farm.invalid/archive/tryit-rar-movie-2009/"),
            "{urls:?}"
        );
        Ok(())
    }
}

// ---- TP-09: the nudge ----

/// Two earlier overrides that, with the pick of row 1 over the top row, make three.
fn seed_two_overrides_like(db: &Path, picked: &str, top: &str) -> TestResult {
    let h = History::open(db)?;
    for n in 1..=2 {
        let row = |name: &str| usenaut_core::history::ShownRow {
            name: name.to_owned(),
            score: 50,
        };
        h.record_choice(&usenaut_core::history::ChoiceRecord {
            at: format!("2026-12-0{n} 10:00"),
            request: "earlier".to_owned(),
            shown: vec![row(top), row(picked)],
            picked_rank: 1,
            overrode: true,
            top: row(top),
            margin: Some(1),
            clear_winner: false,
            on_clear_winner: usenaut_core::config::OnClearWinner::Ask,
            authorisation: Authorisation::Asked,
            picked_by: PickedBy::Typed,
        })?;
    }
    Ok(())
}

fn notes_into(r: Rig) -> (Rig, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let Rig {
        app,
        search,
        transport,
        tmp,
    } = r;
    let app = app.with_notes(Arc::new(move |line| {
        if let Ok(mut lines) = sink.lock() {
            lines.push(line);
        }
    }));
    (
        Rig {
            app,
            search,
            transport,
            tmp,
        },
        seen,
    )
}

fn noticed(seen: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    seen.lock()
        .map(|l| {
            l.iter()
                .filter(|n| n.starts_with("Usenaut noticed:"))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_get_whose_override_completes_a_pattern_sends_the_nudge_exactly_once() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    let (r, seen) = notes_into(r);
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let (top, picked) = (names(&s)[0].to_owned(), names(&s)[1].to_owned());
    seed_two_overrides_like(&db, &picked, &top)?;
    assert!(noticed(&seen).is_empty(), "nothing before the pick");
    r.app.act(&mut s, Action::Pick(1), noop()).await?;
    assert!(matches!(s.state, State::Done(_)));
    let got = noticed(&seen);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].contains("3 times you picked"), "{}", got[0]);
    assert!(got[0].ends_with("See: usenaut prefs suggest"), "{}", got[0]);
    Ok(())
}

#[tokio::test]
async fn a_get_that_is_not_an_override_sends_no_nudge() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    let (r, seen) = notes_into(r);
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let (top, picked) = (names(&s)[0].to_owned(), names(&s)[1].to_owned());
    seed_two_overrides_like(&db, &picked, &top)?;
    // The pattern already stands (four overrides): only a get that overrides says so.
    seed_two_overrides_like(&db, &picked, &top)?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert!(matches!(s.state, State::Done(_)));
    assert!(noticed(&seen).is_empty(), "{:?}", seen.lock());
    Ok(())
}

#[tokio::test]
async fn a_rejected_suggestion_is_not_nudged() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    let (r, seen) = notes_into(r);
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let (top, picked) = (names(&s)[0].to_owned(), names(&s)[1].to_owned());
    seed_two_overrides_like(&db, &picked, &top)?;
    let h = History::open(&db)?;
    for key in [
        "codec:h264>hevc",
        "codec:h264>av1",
        "codec:hevc>av1",
        "codec:av1>hevc",
        "resolution:1080p>2160p",
        "resolution:720p>2160p",
        "resolution:720p>1080p",
    ] {
        h.record_verdict(key, usenaut_core::history::Verdict::Rejected)?;
    }
    r.app.act(&mut s, Action::Pick(1), noop()).await?;
    assert!(matches!(s.state, State::Done(_)));
    assert!(noticed(&seen).is_empty(), "{:?}", seen.lock());
    Ok(())
}

#[tokio::test]
async fn a_history_that_cannot_be_read_still_gets_the_file_and_no_note() -> TestResult {
    let (r, db) = hist_rig("", dune_page()?, Vec::new())?;
    let (r, seen) = notes_into(r);
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    drop_tables(&db, &["suggestions"])?;
    r.app.act(&mut s, Action::Pick(1), noop()).await?;
    assert!(matches!(s.state, State::Done(_)), "{:?}", s.state);
    assert!(noticed(&seen).is_empty());
    Ok(())
}

#[tokio::test]
async fn title_rescue_does_not_search_the_original_title_again() -> TestResult {
    let meta = tmdb();
    let llm = Arc::new(suggesting(&["The Dune: Prat Two", "dune part two"]));
    let r = tmdb_rig("", dune_page()?, Some(llm), &meta)?;
    let session = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(
        session.banners.contains(&SWAPPED.to_owned()),
        "{:?}",
        session.banners
    );
    assert_eq!(
        meta.queries(),
        [
            ("dune prat two".to_owned(), None),
            ("dune part two".to_owned(), None)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn title_rescue_chooses_the_first_released_exact_hit() -> TestResult {
    let released = dune_match();
    let future = MovieMatch {
        tmdb_id: 987_654,
        year: Some(2099),
        released: false,
        popularity: 999.0,
        runtime_mins: Some(60),
        ..released.clone()
    };
    let meta = Arc::new(FakeTmdb::with_movies(vec![(
        "dune part two",
        vec![future, released],
    )]));
    let llm = Arc::new(suggesting(&["dune part two"]));
    let r = tmdb_rig("", dune_page()?, Some(llm), &meta)?;
    let session = start(&r, "dune prat two", Authorisation::Asked).await?;
    assert!(
        session.banners.contains(&SWAPPED.to_owned()),
        "{:?}",
        session.banners
    );
    assert_eq!(session.listing().film_runtime, Some(167));
    assert_eq!(
        meta.queries(),
        [
            ("dune prat two".to_owned(), None),
            ("dune part two".to_owned(), None)
        ]
    );
    Ok(())
}

// governance: enforces DEC-2
#[tokio::test]
async fn control_film_move_prompt_reports_real_reading_history_and_first_search() -> TestResult {
    let mut page = dune_page()?;
    let row = page.rows.first_mut().ok_or("missing video fixture")?;
    row.name = "Dune.Part.Two.2024.1080p.WEB-DL.H264-KnownUploader".into();
    row.poster = "other@example.test".into();
    row.alangs = Some(vec!["eng".into()]);
    row.raw_size = 10 * 1024 * 1024 * 1024;
    row.xres = Some(1920);
    row.yres = Some(1080);
    row.runtime_secs = Some(167 * 60);
    let mut rejected = row.clone();
    rejected.hash = "sample".into();
    rejected.poster = "KnownUploader@example.test".into();
    rejected.name = "Dune.Part.Two.2024.1080p.sample".into();
    page.rows.truncate(1);
    page.rows.push(rejected);
    let model = Arc::new(FakeLlm::new(|call| match call.schema_name.as_str() {
        "next_move" => Ok(json!({"move":"stop","reason":"tested","question":"","options":[]})),
        _ => Ok(json!({"phrases":[]})),
    }));
    let mut rig = tmdb_rig(
        "[behaviour]\nmax_agent_steps=1",
        page,
        Some(model.clone()),
        &tmdb(),
    )?;
    let db = rig.tmp.path().join("history.sqlite");
    seed_dune(&db)?;
    rig.app = rig
        .app
        .with_history(History::open(&db)?)
        .with_bar(Some(usenaut_core::prefs::Bar::P2160));
    let session = start(&rig, "dune part two", Authorisation::Asked).await?;
    let call = model
        .calls()
        .into_iter()
        .find(|call| call.schema_name == "next_move")
        .ok_or("no search prompt")?;
    let reason = session.reading_reason().ok_or("no reading")?;
    assert!(
        call.user.contains(&format!("Reading: {}", json!(reason))),
        "{}",
        call.user
    );
    assert!(call.user.contains("Already have: [1]"), "{}", call.user);
    let step = call
        .user
        .lines()
        .find(|line| line.starts_with("step "))
        .unwrap_or_else(|| panic!("DEC-2: include the first rule search in next_move"));
    let attempts = step
        .split(" | ")
        .find_map(|part| part.strip_prefix("queries "))
        .unwrap_or_else(|| panic!("DEC-2: include the initial search queries"));
    let queries: Value = serde_json::from_str(attempts)?;
    assert_eq!(
        queries[0]["query"],
        rig.search.queries()[0],
        "DEC-2: record the actual initial query in the rule step"
    );
    assert_eq!(queries[0]["type"], "video");
    assert!(
        step.split(" | ").any(|field| field == "found 2 kept 1"),
        "DEC-2: count rows before and after filtering in the rule step: {step}"
    );
    for field in ["sample", "\"resolution\":1080"] {
        assert!(step.to_lowercase().contains(field), "{step}");
    }
    assert!(
        call.user
            .contains("\"Dune.Part.Two.2024.1080p.WEB-DL.H264-[uploader]")
    );
    assert!(!call.user.contains("KnownUploader"));
    assert!(!call.user.contains("example.test"));
    Ok(())
}
