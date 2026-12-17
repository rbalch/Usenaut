//! Bulk plans through local metadata, search, history and transport.
pub mod support;

use std::error::Error;
use std::sync::Arc;

use support::{FakeClock, FakeMetadata, FakeSearch, FakeTransport, fixture_page};
use usenaut_core::config::Config;
use usenaut_core::easynews::{SearchBackend, SearchPage};
use usenaut_core::get::{Deps, Usenaut};
use usenaut_core::history::History;
use usenaut_core::metadata::{Date, Episode, ShowMatch};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::secrets::{EasynewsCredentials, Secret, Secrets};

type TestResult = Result<(), Box<dyn Error>>;
const PAST: Date = Date {
    year: 2021,
    month: 1,
    day: 1,
};

fn rig(
    metadata: Arc<dyn usenaut_core::metadata::MetadataProvider>,
    backend: Arc<dyn SearchBackend>,
    prefs: VideoPrefs,
    transport: Arc<FakeTransport>,
) -> Result<(Usenaut, tempfile::TempDir), Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let config = Config::default();
    let secrets = Secrets {
        easynews: EasynewsCredentials {
            username: "tester".to_owned(),
            password: Secret::new("pw-SENTINEL"),
        },
        tmdb_api_key: None,
        indexer_api_key: None,
    };
    std::fs::create_dir_all(tmp.path().join("data"))?;
    let history = History::open_in(&tmp.path().join("data"))?;
    let app = Usenaut::new(
        config,
        secrets,
        prefs,
        Deps {
            search: backend,
            transport,
            clock: Arc::new(FakeClock::new(1)),
            home: tmp.path().join("home"),
            llm: None,
            metadata,
        },
    )
    .with_history(history);
    Ok((app, tmp))
}

fn ep(season: u32, number: u32, airdate: Option<Date>) -> Episode {
    Episode {
        season,
        number,
        name: format!("Episode {number}"),
        airdate,
        runtime_mins: Some(45),
        aired: airdate == Some(PAST),
    }
}

fn show(id: u32, name: &str, year: u16) -> ShowMatch {
    ShowMatch {
        tvmaze_id: id,
        name: name.to_owned(),
        premiered_year: Some(year),
        status: "Ended".to_owned(),
    }
}

fn test_show() -> ShowMatch {
    show(9, "Test Show", 2020)
}

fn metadata() -> FakeMetadata {
    FakeMetadata::with_show(
        test_show(),
        (1..=4)
            .flat_map(|s| (1..=11).map(move |e| ep(s, e, (e < 11).then_some(PAST))))
            .collect(),
    )
}

fn page(names: &[&str]) -> Result<SearchPage, Box<dyn Error>> {
    let mut page = fixture_page("season-babylon5-s05-p1.json")?;
    let template = page.rows.first().ok_or("no fixture row")?.clone();
    page.rows = names
        .iter()
        .map(|&name| {
            let mut row = template.clone();
            row.name = name.to_owned();
            row.hash = name.to_owned();
            row.runtime_secs = Some(2_100);
            row.alangs = Some(vec!["eng".to_owned()]);
            row.xres = Some(1920);
            row.yres = Some(1080);
            row
        })
        .collect();
    page.total = page.rows.len() as u64;
    page.returned = page.rows.len() as u32;
    Ok(page)
}

#[tokio::test]
async fn bulk_floor_counts_use_only_aired_kept_rows_and_require_history() -> TestResult {
    use usenaut_core::get::{DesperatePlan, Floor};
    use usenaut_core::prefs::Bar;

    let mut rows = page(&[
        "Test.Show.S01E01.720p.WEB.h264-LAB",
        "Test.Show.S01E02.576p.WEB.h264-LAB",
        "Test.Show.S01E03.WEB.h264-LAB",
        "sample-Test.Show.S01E04.720p.WEB.h264-LAB",
        "Test.Show.S01E05.720p.WEB.h264-LAB",
        "Test.Show.S01E11.720p.WEB.h264-LAB",
    ])?;
    for (row, height) in
        rows.rows
            .iter_mut()
            .zip([Some(720), Some(576), None, Some(720), Some(720), Some(720)])
    {
        row.yres = height;
        row.xres = height.map(|height| height * 16 / 9);
    }
    rows.rows[4].alangs = Some(vec!["fra".into()]);
    let search = Arc::new(FakeSearch::by_query_with_failure(
        vec![("Test Show s01", rows)],
        None,
    ));
    let (app, tmp) = rig(
        Arc::new(metadata()),
        search,
        VideoPrefs::defaults()?,
        Arc::new(FakeTransport::failing(Vec::new())),
    )?;
    let series = app.start_series(&test_show(), String::new()).await?;
    let s01 = series.seasons.get(&1).ok_or("missing retained season")?;
    assert_eq!(s01.aired(), (1..=10).collect::<Vec<_>>());
    assert!(s01.rows_by_episode().contains_key(&1));
    assert_eq!(s01.show().map(|show| show.tvmaze_id), Some(9));
    assert_eq!(Floor::default_for(Bar::P2160), 2);
    let counts = app.floor_counts(&series, Bar::P1080)?;
    assert_eq!(
        counts,
        vec![
            (Floor::P2160, 0),
            (Floor::P1080, 0),
            (Floor::P720, 1),
            (Floor::P480, 2),
            (Floor::Anything, 3)
        ]
    );
    let history = History::open_in(&tmp.path().join("data"))?;
    for (floor, count) in counts {
        let plan = app.desperate_plan(&series, floor, Bar::P1080)?;
        let free = DesperatePlan::build(
            &series,
            floor,
            Bar::P1080,
            &VideoPrefs::defaults()?,
            Some(&history),
        )?;
        assert_eq!(plan.episodes, count);
        assert_eq!(free.episodes, count);
        assert_eq!(plan.below_bar, count);
        assert!(plan.seasons.iter().skip(1).all(|s| s.nothing));
        assert!(
            plan.seasons
                .iter()
                .flat_map(|s| &s.fetch)
                .all(|ep| ep.from_primary && ep.episode <= 3)
        );
    }
    assert!(
        DesperatePlan::build(
            &series,
            Floor::Anything,
            Bar::P1080,
            &VideoPrefs::defaults()?,
            None
        )
        .is_err()
    );
    let one = usenaut_core::get::SeriesSession::from_season(s01)?;
    assert_eq!(one.rows.len(), 1);
    assert_eq!(
        one.seasons.get(&1).ok_or("missing snapshot")?.aired(),
        s01.aired()
    );
    Ok(())
}

#[tokio::test]
async fn failed_season_blocks_bulk_plan_while_leaving_series_available() -> TestResult {
    use usenaut_core::prefs::Bar;
    let search = Arc::new(FakeSearch::by_query_with_failure(
        vec![("Test Show s01", page(&[])?)],
        Some("Test Show s04"),
    ));
    let (app, _tmp) = rig(
        Arc::new(metadata()),
        search,
        VideoPrefs::defaults()?,
        Arc::new(FakeTransport::failing(Vec::new())),
    )?;
    let series = app.start_series(&test_show(), String::new()).await?;
    assert_eq!(series.rows.len(), 4);
    let Err(error) = app.floor_counts(&series, Bar::P1080) else {
        return Err("failed search became an empty season".into());
    };
    assert!(error.to_string().contains("s04"), "{error}");
    Ok(())
}

#[tokio::test]
async fn bulk_confirmation_rejects_automatic_and_mismatched_choices() -> TestResult {
    use usenaut_core::{get::Floor, history::PickedBy, prefs::Bar};
    let search = Arc::new(FakeSearch::by_query_with_failure(
        vec![(
            "Test Show s01",
            page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?,
        )],
        None,
    ));
    let (app, _tmp) = rig(
        Arc::new(metadata()),
        search,
        VideoPrefs::defaults()?,
        Arc::new(FakeTransport::failing(Vec::new())),
    )?;
    let series = app.start_series(&test_show(), String::new()).await?;
    let mut plan = app.desperate_plan(&series, Floor::P720, Bar::P1080)?;
    assert!(
        app.confirm_desperate(&series, &plan, Floor::P720, PickedBy::Typed)
            .is_ok()
    );
    for by in [
        PickedBy::Auto,
        PickedBy::PickFlag,
        PickedBy::EnterOnPreselected,
    ] {
        assert!(
            app.confirm_desperate(&series, &plan, Floor::P720, by)
                .is_err()
        );
    }
    plan.bytes += 1;
    assert!(
        app.confirm_desperate(&series, &plan, Floor::P720, PickedBy::Typed)
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn bulk_plan_keeps_top_scores_and_filters_and_fetches_the_exact_pages() -> TestResult {
    use usenaut_core::{
        download::CancelHandle,
        get::{EpisodeOutcome, Floor},
        history::PickedBy,
        prefs::Bar,
    };
    let mut first = page(&[
        "Test.Show.S01E01.1080p.WEB.PROPER.h264-BEST",
        "Test.Show.S01E01.1080p.WEB.h264-COMMON",
        "Test.Show.S01E02.1080p.WEB.h264-COMMON",
        "Test.Show.S01E03.1080p.HDTV.h264-COMMON",
        "Test.Show.S01E04.1080p.WEB.h264-COMMON",
    ])?;
    first.down_url = "/bulk-first/".into();
    first.rows[4].raw_size = 90 * (1 << 30);
    let mut second = page(&["Test.Show.S02E01.1080p.WEB.h264-COMMON"])?;
    second.down_url = "/bulk-second/".into();
    let search = Arc::new(FakeSearch::by_query(vec![
        ("Test Show s01", first),
        ("Test Show s02", second),
    ]));
    let transport = Arc::new(FakeTransport::failing(Vec::new()));
    let prefs =
        VideoPrefs::from_toml_str("[limits]\nmax_size_gb = 20\n[sources]\nblock = [\"hdtv\"]")?;
    let (app, _tmp) = rig(
        Arc::new(metadata()),
        search.clone(),
        prefs,
        transport.clone(),
    )?;
    let series = app.start_series(&test_show(), "test".into()).await?;
    let session = series.seasons.get(&1).ok_or("no retained season")?;
    let rows = session.rows_by_episode().get(&1).ok_or("no ranked rows")?;
    let max = rows
        .iter()
        .map(|row| row.score)
        .max()
        .ok_or("empty ranks")?;
    assert_eq!(rows.len(), 2);
    let first_pick = rows
        .iter()
        .find(|row| row.candidate.row.name.ends_with("-BEST"))
        .ok_or("no BEST row")?;
    let common = rows
        .iter()
        .find(|row| row.candidate.row.name.ends_with("-COMMON"))
        .ok_or("no COMMON row")?;
    assert_eq!(first_pick.score, max);
    assert!(first_pick.score > common.score);

    let plan = app.desperate_plan(&series, Floor::Anything, Bar::P1080)?;
    assert_eq!(plan.episodes, 3);
    assert_eq!(
        plan.seasons[0].fetch[0].candidate.row.hash,
        first_pick.candidate.row.hash
    );
    assert_eq!(transport.fetches(), 0);
    let another = app
        .start_series(&test_show(), "same show, different scan".into())
        .await?;
    assert!(
        app.confirm_desperate(&another, &plan, Floor::Anything, PickedBy::Typed)
            .is_err()
    );
    assert!(
        app.confirm_desperate(&series, &plan, Floor::P720, PickedBy::Typed)
            .is_err()
    );
    assert_eq!(transport.fetches(), 0);
    let approved = app.confirm_desperate(&series, &plan, Floor::Anything, PickedBy::Typed)?;
    let before = search.calls();
    let reports = app
        .fetch_desperate(approved, Arc::new(|_| {}), &CancelHandle::new())
        .await?;
    assert_eq!(search.calls(), before);
    assert_eq!(
        reports
            .iter()
            .map(|(season, _)| *season)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(
        reports
            .iter()
            .flat_map(|(_, r)| &r.episodes)
            .all(|(_, outcome)| matches!(outcome, EpisodeOutcome::Saved(_)))
    );
    let fetches = transport.seen();
    assert!(fetches.iter().any(|seen| seen.url.contains("-BEST")));
    assert_eq!(
        fetches
            .iter()
            .filter(|seen| seen.url.contains("/bulk-first/"))
            .count(),
        2
    );
    assert_eq!(
        fetches
            .iter()
            .filter(|seen| seen.url.contains("/bulk-second/"))
            .count(),
        1
    );
    Ok(())
}

#[tokio::test]
async fn bulk_stops_after_failure_instead_of_starting_later_seasons() -> TestResult {
    use usenaut_core::{
        download::CancelHandle, error::Error as CoreError, get::Floor, history::PickedBy,
        prefs::Bar,
    };

    let search = Arc::new(FakeSearch::by_query(vec![
        (
            "Test Show s01",
            page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?,
        ),
        (
            "Test Show s02",
            page(&["Test.Show.S02E01.1080p.WEB.h264-LAB"])?,
        ),
    ]));
    let transport = Arc::new(FakeTransport::failing(vec![CoreError::Unsupported {
        what: "fixture transfer failure".into(),
    }]));
    let (app, _tmp) = rig(
        Arc::new(metadata()),
        search,
        VideoPrefs::defaults()?,
        transport.clone(),
    )?;
    let series = app.start_series(&test_show(), "test".into()).await?;
    let plan = app.desperate_plan(&series, Floor::P720, Bar::P1080)?;
    let cancel = CancelHandle::new();
    cancel.cancel();
    let pre = app.confirm_desperate(&series, &plan, Floor::P720, PickedBy::Typed)?;
    let reports = app.fetch_desperate(pre, Arc::new(|_| {}), &cancel).await?;
    assert!(reports.is_empty());
    assert_eq!(transport.fetches(), 0);
    let approved = app.confirm_desperate(&series, &plan, Floor::P720, PickedBy::Typed)?;
    let reports = app
        .fetch_desperate(approved, Arc::new(|_| {}), &CancelHandle::new())
        .await?;
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].0, 1);
    assert_eq!(reports[0].1.failed(), 1);
    assert_eq!(transport.fetches(), 1);
    Ok(())
}

#[tokio::test]
async fn history_change_after_confirmation_blocks_download_before_any_write() -> TestResult {
    use usenaut_core::{
        download::CancelHandle,
        get::Floor,
        history::{DownloadRecord, MediaKind, PickedBy},
        prefs::Bar,
    };

    let search = Arc::new(FakeSearch::by_query(vec![(
        "Test Show s01",
        page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?,
    )]));
    let transport = Arc::new(FakeTransport::failing(Vec::new()));
    let (app, tmp) = rig(
        Arc::new(metadata()),
        search,
        VideoPrefs::defaults()?,
        transport.clone(),
    )?;
    let series = app.start_series(&test_show(), "test".into()).await?;
    let plan = app.desperate_plan(&series, Floor::P720, Bar::P1080)?;
    let approved = app.confirm_desperate(&series, &plan, Floor::P720, PickedBy::Typed)?;
    let history = History::open_in(&tmp.path().join("data"))?;
    history.record_download(&DownloadRecord {
        at: "2026-12-16 12:00".into(),
        choice: None,
        kind: MediaKind::Tv,
        title: "Test Show".into(),
        year: Some(2020),
        season: Some(1),
        episode: Some(1),
        path: tmp.path().join("already-owned.mkv"),
        size: 100,
        release: "already-owned.mkv".into(),
        group: None,
        score: 0,
        breakdown: vec![],
    })?;
    assert!(
        app.fetch_desperate(approved, Arc::new(|_| {}), &CancelHandle::new())
            .await
            .is_err()
    );
    assert_eq!(transport.fetches(), 0);
    assert_eq!(
        app.desperate_plan(&series, Floor::P720, Bar::P1080)?
            .seasons[0]
            .have,
        [1]
    );
    Ok(())
}

#[tokio::test]
async fn bulk_breaks_equal_scores_in_favor_of_the_common_release() -> TestResult {
    use usenaut_core::{get::Floor, prefs::Bar};
    let search = Arc::new(FakeSearch::by_query(vec![(
        "Test Show s01",
        page(&[
            "Test.Show.S01E01.1080p.WEB.h264-AAA",
            "Test.Show.S01E01.1080p.WEB.h264-COMMON",
            "Test.Show.S01E02.1080p.WEB.h264-COMMON",
        ])?,
    )]));
    let (app, _tmp) = rig(
        Arc::new(metadata()),
        search,
        VideoPrefs::defaults()?,
        Arc::new(FakeTransport::failing(Vec::new())),
    )?;
    let series = app.start_series(&test_show(), "test".into()).await?;
    let session = series.seasons.get(&1).ok_or("no retained season")?;
    let rows = session
        .rows_by_episode()
        .get(&1)
        .ok_or("no eligible rows")?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].score, rows[1].score);
    let plan = app.desperate_plan(&series, Floor::P720, Bar::P1080)?;
    assert_eq!(plan.seasons[0].fetch.len(), 2);
    assert!(
        plan.seasons[0]
            .fetch
            .iter()
            .all(|ep| ep.candidate.row.name.ends_with("-COMMON"))
    );
    Ok(())
}

struct Pages {
    pages: Vec<SearchPage>,
}
#[async_trait::async_trait]
impl SearchBackend for Pages {
    async fn search(
        &self,
        query: &usenaut_core::easynews::SearchQuery,
    ) -> usenaut_core::error::Result<SearchPage> {
        let mut page = self.pages[0].clone();
        if !query.text.to_lowercase().ends_with("s01") {
            page.num_pages = 0;
            page.total = 0;
            page.returned = 0;
            page.rows.clear();
            return Ok(page);
        }
        let pos = query.page.saturating_sub(1) as usize;
        page = self
            .pages
            .get(pos)
            .cloned()
            .ok_or(usenaut_core::error::Error::EasynewsHttp { status: 503 })?;
        page.page = query.page;
        Ok(page)
    }
}

#[tokio::test]
async fn bulk_rejects_repeated_later_pages_and_nonempty_totals_without_rows() -> TestResult {
    use usenaut_core::prefs::Bar;

    let mut first = page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?;
    first.num_pages = 3;
    let mut second = page(&["Test.Show.S01E02.1080p.WEB.h264-LAB"])?;
    second.num_pages = 3;
    let mut empty = page(&[])?;
    empty.num_pages = 1;
    empty.total = 2;
    for pages in [vec![first, second.clone(), second], vec![empty]] {
        let (app, _tmp) = rig(
            Arc::new(metadata()),
            Arc::new(Pages { pages }),
            VideoPrefs::defaults()?,
            Arc::new(FakeTransport::failing(Vec::new())),
        )?;
        let series = app.start_series(&test_show(), "test".into()).await?;
        assert!(app.floor_counts(&series, Bar::P1080).is_err());
    }
    Ok(())
}

async fn series_for_window(
    pages: Vec<SearchPage>,
) -> Result<(Usenaut, usenaut_core::get::SeriesSession, tempfile::TempDir), Box<dyn Error>> {
    let (app, scratch) = rig(
        Arc::new(metadata()),
        Arc::new(Pages { pages }),
        VideoPrefs::defaults()?,
        Arc::new(FakeTransport::failing(Vec::new())),
    )?;
    let series = app.start_series(&test_show(), "test".into()).await?;
    Ok((app, series, scratch))
}

#[tokio::test]
async fn bulk_blocks_a_positive_total_that_disagrees_with_unique_raw_rows() -> TestResult {
    use usenaut_core::{
        get::{Authorisation, Floor},
        prefs::Bar,
    };
    let mut first = page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?;
    first.num_pages = 2;
    first.total = 2;
    let mut second = page(&[
        "Test.Show.S01E01.1080p.WEB.h264-LAB",
        "sample-Test.Show.S01E02.1080p.WEB.h264-LAB",
    ])?;
    second.num_pages = 2;
    second.total = 3;
    let (app, series, _scratch) = series_for_window(vec![first.clone(), second.clone()]).await?;
    assert!(app.floor_counts(&series, Bar::P1080).is_err());
    let ordinary = app
        .start_get("Test Show s01", Authorisation::Asked, Arc::new(|_| {}))
        .await?
        .into_season()?;
    assert!(!ordinary.plans.is_empty());
    let single = usenaut_core::get::SeriesSession::from_season(&ordinary)?;
    assert!(app.floor_counts(&single, Bar::P1080).is_err());

    second.total = 2; // Two unique raw rows, one kept after sample rejection.
    let (app, series, _scratch) = series_for_window(vec![first, second]).await?;
    assert_eq!(
        app.desperate_plan(&series, Floor::P720, Bar::P1080)?
            .episodes,
        1
    );
    Ok(())
}

#[tokio::test]
async fn bulk_blocks_an_incorrect_positive_returned_count_on_any_page() -> TestResult {
    use usenaut_core::prefs::Bar;
    let mut first = page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?;
    first.num_pages = 2;
    first.total = 2;
    let mut second = page(&["Test.Show.S01E02.1080p.WEB.h264-LAB"])?;
    second.num_pages = 2;
    second.total = 2;
    for misplaced in [1, 2] {
        let mut pages = vec![first.clone(), second.clone()];
        pages[misplaced - 1].returned = 2;
        let (app, series, _scratch) = series_for_window(pages).await?;
        assert!(
            app.floor_counts(&series, Bar::P1080).is_err(),
            "page {misplaced}"
        );
    }
    first.total = 0;
    first.returned = 0;
    second.returned = 0;
    let (app, series, _scratch) = series_for_window(vec![first, second]).await?;
    assert_eq!(app.floor_counts(&series, Bar::P1080)?[2].1, 2);
    Ok(())
}

#[tokio::test]
async fn fd10_bulk_audio_reports_preferred_languages() -> TestResult {
    for (codes, expected) in [
        (&[][..], "any audio language"),
        (
            &["eng", "fr", "deu", "ja", "es"],
            "English or French or German or Japanese or Spanish audio",
        ),
    ] {
        let mut prefs = VideoPrefs::defaults()?;
        prefs.language.audio = codes.iter().map(|code| (*code).to_owned()).collect();
        let (app, _tmp) = rig(
            Arc::new(metadata()),
            Arc::new(FakeSearch::with_page(page(&[])?)),
            prefs,
            Arc::new(FakeTransport::failing(Vec::new())),
        )?;
        assert_eq!(app.bulk_audio(), expected);
    }
    Ok(())
}

#[tokio::test]
async fn fd10_bulk_confirmation_checks_the_planned_rows() -> TestResult {
    use usenaut_core::{get::Floor, history::PickedBy, prefs::Bar};
    let search = Arc::new(FakeSearch::by_query(vec![(
        "Test Show s01",
        page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?,
    )]));
    let (app, _tmp) = rig(
        Arc::new(metadata()),
        search,
        VideoPrefs::defaults()?,
        Arc::new(FakeTransport::failing(Vec::new())),
    )?;
    let series = app.start_series(&test_show(), String::new()).await?;
    let mut plan = app.desperate_plan(&series, Floor::P720, Bar::P1080)?;
    let season = plan
        .seasons
        .iter_mut()
        .find(|season| season.season == 1)
        .ok_or("missing first season")?;
    assert!(!season.nothing);
    assert!(season.have.is_empty());
    let entry = season.fetch.first_mut().ok_or("missing planned download")?;
    entry.candidate.row.hash = "different-row".into();
    assert!(
        app.confirm_desperate(&series, &plan, Floor::P720, PickedBy::Typed)
            .is_err()
    );
    Ok(())
}
