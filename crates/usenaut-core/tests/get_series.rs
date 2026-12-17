//! The series use case through local metadata, search and history.
pub mod support;

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use support::{FakeClock, FakeMetadata, FakeSearch, FakeTransport, fixture_page};
use usenaut_core::config::Config;
use usenaut_core::easynews::{SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::Result as CoreResult;
use usenaut_core::get::{Authorisation, Deps, Started, Usenaut};
use usenaut_core::history::{DownloadRecord, History, MediaKind};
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
        VideoPrefs::defaults()?,
        Deps {
            search: backend,
            transport: Arc::new(FakeTransport::failing(Vec::new())),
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
    Ok(page)
}

#[tokio::test]
async fn series_counts_found_history_and_continues_after_search_failure() -> TestResult {
    let search = Arc::new(FakeSearch::by_query_with_failure(
        vec![
            (
                "Test Show s01",
                page(&[
                    "sample-Test.Show.S01E01.1080p.WEB.h264-LAB",
                    "sample-Test.Show.S01E02.1080p.WEB.h264-LAB",
                    "Test.Show.S02E03.1080p.WEB.h264-LAB",
                ])?,
            ),
            (
                "Test Show s03",
                page(&[
                    "Test.Show.S03E01.1080p.WEB.h264-LAB",
                    "Test.Show.S03E04.1080p.WEB.h264-LAB",
                    "Test.Show.S03E10.1080p.WEB.h264-LAB",
                    "Test.Show.S03E11.1080p.WEB.h264-LAB",
                ])?,
            ),
        ],
        Some("Test Show s04"),
    ));
    let (app, tmp) = rig(Arc::new(metadata()), search.clone())?;
    let history = History::open_in(&tmp.path().join("data"))?;
    for episode in [1, 4, 10] {
        history.record_download(&DownloadRecord {
            at: "2026-12-09 20:00".to_owned(),
            choice: None,
            kind: MediaKind::Tv,
            title: "Test Show".to_owned(),
            year: Some(2020),
            season: Some(3),
            episode: Some(episode),
            path: tmp.path().join(format!("e{episode}.mkv")),
            size: 4,
            release: "earlier.mkv".to_owned(),
            group: None,
            score: 1,
            breakdown: Vec::new(),
        })?;
    }
    let series = app
        .start_series(&test_show(), "read as TV".to_owned())
        .await?;
    assert_eq!(
        series.searched,
        [
            "Test Show s01",
            "Test Show s02",
            "Test Show s03",
            "Test Show s04"
        ]
    );
    assert_eq!(search.calls(), 4);
    assert_eq!(series.rows[0].note, "samples only");
    assert_eq!(series.rows[1].note, "nothing found");
    assert_eq!(
        (
            series.rows[2].aired,
            series.rows[2].found,
            series.rows[2].have,
            series.rows[2].best
        ),
        (10, 3, 3, Some(1080))
    );
    assert_eq!(series.rows[2].note, "you have all 3");
    assert_eq!(series.rows[3].note, "search failed");
    Ok(())
}

#[tokio::test]
async fn series_distinguishes_unmapped_rejected_and_found_rows() -> TestResult {
    let search = FakeSearch::by_query(vec![
        (
            "Test Show s01",
            page(&["Test.Show.S01.1080p.WEB.h264-LAB"])?,
        ),
        (
            "Test Show s02",
            page(&["Test.Show.S02E11.1080p.WEB.h264-LAB"])?,
        ),
        (
            "Test Show s03",
            page(&["Another.Show.S03E01.1080p.WEB.h264-LAB"])?,
        ),
        (
            "Test Show s04",
            page(&["Test.Show.S04E01.1080p.WEB.h264-LAB"])?,
        ),
    ]);
    let (app, tmp) = rig(Arc::new(metadata()), Arc::new(search))?;
    rusqlite::Connection::open(tmp.path().join("data/history.sqlite"))?
        .execute_batch("DROP TABLE downloads")?;
    let series = app
        .start_series(&test_show(), "read as TV".to_owned())
        .await?;
    assert_eq!(
        series
            .rows
            .iter()
            .map(|r| r.note.as_str())
            .take(3)
            .collect::<Vec<_>>(),
        [
            "kept rows, none a single episode",
            "kept rows, none a single episode",
            "nothing kept",
        ]
    );
    assert_eq!(series.rows[3].found, 1);
    assert_eq!(series.rows[3].have, 0);
    assert_eq!(series.banners.len(), 1);
    assert!(series.banners[0].contains("downloads"));
    Ok(())
}

struct Delayed {
    active: AtomicUsize,
    peak: AtomicUsize,
    calls: AtomicUsize,
    page: SearchPage,
}

#[async_trait]
impl SearchBackend for Delayed {
    async fn search(&self, query: &SearchQuery) -> CoreResult<SearchPage> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(active, Ordering::SeqCst);
        let delay = if query.text.ends_with("01") { 45 } else { 5 };
        tokio::time::sleep(Duration::from_millis(delay)).await;
        self.active.fetch_sub(1, Ordering::SeqCst);
        let mut page = self.page.clone();
        page.page = query.page;
        page.num_pages = 2;
        Ok(page)
    }
}

#[tokio::test]
async fn series_bounds_parallel_queries_and_preserves_season_order() -> TestResult {
    let search = Arc::new(Delayed {
        active: AtomicUsize::new(0),
        peak: AtomicUsize::new(0),
        calls: AtomicUsize::new(0),
        page: page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?,
    });
    let (app, _tmp) = rig(Arc::new(metadata()), search.clone())?;
    let series = app
        .start_series(&test_show(), "read as TV".to_owned())
        .await?;
    assert_eq!(search.peak.load(Ordering::SeqCst), 3);
    assert_eq!(search.calls.load(Ordering::SeqCst), 8);
    assert_eq!(
        series.searched,
        [
            "Test Show s01",
            "Test Show s02",
            "Test Show s03",
            "Test Show s04"
        ]
    );
    assert_eq!(
        series.rows.iter().map(|r| r.season).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    Ok(())
}

#[tokio::test]
async fn bare_show_opens_a_series_and_selection_reuses_the_show() -> TestResult {
    let metadata = Arc::new(metadata());
    let search = Arc::new(FakeSearch::with_page(page(&[])?));
    let (app, _tmp) = rig(metadata.clone(), search)?;
    let Started::Series(series) = app
        .start_get("Test Show 2020", Authorisation::Asked, Arc::new(|_| {}))
        .await?
    else {
        return Err("expected a series".into());
    };
    let before = metadata.calls();
    let selected = app.open_series_season(&series, 2).await?;
    assert_eq!(
        metadata.calls() - before,
        1,
        "only the episode list is needed"
    );
    assert!(selected.plans.is_empty());
    Ok(())
}

#[tokio::test]
async fn series_reports_top_row_size_and_audio() -> TestResult {
    let mut page = page(&["Test.Show.S01E01.720p.WEB.h264-LAB"])?;
    page.rows[0].raw_size = 751_619_277;
    page.rows[0].xres = Some(1280);
    page.rows[0].yres = Some(720);
    page.rows[0].alangs = Some(vec!["ger".to_owned(), "eng".to_owned()]);
    let search = Arc::new(FakeSearch::by_query(vec![("Test Show s01", page)]));
    let (app, _tmp) = rig(Arc::new(metadata()), search)?;
    let series = app
        .start_series(&test_show(), "read as TV".to_owned())
        .await?;
    assert_eq!(series.rows[0].best, Some(720));
    assert_eq!(series.rows[0].note, "0.7 GiB · ger, eng");
    Ok(())
}

#[tokio::test]
async fn series_without_aired_seasons_stops_before_search() -> TestResult {
    let provider = FakeMetadata::with_show(test_show(), vec![ep(1, 1, None)]);
    let search = Arc::new(FakeSearch::with_page(page(&[])?));
    let (app, _tmp) = rig(Arc::new(provider), search.clone())?;
    match app
        .start_series(&test_show(), "read as TV".to_owned())
        .await
    {
        Err(error) => assert!(
            error
                .to_string()
                .contains("Test Show: no season has aired yet")
        ),
        Ok(_) => return Err("expected no aired season".into()),
    }
    assert_eq!(search.calls(), 0);
    Ok(())
}

struct SameName {
    lookups: AtomicUsize,
}

#[async_trait]
impl usenaut_core::metadata::MetadataProvider for SameName {
    async fn find_show(&self, _title: &str, year: Option<u16>) -> CoreResult<Vec<ShowMatch>> {
        let first = self.lookups.fetch_add(1, Ordering::SeqCst) == 0;
        let desired = show(9, "Test Show", 2020);
        let older = show(4, "Test Show", 1980);
        Ok(if first && year == Some(2020) {
            vec![desired, older]
        } else {
            vec![older, desired]
        })
    }

    async fn seasons(&self, id: u32) -> CoreResult<Vec<u32>> {
        assert_eq!(id, 9);
        Ok(vec![1])
    }

    async fn episodes(&self, id: u32, season: u32) -> CoreResult<Vec<Episode>> {
        assert_eq!(id, 9);
        Ok(vec![ep(season, 1, Some(PAST))])
    }

    async fn latest_aired_season(&self, id: u32) -> CoreResult<Option<u32>> {
        Ok(self.seasons(id).await?.first().copied())
    }
}

#[tokio::test]
async fn open_series_season_keeps_the_selected_show_limit_and_ignored_notice() -> TestResult {
    let metadata = Arc::new(SameName {
        lookups: AtomicUsize::new(0),
    });
    let mut page = page(&[
        "Test.Show.S01E01.1080p.WEB.h264-LAB",
        "Test.Show.S01E01.720p.WEB.h264-LOW",
    ])?;
    page.rows[1].yres = Some(720);
    page.rows[1].xres = Some(1280);
    let (app, _tmp) = rig(
        metadata.clone(),
        Arc::new(FakeSearch::by_query(vec![("Test Show s01", page)])),
    )?;
    let Started::Series(series) = app
        .start_get(
            "Test Show 2020 no 1080p but nothing huge",
            Authorisation::Asked,
            Arc::new(|_| {}),
        )
        .await?
    else {
        return Err("expected series".into());
    };
    assert_eq!(series.show.tvmaze_id, 9);
    assert_eq!(series.rows[0].best, Some(720));
    let season = app.open_series_season(&series, 1).await?;
    assert_eq!(metadata.lookups.load(Ordering::SeqCst), 1);
    assert_eq!(season.ignored_clause.as_deref(), Some("but nothing huge"));
    assert!(!season.plans.is_empty());
    for plan in &season.plans {
        assert_eq!(plan.episodes[0].candidate.resolution, Some(720));
    }
    Ok(())
}

#[tokio::test]
async fn fd10_series_distinguishes_samples_from_wrong_season_rows() -> TestResult {
    let search = Arc::new(FakeSearch::by_query(vec![
        (
            "Test Show s01",
            page(&["Test.Show.S01E01.1080p.WEB.h264-LAB.sample"])?,
        ),
        (
            "Test Show s02",
            page(&["Test.Show.S01E01.1080p.WEB.h264-LAB"])?,
        ),
    ]));
    let (app, _tmp) = rig(Arc::new(metadata()), search)?;
    let series = app.start_series(&test_show(), "fixture".into()).await?;
    assert_eq!(series.rows[0].note, "samples only");
    assert_eq!(series.rows[1].note, "nothing kept");
    Ok(())
}
