//! Acceptance tests for HTF-01: the quality bar. `grade`, `effective_bar`, `bar_report`, and
//! what a `get` session says about them. Over fakes and synthetic rows only.

use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use usenaut_core::config::Config;
use usenaut_core::download::{FetchRequest, FetchedFile, ProgressSink, Transport};
use usenaut_core::easynews::{Clock, Row, SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::{Error as CoreError, Result as CoreResult};
use usenaut_core::get::{Action, Authorisation, Deps, Session, Usenaut};
use usenaut_core::metadata::{Episode, MetadataProvider, MovieMatch, ShowMatch};
use usenaut_core::prefs::{Bar, VideoPrefs};
use usenaut_core::rank::{
    Candidate, Dropped, Grade, Ranking, Scored, bar_report, effective_bar, grade,
};
use usenaut_core::request::{Request, parse_request};
use usenaut_core::secrets::{EasynewsCredentials, Secret, Secrets};

type TestResult = Result<(), Box<dyn Error>>;

const GIB: u64 = 1024 * 1024 * 1024;
const HOUR: u64 = 3600;

fn prefs() -> Result<VideoPrefs, Box<dyn Error>> {
    Ok(VideoPrefs::defaults()?)
}

/// A row named `name`, `gib` GiB, `runtime` seconds (or none), `xres` pixels wide.
fn row(
    name: &str,
    gib: f64,
    runtime: Option<u64>,
    xres: Option<u32>,
) -> Result<Row, Box<dyn Error>> {
    Ok(serde_json::from_value(json!({
        "hash": format!("hash-{name}-{gib}"),
        "fn": name,
        "extension": ".mkv",
        "rawSize": (gib * GIB as f64) as u64,
        "runtime": runtime,
        "xres": xres,
        "yres": null,
        "vcodec": "H264",
        "alangs": ["eng"],
        "passwd": false,
        "virus": false,
        "ts": 1_700_000_000,
        "type": "VIDEO",
        "sig": "sig",
    }))?)
}

fn graded(
    name: &str,
    gib: f64,
    runtime: Option<u64>,
    xres: Option<u32>,
    film: Option<u32>,
) -> Result<Grade, Box<dyn Error>> {
    let c = Candidate::from_row(&row(name, gib, runtime, xres)?);
    Ok(grade(&c, &prefs()?, film))
}

const BLURAY_1080: &str = "Test.Movie.2020.1080p.BluRay.x264-GRP";
const WEB_2160: &str = "Test.Movie.2020.2160p.WEB-DL.x265-GRP";

#[test]
fn a_1080p_bluray_in_band_meets_1080p_and_under_the_minimum_is_below() -> TestResult {
    let two_hours = Some(2 * HOUR);
    assert_eq!(
        graded(BLURAY_1080, 10.0, two_hours, Some(1920), None)?,
        Grade::Meets(Bar::P1080)
    );
    assert_eq!(
        graded(BLURAY_1080, 6.0, two_hours, Some(1920), None)?,
        Grade::Below
    );
    Ok(())
}

#[test]
fn a_2160p_web_dl_meets_2160p_and_above_the_band_maximum_still_does() -> TestResult {
    let two_hours = Some(2 * HOUR);
    assert_eq!(
        graded(WEB_2160, 20.0, two_hours, Some(3840), None)?,
        Grade::Meets(Bar::P2160)
    );
    assert_eq!(
        graded(WEB_2160, 60.0, two_hours, Some(3840), None)?,
        Grade::Meets(Bar::P2160)
    );
    Ok(())
}

#[test]
fn the_size_minimum_is_inclusive_and_a_720p_row_meets_720p() -> TestResult {
    // 10 GiB over 2 h is exactly bluray's 5.0 GiB/h minimum.
    assert_eq!(
        graded(BLURAY_1080, 10.0, Some(2 * HOUR), Some(1920), None)?,
        Grade::Meets(Bar::P1080)
    );
    assert_eq!(
        graded(
            "Test.Movie.2020.720p.BluRay.x264-GRP",
            10.0,
            Some(2 * HOUR),
            Some(1280),
            None
        )?,
        Grade::Meets(Bar::P720)
    );
    Ok(())
}

#[test]
fn a_row_with_no_runtime_is_size_unchecked_until_the_film_runtime_grades_it() -> TestResult {
    assert_eq!(
        graded(BLURAY_1080, 10.0, None, Some(1920), None)?,
        Grade::SizeUnchecked
    );
    assert_eq!(
        graded(BLURAY_1080, 10.0, None, Some(1920), Some(120))?,
        Grade::Meets(Bar::P1080)
    );
    // A film runtime that makes the row too small grades it Below.
    assert_eq!(
        graded(BLURAY_1080, 6.0, None, Some(1920), Some(120))?,
        Grade::Below
    );
    // A runtime of 0 is no runtime.
    assert_eq!(
        graded(BLURAY_1080, 10.0, Some(0), Some(1920), None)?,
        Grade::SizeUnchecked
    );
    assert_eq!(
        graded(BLURAY_1080, 10.0, Some(0), Some(1920), Some(120))?,
        Grade::Meets(Bar::P1080)
    );
    Ok(())
}

#[test]
fn a_film_runtime_of_zero_is_no_runtime() -> TestResult {
    assert_eq!(
        graded(BLURAY_1080, 10.0, None, Some(1920), Some(0))?,
        Grade::SizeUnchecked
    );
    Ok(())
}

#[test]
fn the_rows_own_runtime_wins_over_the_films() -> TestResult {
    // 6 GiB over its own 2 h is 3 GiB/h, below bluray's minimum; over a film of 30 minutes it
    // would be 12 GiB/h.
    assert_eq!(
        graded(BLURAY_1080, 6.0, Some(2 * HOUR), Some(1920), Some(30))?,
        Grade::Below
    );
    Ok(())
}

#[test]
fn a_row_with_no_source_uses_the_smallest_minimum_of_all_bands() -> TestResult {
    let name = "Test.Movie.2020.1080p.x264-GRP";
    // 3 GiB over 2 h is 1.5 GiB/h: over the smallest minimum (hdtv, 1.0), under bluray's.
    assert_eq!(
        graded(name, 3.0, Some(2 * HOUR), Some(1920), None)?,
        Grade::Meets(Bar::P1080)
    );
    assert_eq!(
        graded(BLURAY_1080, 3.0, Some(2 * HOUR), Some(1920), None)?,
        Grade::Below
    );
    // 1.5 GiB over 2 h is 0.75 GiB/h: under every band.
    assert_eq!(
        graded(name, 1.5, Some(2 * HOUR), Some(1920), None)?,
        Grade::Below
    );
    Ok(())
}

#[test]
fn a_source_without_a_band_uses_the_smallest_minimum_too() -> TestResult {
    // `WEB` has no size band (`web-dl` and `webrip` do).
    let web = "Test.Movie.2020.1080p.WEB.x264-GRP";
    assert_eq!(
        graded(web, 3.0, Some(2 * HOUR), Some(1920), None)?,
        Grade::Meets(Bar::P1080)
    );
    assert_eq!(
        graded(web, 1.5, Some(2 * HOUR), Some(1920), None)?,
        Grade::Below
    );
    Ok(())
}

#[test]
fn a_row_below_720p_or_with_no_resolution_is_below_before_anything_else() -> TestResult {
    let sd = "Test.Movie.2020.480p.WEB-DL.x264-GRP";
    assert_eq!(
        graded(sd, 5.0, Some(2 * HOUR), Some(854), None)?,
        Grade::Below
    );
    // Resolution is checked before runtime: a 480p row with no runtime is Below.
    assert_eq!(graded(sd, 5.0, None, Some(854), None)?, Grade::Below);
    // No tag and no width: no resolution at all.
    assert_eq!(
        graded(
            "Test.Movie.2020.WEB-DL.x264-GRP",
            5.0,
            Some(2 * HOUR),
            None,
            None
        )?,
        Grade::Below
    );
    // Size is checked before the runtime is looked for in a row that has a resolution.
    assert_eq!(
        graded(
            "Test.Movie.2020.1080p.WEB-DL.x264-GRP",
            5.0,
            None,
            Some(1920),
            None
        )?,
        Grade::SizeUnchecked
    );
    Ok(())
}

#[test]
fn a_grade_meets_the_bars_at_or_below_it_and_size_unchecked_meets_none() {
    assert!(Grade::Meets(Bar::P2160).meets(Bar::P1080));
    assert!(Grade::Meets(Bar::P2160).meets(Bar::P2160));
    assert!(Grade::Meets(Bar::P1080).meets(Bar::P1080));
    assert!(Grade::Meets(Bar::P1080).meets(Bar::P720));
    assert!(!Grade::Meets(Bar::P720).meets(Bar::P1080));
    assert!(!Grade::Meets(Bar::P1080).meets(Bar::P2160));
    for bar in [Bar::P720, Bar::P1080, Bar::P2160] {
        assert!(!Grade::SizeUnchecked.meets(bar));
        assert!(!Grade::Below.meets(bar));
    }
}

#[test]
fn a_grade_prints_as_the_bracketed_labels_say() {
    assert_eq!(Grade::Meets(Bar::P2160).to_string(), "2160p");
    assert_eq!(Grade::Meets(Bar::P1080).to_string(), "1080p");
    assert_eq!(Grade::Meets(Bar::P720).to_string(), "720p");
    assert_eq!(Grade::Below.to_string(), "below 720p");
    assert_eq!(Grade::SizeUnchecked.to_string(), "size unchecked");
}

#[test]
fn a_bar_prints_and_parses_as_its_height() -> TestResult {
    for (bar, text) in [
        (Bar::P720, "720p"),
        (Bar::P1080, "1080p"),
        (Bar::P2160, "2160p"),
    ] {
        assert_eq!(bar.to_string(), text);
        assert_eq!(text.parse::<Bar>()?, bar);
    }
    assert!("4k".parse::<Bar>().is_err());
    assert!(Bar::P720 < Bar::P1080 && Bar::P1080 < Bar::P2160);
    Ok(())
}

#[test]
fn the_shipped_bar_defaults_are_1080p_for_movies_and_tv() -> TestResult {
    let p = prefs()?;
    assert_eq!((p.bar.movies, p.bar.tv), (Bar::P1080, Bar::P1080));
    let p = VideoPrefs::from_toml_str("[bar]\ntv = \"2160p\"\n")?;
    assert_eq!((p.bar.movies, p.bar.tv), (Bar::P1080, Bar::P2160));
    Ok(())
}

// ---- effective_bar ----

fn episode() -> Request {
    parse_request("babylon 5 s03e01")
}

#[test]
fn the_flag_beats_the_words_beats_the_prefs() -> TestResult {
    let p = VideoPrefs::from_toml_str("[bar]\nmovies = \"720p\"\ntv = \"2160p\"\n")?;
    let movie = parse_request("dune part two");
    let worded = parse_request("dune part two in 4k");
    assert_eq!(effective_bar(None, &movie, &p), Bar::P720);
    assert_eq!(effective_bar(None, &worded, &p), Bar::P2160);
    assert_eq!(effective_bar(Some(Bar::P1080), &worded, &p), Bar::P1080);
    assert_eq!(effective_bar(Some(Bar::P1080), &movie, &p), Bar::P1080);
    let in_1080 = parse_request("dune part two in 1080p");
    assert_eq!(effective_bar(None, &in_1080, &p), Bar::P1080);
    Ok(())
}

#[test]
fn a_movie_uses_the_movie_bar_and_an_episode_the_tv_bar() -> TestResult {
    let p = VideoPrefs::from_toml_str("[bar]\nmovies = \"720p\"\ntv = \"2160p\"\n")?;
    assert_eq!(
        effective_bar(None, &parse_request("dune part two"), &p),
        Bar::P720
    );
    assert_eq!(effective_bar(None, &episode(), &p), Bar::P2160);
    assert_eq!(
        effective_bar(None, &parse_request("babylon 5 s03"), &p),
        Bar::P2160
    );
    Ok(())
}

// ---- bar_report ----

fn scored(name: &str, gib: f64, xres: u32) -> Result<Scored, Box<dyn Error>> {
    Ok(Scored {
        candidate: Candidate::from_row(&row(name, gib, Some(2 * HOUR), Some(xres))?),
        score: 0,
        parts: Vec::new(),
    })
}

fn ranking(candidates: Vec<Scored>) -> Ranking {
    Ranking {
        candidates,
        dropped: Vec::new(),
        clear_winner: false,
    }
}

#[test]
fn nothing_at_1080p_is_reported_in_two_exact_lines() -> TestResult {
    let r = ranking(vec![
        scored("Movie.2020.480p.WEB-DL.x264-A", 5.0, 854)?,
        scored("Movie.2020.480p.WEB-DL.x264-B", 5.0, 854)?,
    ]);
    let report = bar_report(&r, Bar::P1080, &prefs()?, None);
    assert_eq!(
        report.lines(),
        ["nothing meets your 1080p bar", "good 4K: none"]
    );
    assert_eq!((report.met, report.of), (0, 2));
    assert!(report.good_4k.is_empty());
    Ok(())
}

#[test]
fn a_2160p_row_meets_the_1080p_bar_and_the_best_4k_is_named() -> TestResult {
    let r = ranking(vec![
        scored("Movie.2020.1080p.WEB-DL.x264-A", 15.0, 1920)?,
        scored("Movie.2020.2160p.WEB-DL.x265-FourK", 20.0, 3840)?,
        scored("Movie.2020.1080p.WEB-DL.x264-B", 15.0, 1920)?,
        scored("Movie.2020.480p.WEB-DL.x264-C", 5.0, 854)?,
    ]);
    let report = bar_report(&r, Bar::P1080, &prefs()?, None);
    assert_eq!(
        report.lines(),
        [
            "meets your 1080p bar: 3 of 4",
            "good 4K: 1 (best: Movie.2020.2160p.WEB-DL.x265-FourK)"
        ]
    );
    assert_eq!(report.bar, Bar::P1080);
    assert_eq!(
        report.good_4k,
        ["Movie.2020.2160p.WEB-DL.x265-FourK".to_owned()]
    );
    Ok(())
}

#[test]
fn the_report_follows_the_bar_and_names_the_highest_ranked_4k() -> TestResult {
    let r = ranking(vec![
        scored("Movie.2020.1080p.WEB-DL.x264-A", 15.0, 1920)?,
        scored("Movie.2020.2160p.WEB-DL.x265-First", 20.0, 3840)?,
        scored("Movie.2020.2160p.WEB-DL.x265-Second", 20.0, 3840)?,
    ]);
    let report = bar_report(&r, Bar::P2160, &prefs()?, None);
    assert_eq!(
        report.lines(),
        [
            "meets your 2160p bar: 2 of 3",
            "good 4K: 2 (best: Movie.2020.2160p.WEB-DL.x265-First)"
        ]
    );
    // The 4K line is computed whatever the bar is.
    let report = bar_report(&r, Bar::P720, &prefs()?, None);
    assert_eq!(report.lines()[0], "meets your 720p bar: 3 of 3");
    assert_eq!(report.good_4k.len(), 2);
    Ok(())
}

#[test]
fn an_undersized_2160p_row_is_not_good_4k_and_dropped_rows_are_not_counted() -> TestResult {
    // 2 GiB over 2 h is 1 GiB/h: under web-dl's 3.0.
    let mut r = ranking(vec![
        scored("Movie.2020.2160p.WEB-DL.x265-Tiny", 2.0, 3840)?,
        scored("Movie.2020.1080p.WEB-DL.x264-A", 15.0, 1920)?,
    ]);
    r.dropped.push(Dropped {
        candidate: scored("Movie.2020.2160p.WEB-DL.x265-Gone", 20.0, 3840)?.candidate,
        reasons: vec!["excluded by request".to_owned()],
    });
    let report = bar_report(&r, Bar::P1080, &prefs()?, None);
    assert_eq!(
        report.lines(),
        ["meets your 1080p bar: 1 of 2", "good 4K: none"]
    );
    Ok(())
}

#[test]
fn a_report_counts_every_ranked_row_and_grades_by_the_film_runtime() -> TestResult {
    let unrun = Scored {
        candidate: Candidate::from_row(&row(
            "Movie.2020.1080p.BluRay.x264-A",
            10.0,
            None,
            Some(1920),
        )?),
        score: 0,
        parts: Vec::new(),
    };
    let r = ranking(vec![unrun]);
    let without = bar_report(&r, Bar::P1080, &prefs()?, None);
    assert_eq!(
        without.lines(),
        ["nothing meets your 1080p bar", "good 4K: none"]
    );
    let with = bar_report(&r, Bar::P1080, &prefs()?, Some(120));
    assert_eq!(
        with.lines(),
        ["meets your 1080p bar: 1 of 1", "good 4K: none"]
    );
    Ok(())
}

// ---- a get session ----

const KEBAB: &str = "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab";

struct StaticSearch(SearchPage);

#[async_trait]
impl SearchBackend for StaticSearch {
    async fn search(&self, _q: &SearchQuery) -> CoreResult<SearchPage> {
        let mut page = self.0.clone();
        page.num_pages = 1;
        page.page = 1;
        Ok(page)
    }
}

struct NoTransport;

#[async_trait]
impl Transport for NoTransport {
    async fn fetch(&self, _req: FetchRequest, _progress: ProgressSink) -> CoreResult<FetchedFile> {
        Err(CoreError::Unsupported {
            what: "no downloads in these tests".to_owned(),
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

/// Metadata for movies only: `Some(runtime)` knows Dune with that runtime in minutes, `None`
/// is down.
struct Film(Option<u32>);

fn down() -> CoreError {
    CoreError::Metadata {
        message: "no metadata in these tests".to_owned(),
    }
}

#[async_trait]
impl MetadataProvider for Film {
    async fn find_show(&self, _title: &str, _year: Option<u16>) -> CoreResult<Vec<ShowMatch>> {
        Err(down())
    }
    async fn episodes(&self, _show_id: u32, _season: u32) -> CoreResult<Vec<Episode>> {
        Err(down())
    }
    async fn seasons(&self, _show_id: u32) -> CoreResult<Vec<u32>> {
        Err(down())
    }
    async fn latest_aired_season(&self, _show_id: u32) -> CoreResult<Option<u32>> {
        Err(down())
    }
    async fn find_movie(
        &self,
        _title: &str,
        _year: Option<u16>,
    ) -> CoreResult<Option<Vec<MovieMatch>>> {
        match self.0 {
            None => Err(down()),
            Some(minutes) => Ok(Some(vec![MovieMatch {
                released: true,
                tmdb_id: 693_134,
                title: "Dune Part Two".to_owned(),
                year: Some(2024),
                popularity: 82.7,
                runtime_mins: Some(minutes),
            }])),
        }
    }
}

/// Metadata for Babylon 5 season 3, whose episodes run `Some(minutes)` (or say nothing).
struct Show(Option<u32>);

#[async_trait]
impl MetadataProvider for Show {
    async fn find_show(&self, _title: &str, _year: Option<u16>) -> CoreResult<Vec<ShowMatch>> {
        Ok(vec![ShowMatch {
            tvmaze_id: 1,
            name: "Babylon 5".to_owned(),
            premiered_year: Some(1994),
            status: "Ended".to_owned(),
        }])
    }
    async fn episodes(&self, _show_id: u32, season: u32) -> CoreResult<Vec<Episode>> {
        Ok(vec![Episode {
            season,
            number: 1,
            name: "Midnight on the Firing Line".to_owned(),
            airdate: None,
            runtime_mins: self.0,
            aired: true,
        }])
    }
    async fn seasons(&self, _show_id: u32) -> CoreResult<Vec<u32>> {
        Ok(vec![3])
    }
    async fn latest_aired_season(&self, _show_id: u32) -> CoreResult<Option<u32>> {
        Ok(Some(3))
    }
}

fn rig(page: SearchPage, film: Option<u32>, bar: Option<Bar>) -> Result<Usenaut, Box<dyn Error>> {
    rig_with(page, Arc::new(Film(film)), "", bar)
}

fn rig_with(
    page: SearchPage,
    metadata: Arc<dyn MetadataProvider>,
    config: &str,
    bar: Option<Bar>,
) -> Result<Usenaut, Box<dyn Error>> {
    let secrets = Secrets {
        easynews: EasynewsCredentials {
            username: "tester".to_owned(),
            password: Secret::new("pw-SENTINEL"),
        },
        tmdb_api_key: None,
        indexer_api_key: None,
    };
    Ok(Usenaut::new(
        Config::from_toml_str(config)?,
        secrets,
        VideoPrefs::defaults()?,
        Deps {
            search: Arc::new(StaticSearch(page)),
            transport: Arc::new(NoTransport),
            clock: Arc::new(StillClock),
            home: PathBuf::from("/nonexistent-home"),
            llm: None,
            metadata,
        },
    )
    .with_bar(bar))
}

fn noop() -> ProgressSink {
    Arc::new(|_| {})
}

async fn start(app: &Usenaut, text: &str) -> Result<Session, Box<dyn Error>> {
    Ok(app
        .start_get(text, Authorisation::Asked, noop())
        .await?
        .into_session()?)
}

fn dune_page() -> Result<SearchPage, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures/movie-dune-part-two.json");
    Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?)
}

#[tokio::test]
async fn a_session_grades_its_shortlist_and_reports_against_the_default_bar() -> TestResult {
    let app = rig(dune_page()?, None, None)?;
    let s = start(&app, "dune part two").await?;
    assert_eq!(
        s.grades(),
        [
            Grade::Meets(Bar::P2160),
            Grade::Meets(Bar::P1080),
            Grade::Meets(Bar::P720)
        ]
    );
    assert_eq!(s.grades().len(), s.shortlist.len());
    assert_eq!(s.shortlist[0].candidate.row.name, KEBAB);
    let lines = s.bar_report().lines();
    assert_eq!(lines[0], "meets your 1080p bar: 2 of 3");
    assert_eq!(lines[1], format!("good 4K: 1 (best: {KEBAB})"));
    Ok(())
}

#[tokio::test]
async fn the_with_bar_flag_sets_the_sessions_bar() -> TestResult {
    let app = rig(dune_page()?, None, Some(Bar::P2160))?;
    let s = start(&app, "dune part two").await?;
    assert_eq!(s.bar_report().bar, Bar::P2160);
    assert_eq!(s.bar_report().lines()[0], "meets your 2160p bar: 1 of 3");
    Ok(())
}

#[tokio::test]
async fn in_4k_in_the_request_raises_the_bar_and_the_flag_wins_over_it() -> TestResult {
    let app = rig(dune_page()?, None, None)?;
    let s = start(&app, "dune part two in 4k").await?;
    assert_eq!(s.bar_report().bar, Bar::P2160);
    assert_eq!(s.request().title, "dune part two");

    let app = rig(dune_page()?, None, Some(Bar::P720))?;
    let s = start(&app, "dune part two in 4k").await?;
    assert_eq!(s.bar_report().bar, Bar::P720);
    Ok(())
}

#[tokio::test]
async fn a_refine_to_in_4k_raises_the_bar_unless_the_flag_was_given() -> TestResult {
    let app = rig(dune_page()?, None, None)?;
    let mut s = start(&app, "dune part two").await?;
    assert_eq!(s.bar_report().bar, Bar::P1080);
    app.act(&mut s, Action::Refine("in 4k".to_owned()), noop())
        .await?;
    assert_eq!(s.bar_report().bar, Bar::P2160);
    assert_eq!(s.grades().len(), s.shortlist.len());
    assert_eq!(s.bar_report().lines()[0], "meets your 2160p bar: 1 of 3");

    let app = rig(dune_page()?, None, Some(Bar::P1080))?;
    let mut s = start(&app, "dune part two").await?;
    app.act(&mut s, Action::Refine("in 4k".to_owned()), noop())
        .await?;
    assert_eq!(s.bar_report().bar, Bar::P1080);
    Ok(())
}

#[tokio::test]
async fn a_refine_that_reranks_rebuilds_the_grades_and_the_report() -> TestResult {
    let app = rig(dune_page()?, None, None)?;
    let mut s = start(&app, "dune part two").await?;
    app.act(&mut s, Action::Refine("no 4k".to_owned()), noop())
        .await?;
    assert_eq!(s.shortlist.len(), 2);
    assert_eq!(
        s.grades(),
        [Grade::Meets(Bar::P1080), Grade::Meets(Bar::P720)]
    );
    let lines = s.bar_report().lines();
    assert_eq!(lines, ["meets your 1080p bar: 1 of 2", "good 4K: none"]);
    Ok(())
}

#[tokio::test]
async fn the_tmdb_runtime_grades_rows_that_carry_none() -> TestResult {
    let mut page = dune_page()?;
    for r in &mut page.rows {
        r.runtime_secs = None;
    }
    let app = rig(page.clone(), None, None)?;
    let s = start(&app, "dune part two").await?;
    assert!(
        s.grades().iter().all(|g| *g == Grade::SizeUnchecked),
        "{:?}",
        s.grades()
    );
    assert_eq!(s.bar_report().lines()[0], "nothing meets your 1080p bar");

    let app = rig(page, Some(167), None)?;
    let s = start(&app, "dune part two").await?;
    assert_eq!(s.grades()[0], Grade::Meets(Bar::P2160), "{:?}", s.grades());
    Ok(())
}

fn babylon_page(runtime: bool) -> Result<SearchPage, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures/tv-babylon5-s03e01.json");
    let mut page: SearchPage = serde_json::from_str(&std::fs::read_to_string(p)?)?;
    if !runtime {
        for r in &mut page.rows {
            r.runtime_secs = None;
        }
    }
    Ok(page)
}

#[tokio::test]
async fn an_episode_session_grades_rows_with_no_runtime_on_the_episodes() -> TestResult {
    let app = rig_with(babylon_page(false)?, Arc::new(Show(Some(44))), "", None)?;
    let s = start(&app, "babylon 5 s03e01").await?;
    assert!(!s.shortlist.is_empty());
    assert!(
        s.grades().iter().any(|g| matches!(g, Grade::Meets(_))),
        "{:?}",
        s.grades()
    );
    assert!(
        !s.grades().contains(&Grade::SizeUnchecked),
        "{:?}",
        s.grades()
    );
    assert_eq!(s.bar_report().bar, Bar::P1080);
    assert!(
        s.bar_report().lines()[0].starts_with("meets your 1080p bar:"),
        "{:?}",
        s.bar_report().lines()
    );

    // An episode that says nothing about its length leaves them unchecked.
    let app = rig_with(babylon_page(false)?, Arc::new(Show(None)), "", None)?;
    let s = start(&app, "babylon 5 s03e01").await?;
    assert!(
        s.grades().iter().all(|g| *g != Grade::Meets(Bar::P1080)),
        "{:?}",
        s.grades()
    );
    assert_eq!(s.bar_report().lines()[0], "nothing meets your 1080p bar");
    Ok(())
}

#[tokio::test]
async fn an_episode_uses_the_tv_bar_from_the_prefs_and_its_words() -> TestResult {
    let app = rig_with(babylon_page(true)?, Arc::new(Show(Some(44))), "", None)?;
    let s = start(&app, "babylon 5 s03e01 in 4k").await?;
    assert_eq!(s.bar_report().bar, Bar::P2160);
    Ok(())
}

#[tokio::test]
async fn the_grades_follow_the_page_on_show() -> TestResult {
    let cfg = "[behaviour]\nmax_choices = 1\nclear_winner_margin = 0.0\n";
    let app = rig_with(dune_page()?, Arc::new(Film(None)), cfg, None)?;
    let mut s = start(&app, "dune part two").await?;
    assert_eq!(s.shortlist.len(), 1);
    assert_eq!(s.grades(), [Grade::Meets(Bar::P2160)]);
    app.act(&mut s, Action::More, noop()).await?;
    assert_eq!(s.shortlist[0].candidate.resolution, Some(1080));
    assert_eq!(s.grades(), [Grade::Meets(Bar::P1080)]);
    app.act(&mut s, Action::More, noop()).await?;
    assert_eq!(s.grades(), [Grade::Meets(Bar::P720)]);
    // The report still speaks for the whole ranking, not the page.
    assert_eq!(s.bar_report().of, 3);
    Ok(())
}
