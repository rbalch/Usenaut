//! Acceptance tests for G-10, single TV episodes: `start_get` and `act` over fakes only.
//! Nothing here touches the network, TVmaze or the clock.

mod support;

use std::error::Error;
use std::path::{Component, PathBuf};
use std::sync::{Arc, Mutex};

use support::{FakeClock, FakeMetadata, FakeSearch, FakeTransport, FixedCalendar, fixture_page};
use usenaut_core::config::Config;
use usenaut_core::download::{ProgressEvent, ProgressSink};
use usenaut_core::easynews::SearchPage;
use usenaut_core::error::Error as CoreError;
use usenaut_core::get::{Action, Authorisation, Deps, Session, State, Usenaut};
use usenaut_core::history::{History, MediaKind};
use usenaut_core::metadata::{Calendar, Date, Episode, METADATA_UNAVAILABLE_BANNER, ShowMatch};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::rank::{rank, rank_for_episode};
use usenaut_core::release::{parse, title_matches};
use usenaut_core::request::parse_request;
use usenaut_core::secrets::{EasynewsCredentials, Secret, Secrets};

type TestResult = Result<(), Box<dyn Error>>;

const TODAY: Date = Date {
    year: 2026,
    month: 12,
    day: 9,
};
const FUTURE: Date = Date {
    year: 2027,
    month: 1,
    day: 15,
};

struct Rig {
    app: Usenaut,
    search: Arc<FakeSearch>,
    transport: Arc<FakeTransport>,
    metadata: Arc<FakeMetadata>,
    tmp: tempfile::TempDir,
}

impl Rig {
    fn tv(&self) -> PathBuf {
        self.tmp.path().join("tv")
    }

    /// The Plex path of Babylon 5 S03E01, with `ext` (no dot).
    fn b5_path(&self, ext: &str) -> PathBuf {
        self.tv()
            .join("Babylon 5 (1993)")
            .join("Season 03")
            .join(format!("Babylon 5 (1993) - s03e01.{ext}"))
    }

    fn bare_path(&self, ext: &str) -> PathBuf {
        self.tv()
            .join("Babylon 5")
            .join("Season 03")
            .join(format!("Babylon 5 - s03e01.{ext}"))
    }
}

fn noop() -> ProgressSink {
    Arc::new(|_| {})
}

fn ep(season: u32, number: u32, airdate: Option<Date>) -> Episode {
    let today = FixedCalendar(TODAY).today();
    Episode {
        season,
        number,
        name: format!("Episode {number}"),
        airdate,
        runtime_mins: Some(60),
        aired: airdate.is_some_and(|d| d <= today),
    }
}

fn show(name: &str) -> ShowMatch {
    ShowMatch {
        tvmaze_id: 475,
        name: name.to_owned(),
        premiered_year: Some(1993),
        status: "Ended".to_owned(),
    }
}

/// Babylon 5: season 3 in full, one aired episode in 1, 2, 4 and 5, an unaired s05e23 and an
/// s05e24 with no air date.
fn babylon5() -> FakeMetadata {
    named_babylon5("Babylon 5")
}

fn named_babylon5(name: &str) -> FakeMetadata {
    let aired = |year| {
        Some(Date {
            year,
            month: 3,
            day: 1,
        })
    };
    let mut episodes: Vec<Episode> = (1..=22).map(|n| ep(3, n, aired(1996))).collect();
    episodes.push(ep(1, 1, aired(1994)));
    episodes.push(ep(2, 1, aired(1995)));
    episodes.push(ep(4, 1, aired(1997)));
    episodes.push(ep(5, 1, aired(1998)));
    episodes.push(ep(5, 23, Some(FUTURE)));
    episodes.push(ep(5, 24, None));
    FakeMetadata::with_show(show(name), episodes)
}

fn page(name: &str) -> Result<SearchPage, Box<dyn Error>> {
    fixture_page(name)
}

fn rig_for(
    metadata: FakeMetadata,
    page: SearchPage,
    failures: Vec<CoreError>,
    extra: &str,
) -> Result<Rig, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\ntv = \"{}/tv\"\n{extra}",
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
    let metadata = Arc::new(metadata);
    let app = Usenaut::new(
        config,
        secrets,
        VideoPrefs::defaults()?,
        Deps {
            search: search.clone(),
            transport: transport.clone(),
            clock: Arc::new(FakeClock::new(1)),
            home: tmp.path().join("home"),
            llm: None,
            metadata: metadata.clone(),
        },
    );
    Ok(Rig {
        app,
        search,
        transport,
        metadata,
        tmp,
    })
}

fn rig(metadata: FakeMetadata) -> Result<Rig, Box<dyn Error>> {
    rig_for(metadata, page("tv-babylon5-s03e01.json")?, Vec::new(), "")
}

/// A rig that shows every candidate on one page.
fn wide_rig(metadata: FakeMetadata, page: SearchPage) -> Result<Rig, Box<dyn Error>> {
    rig_for(
        metadata,
        page,
        Vec::new(),
        "[behaviour]\nmax_choices = 500\n",
    )
}

fn done_path(session: &Session) -> Result<PathBuf, Box<dyn Error>> {
    match &session.state {
        State::Done(p) => Ok(p.clone()),
        other => Err(format!("expected Done, got {other:?}").into()),
    }
}

fn extension_of(session: &Session) -> Result<String, Box<dyn Error>> {
    let first = session.shortlist.first().ok_or("empty shortlist")?;
    Ok(first
        .candidate
        .row
        .extension
        .trim_start_matches('.')
        .to_owned())
}

/// The fixture's page with one more row: a copy of a kept row, 600 s long.
fn page_with_a_short_row() -> Result<(SearchPage, String), Box<dyn Error>> {
    let mut page = page("tv-babylon5-s03e01.json")?;
    let mut short = page
        .rows
        .iter()
        .find(|r| r.name == "Babylon.5.S03E01.Matters.of.Honor.1080p.BluRay.x264-OFT")
        .ok_or("fixture row missing")?
        .clone();
    short.hash = "synthetic-short-hash".to_owned();
    short.name = "Babylon.5.S03E01.Too.Short.1080p.BluRay.x264-SYNTH".to_owned();
    short.runtime_secs = Some(600);
    let name = short.name.clone();
    page.rows.push(short);
    Ok((page, name))
}

#[tokio::test]
async fn an_unaired_episode_is_not_aired_yet_and_nothing_is_searched() -> TestResult {
    let r = rig(babylon5())?;
    let err = r
        .app
        .start_get("babylon 5 s05e23", Authorisation::Asked, noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(
        matches!(&err, CoreError::NotAiredYet { show, season: 5, episode: 23, airs: Some(d) }
            if show == "Babylon 5" && *d == FUTURE),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        "not aired yet: Babylon 5 S05E23 airs 2027-01-15"
    );
    assert_eq!(r.search.calls(), 0);
    assert!(r.metadata.calls() > 0, "the show was looked up");

    let err = r
        .app
        .start_get("babylon 5 s05e24", Authorisation::Asked, noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(
        matches!(err, CoreError::NotAiredYet { airs: None, .. }),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        "not aired yet: Babylon 5 S05E24 has no air date yet"
    );
    assert_eq!(r.search.calls(), 0);
    Ok(())
}

#[tokio::test]
async fn a_refine_keeps_the_runtime_floor_and_the_title_anchoring() -> TestResult {
    let (page, short) = page_with_a_short_row()?;
    let r = wide_rig(babylon5(), page)?;
    let mut s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let before: Vec<String> = s
        .shortlist
        .iter()
        .map(|c| c.candidate.row.name.clone())
        .collect();
    assert!(!before.is_empty());
    assert!(!before.contains(&short), "dropped before the refine");

    r.app
        .act(&mut s, Action::Refine("no 2160p".to_owned()), noop())
        .await?;
    assert!(!s.shortlist.is_empty());
    for scored in &s.shortlist {
        let name = scored.candidate.row.name.to_lowercase();
        assert_ne!(scored.candidate.row.name, short, "too short, back again");
        assert!(
            !name.contains("berlin") && !name.contains("hotel"),
            "{name}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn an_earlier_pick_of_the_same_episode_is_found_and_another_episode_is_not() -> TestResult {
    let r = rig(babylon5())?;
    let db = r.tmp.path().join("history.db");
    let app = r.app.with_history(History::open(&db)?);
    let mut first = app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(first.previous.is_none());
    app.act(&mut first, Action::Pick(0), noop()).await?;
    let picked = done_path(&first)?;
    assert!(
        first.history_warning.is_none(),
        "{:?}",
        first.history_warning
    );

    let again = app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let previous = again.previous.ok_or("history missed the earlier pick")?;
    assert_eq!(previous.path, picked);

    // Another episode, on its own page, against the same history file.
    let other = rig_for(babylon5(), page("tv-babylon5-s03e02.json")?, Vec::new(), "")?;
    let other_app = other.app.with_history(History::open(&db)?);
    let second = other_app
        .start_get("babylon 5 s03e02", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(second.state, State::Choosing);
    assert!(second.previous.is_none());
    Ok(())
}

#[tokio::test]
async fn a_pick_is_recorded_as_a_tv_download_under_the_canonical_title() -> TestResult {
    let r = rig(babylon5())?;
    let db = r.tmp.path().join("history.db");
    let app = r.app.with_history(History::open(&db)?);
    let mut s = app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    app.act(&mut s, Action::Pick(0), noop()).await?;
    let path = done_path(&s)?;

    let history = History::open(&db)?;
    let found = history
        .previous_download(MediaKind::Tv, "babylon 5", Some(1993), Some(3), Some(1))?
        .ok_or("no Tv download found")?;
    assert_eq!(found.path, path);
    // It is not a movie, and not another episode.
    assert!(
        history
            .previous_download(MediaKind::Movie, "babylon 5", Some(1993), None, None)?
            .is_none()
    );
    assert!(
        history
            .previous_download(MediaKind::Tv, "babylon 5", Some(1993), Some(3), Some(2))?
            .is_none()
    );
    let explained = history
        .explain(&path)?
        .ok_or("the choice was not recorded")?;
    assert_eq!(explained.request.as_deref(), Some("babylon 5 s03e01"));
    Ok(())
}

#[tokio::test]
async fn the_shortlist_holds_only_babylon_5_s03e01() -> TestResult {
    let r = wide_rig(babylon5(), page("tv-babylon5-s03e01.json")?)?;
    let s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(s.state, State::Choosing);
    assert_eq!(r.search.queries(), ["babylon 5 s03e01"]);
    assert!(s.shortlist.len() > 3);
    for scored in &s.shortlist {
        let name = &scored.candidate.row.name;
        let lower = name.to_lowercase();
        assert!(!lower.contains("berlin"), "{name}");
        assert!(!lower.contains("hotel"), "{name}");
        assert!(title_matches(name, "Babylon 5", None), "{name}");
        let parsed = parse(name);
        assert_eq!(parsed.season, Some(3), "{name}");
        assert!(parsed.episodes.contains(&1), "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn pick_writes_the_plex_path_and_a_second_pick_gets_a_number() -> TestResult {
    let r = rig(babylon5())?;
    let mut s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let ext = extension_of(&s)?;
    let size = s.shortlist[0].candidate.row.raw_size;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(done_path(&s)?, r.b5_path(&ext));
    assert!(r.b5_path(&ext).exists());
    let seen = r.transport.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].username, "tester");
    assert_eq!(seen[0].expected_size, size);
    assert_eq!(seen[0].dest_dir, r.b5_path(&ext).parent().ok_or("no dir")?);
    assert_eq!(
        seen[0].file_name,
        format!("Babylon 5 (1993) - s03e01.{ext}")
    );
    assert!(seen[0].url.contains("SIGSENTINEL-1"));

    let mut again = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    r.app.act(&mut again, Action::Pick(0), noop()).await?;
    let numbered = r
        .tv()
        .join("Babylon 5 (1993)")
        .join("Season 03")
        .join(format!("Babylon 5 (1993) - s03e01 (2).{ext}"));
    assert_eq!(done_path(&again)?, numbered);
    assert!(r.b5_path(&ext).exists(), "the first file is untouched");
    Ok(())
}

#[test]
fn a_row_under_half_the_episode_runtime_is_dropped_and_the_slot_length_rows_are_kept() -> TestResult
{
    let (page, short) = page_with_a_short_row()?;
    let mut at_half = page
        .rows
        .iter()
        .find(|r| r.name == short)
        .ok_or("the synthetic row is missing")?
        .clone();
    at_half.hash = "half".to_owned();
    at_half.name = "Babylon.5.S03E01.Half.1080p.BluRay.x264-HALF".to_owned();
    at_half.runtime_secs = Some(1800);
    let mut under_half = at_half.clone();
    under_half.hash = "under".to_owned();
    under_half.name = "Babylon.5.S03E01.Under.1080p.BluRay.x264-UNDER".to_owned();
    under_half.runtime_secs = Some(1799);
    let mut rows = page.rows.clone();
    rows.push(at_half);
    rows.push(under_half);

    let mut request = parse_request("babylon 5 s03e01");
    request.title = "Babylon 5".to_owned();
    let prefs = VideoPrefs::defaults()?;
    let behaviour = Config::default().behaviour;
    let ranking = rank_for_episode(&rows, &request, &prefs, &behaviour, Some(60));

    let why = |name: &str| {
        ranking
            .dropped
            .iter()
            .find(|d| d.candidate.row.name == name)
            .map(|d| d.reasons.clone())
    };
    let reasons = why(&short).ok_or("the 600 s row was not dropped")?;
    assert!(
        reasons.iter().any(|r| r == "too short for the episode"),
        "{reasons:?}"
    );
    assert!(
        why("Babylon.5.S03E01.Under.1080p.BluRay.x264-UNDER")
            .is_some_and(|r| r.iter().any(|x| x == "too short for the episode"))
    );
    assert!(
        ranking
            .candidates
            .iter()
            .any(|c| c.candidate.row.name == "Babylon.5.S03E01.Half.1080p.BluRay.x264-HALF"),
        "exactly half is kept"
    );
    let near_2650 = ranking
        .candidates
        .iter()
        .filter(|c| {
            c.candidate
                .runtime_secs
                .is_some_and(|s| (2500..=2700).contains(&s))
        })
        .count();
    assert!(near_2650 > 3, "{near_2650}");
    assert!(
        ranking
            .candidates
            .iter()
            .all(|c| { c.candidate.runtime_secs.is_none_or(|s| s >= 1800) })
    );
    Ok(())
}

#[test]
fn with_no_runtime_nothing_is_dropped_for_it_and_plain_rank_never_does() -> TestResult {
    let (page, short) = page_with_a_short_row()?;
    let mut request = parse_request("babylon 5 s03e01");
    request.title = "Babylon 5".to_owned();
    let prefs = VideoPrefs::defaults()?;
    let behaviour = Config::default().behaviour;
    let no_runtime = rank_for_episode(&page.rows, &request, &prefs, &behaviour, None);
    let plain = rank(&page.rows, &request, &prefs, &behaviour);
    for ranking in [&no_runtime, &plain] {
        assert!(
            ranking
                .candidates
                .iter()
                .any(|c| c.candidate.row.name == short),
            "kept when nothing says how long the episode is"
        );
        assert!(
            ranking
                .dropped
                .iter()
                .all(|d| !d.reasons.iter().any(|r| r == "too short for the episode"))
        );
    }
    Ok(())
}

#[tokio::test]
async fn an_episode_past_the_end_of_its_season_is_no_such_episode() -> TestResult {
    let r = rig(babylon5())?;
    let err = r
        .app
        .start_get("babylon 5 s03e40", Authorisation::Asked, noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(
        matches!(
            &err,
            CoreError::NoSuchEpisode {
                season: 3,
                episode: 40,
                first: 1,
                last: 22,
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        "no such episode: Babylon 5 season 3 has episodes 1-22"
    );
    assert_eq!(r.search.calls(), 0);
    Ok(())
}

#[tokio::test]
async fn a_season_the_show_never_aired_is_no_such_season() -> TestResult {
    let r = rig(babylon5())?;
    let err = r
        .app
        .start_get("babylon 5 s09e01", Authorisation::Asked, noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(
        matches!(
            &err,
            CoreError::NoSuchSeason {
                season: 9,
                first: 1,
                last: 5,
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(err.to_string(), "no such season: Babylon 5 has seasons 1-5");
    assert_eq!(r.search.calls(), 0);
    Ok(())
}

#[tokio::test]
async fn unreachable_metadata_degrades_to_the_requests_own_names_with_a_banner() -> TestResult {
    let r = rig(FakeMetadata::failing())?;
    let mut s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(r.metadata.calls() > 0);
    assert!(
        s.banners.iter().any(|b| b == METADATA_UNAVAILABLE_BANNER),
        "{:?}",
        s.banners
    );
    // The request is still searched and ranked, as typed.
    assert_eq!(r.search.queries(), ["babylon 5 s03e01"]);
    let ext = extension_of(&s)?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(done_path(&s)?, r.bare_path(&ext));
    assert!(!done_path(&s)?.to_string_lossy().contains("()"));
    Ok(())
}

#[tokio::test]
async fn a_show_tvmaze_does_not_know_degrades_the_same_way() -> TestResult {
    let r = rig(FakeMetadata::no_match())?;
    let mut s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(s.banners.iter().any(|b| b == METADATA_UNAVAILABLE_BANNER));
    let ext = extension_of(&s)?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(done_path(&s)?, r.bare_path(&ext));

    // Nothing is checked against a list that was not there.
    let past_the_end = r
        .app
        .start_get("babylon 5 s03e40", Authorisation::Asked, noop())
        .await;
    assert!(past_the_end.is_ok());
    Ok(())
}

#[tokio::test]
async fn a_failed_lookup_says_why_and_an_unknown_show_does_not() -> TestResult {
    let down = rig(FakeMetadata::failing())?;
    let s = down
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(
        s.banners
            .iter()
            .any(|b| b == "TVmaze: fake metadata is down"),
        "{:?}",
        s.banners
    );
    let unknown = rig(FakeMetadata::no_match())?;
    let s = unknown
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(s.banners.iter().any(|b| b == METADATA_UNAVAILABLE_BANNER));
    assert!(!s.banners.iter().any(|b| b.starts_with("TVmaze:")));
    Ok(())
}

#[tokio::test]
async fn a_show_with_nothing_aired_is_not_aired_yet_not_an_empty_range() -> TestResult {
    let r = rig(FakeMetadata::with_show(
        show("Babylon 5"),
        vec![ep(1, 1, Some(FUTURE))],
    ))?;
    let err = r
        .app
        .start_get("babylon 5 s02e01", Authorisation::Asked, noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(
        matches!(err, CoreError::NotAiredYet { airs: None, .. }),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        "not aired yet: Babylon 5 S02E01 has no air date yet"
    );
    assert_eq!(r.search.calls(), 0);

    // An episode that is listed, but past the end of an unaired season, is still no episode.
    let err = r
        .app
        .start_get("babylon 5 s01e05", Authorisation::Asked, noop())
        .await
        .err()
        .ok_or("expected an error")?;
    assert!(
        matches!(
            err,
            CoreError::NoSuchEpisode {
                first: 1,
                last: 1,
                ..
            }
        ),
        "{err:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_show_that_metadata_knows_carries_no_banner() -> TestResult {
    let r = rig(babylon5())?;
    let s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(!s.banners.iter().any(|b| b == METADATA_UNAVAILABLE_BANNER));
    Ok(())
}

#[tokio::test]
async fn a_hostile_show_name_cannot_leave_the_tv_directory() -> TestResult {
    let r = rig(named_babylon5("Babylon 5: /../..\u{7}\n"))?;
    let mut s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    let path = done_path(&s)?;
    let inside = path.strip_prefix(r.tv())?;
    assert!(
        inside
            .components()
            .all(|c| matches!(c, Component::Normal(_))),
        "{inside:?}"
    );
    assert_eq!(inside.components().count(), 3, "{inside:?}");
    assert!(!path.to_string_lossy().chars().any(char::is_control));
    Ok(())
}

#[tokio::test]
async fn a_stale_sig_retries_the_tv_download_with_a_fresh_search() -> TestResult {
    let page = page("tv-babylon5-s03e01.json")?;
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\ntv = \"{}/tv\"\n",
        tmp.path().display()
    ))?;
    let search = Arc::new(FakeSearch::with_page(page.clone()).then_returning(page));
    let transport = Arc::new(
        FakeTransport::failing(vec![CoreError::AuthOrStaleSig]).reporting(vec![500, 1000]),
    );
    let metadata = Arc::new(babylon5());
    let app = Usenaut::new(
        config,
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
            search: search.clone(),
            transport: transport.clone(),
            clock: Arc::new(FakeClock::new(1)),
            home: tmp.path().join("home"),
            llm: None,
            metadata,
        },
    );
    let mut s = app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let events: Arc<Mutex<Vec<ProgressEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let sink: ProgressSink = {
        let events = events.clone();
        Arc::new(move |e| {
            if let Ok(mut all) = events.lock() {
                all.push(e);
            }
        })
    };
    app.act(&mut s, Action::Pick(0), sink).await?;
    assert_eq!(transport.fetches(), 2);
    assert_eq!(search.calls(), 2, "one search, one fresh one for the sig");
    assert_eq!(search.queries(), ["babylon 5 s03e01", "babylon 5 s03e01"]);
    assert_eq!(events.lock().map_or(0, |e| e.len()), 2);
    let path = done_path(&s)?;
    assert!(path.starts_with(tmp.path().join("tv").join("Babylon 5 (1993)")));
    Ok(())
}

#[tokio::test]
async fn an_episode_is_searched_by_its_marker_and_a_search_keyed_by_query_answers_only_that()
-> TestResult {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\ntv = \"{}/tv\"\n",
        tmp.path().display()
    ))?;
    let search = Arc::new(FakeSearch::by_query(vec![
        ("babylon 5 s03e01", page("tv-babylon5-s03e01.json")?),
        ("babylon 5 s03e02", page("tv-babylon5-s03e02.json")?),
    ]));
    let app = Usenaut::new(
        config,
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
            search: search.clone(),
            transport: Arc::new(FakeTransport::failing(Vec::new())),
            clock: Arc::new(FakeClock::new(1)),
            home: tmp.path().join("home"),
            llm: None,
            metadata: Arc::new(babylon5()),
        },
    );
    let s = app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert!(!s.shortlist.is_empty());
    assert!(
        s.shortlist
            .iter()
            .all(|c| c.candidate.parsed.episodes == [1]),
        "only the E01 page answered"
    );
    let queries: Vec<String> = search.queries().iter().map(|q| q.to_lowercase()).collect();
    assert_eq!(queries, ["babylon 5 s03e01"]);
    Ok(())
}

// HTF-10: `--yes` (pre-authorised) with `on_clear_winner = "auto"` fetches a single episode's
// clear winner only when it meets the request's quality bar.

const AUTO: &str = "[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 0.0\n";

const BELOW_BAR_BANNER: &str = "--yes ignored: the best pick is below your 1080p bar";

/// An `auto` rig whose search holds only the fixture row called `only`.
fn auto_rig_with_only(only: &str) -> Result<Rig, Box<dyn Error>> {
    let mut page = page("tv-babylon5-s03e01.json")?;
    page.rows.retain(|r| r.name == only);
    assert_eq!(page.rows.len(), 1, "fixture row {only} missing");
    rig_for(babylon5(), page, Vec::new(), AUTO)
}

const AT_BAR: &str = "Babylon.5.S03E01.Matters.of.Honor.1080p.BluRay.DDP5.1.H.264-BTN";
const UNDER_BAR: &str = "Babylon.5.S03E01.720p.BluRay.x264-BORDURE";

#[tokio::test]
async fn an_episode_below_the_bar_is_not_fetched_under_auto_and_says_why() -> TestResult {
    let r = auto_rig_with_only(UNDER_BAR)?;
    let s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::PreAuthorised, noop())
        .await?
        .into_session()?;
    assert_eq!(s.state, State::Choosing, "{:?}", s.banners);
    assert_eq!(r.transport.fetches(), 0, "nothing is downloaded");
    assert!(
        s.banners.iter().any(|b| b == BELOW_BAR_BANNER),
        "{:?}",
        s.banners
    );
    Ok(())
}

#[tokio::test]
async fn an_episode_at_the_bar_is_fetched_at_once_under_auto() -> TestResult {
    let r = auto_rig_with_only(AT_BAR)?;
    let s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::PreAuthorised, noop())
        .await?
        .into_session()?;
    assert!(matches!(s.state, State::Done(_)), "{:?}", s.state);
    assert!(
        !s.banners.iter().any(|b| b.contains("--yes ignored")),
        "{:?}",
        s.banners
    );
    Ok(())
}

#[tokio::test]
async fn would_fetch_at_once_asks_the_bar_of_a_session_with_no_climb() -> TestResult {
    let r = auto_rig_with_only(UNDER_BAR)?;
    let s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::PreAuthorised, noop())
        .await?
        .into_session()?;
    assert!(!r.app.would_fetch_at_once(&s), "below the bar");

    let r = auto_rig_with_only(AT_BAR)?;
    let s = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::PreAuthorised, noop())
        .await?
        .into_session()?;
    assert!(matches!(s.state, State::Done(_)));
    assert!(r.app.would_fetch_at_once(&s), "at the bar");
    Ok(())
}
