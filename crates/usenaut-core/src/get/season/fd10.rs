use super::Searching;
use crate::{
    config::Config,
    download::{FetchRequest, FetchedFile, ProgressSink, Transport},
    easynews::{Clock, FileType, Row, SearchBackend, SearchPage, SearchQuery},
    error::{Error, Result},
    get::{Deps, Usenaut},
    ladder::RowSource,
    metadata::{Episode, MetadataProvider, ShowMatch},
    prefs::VideoPrefs,
    rank::{Candidate, Scored},
    request::parse_request,
    secrets::{EasynewsCredentials, Secret, Secrets},
};
use serde_json::json;
use std::{sync::Arc, time::Duration};

type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

struct Offline;

#[async_trait::async_trait]
impl SearchBackend for Offline {
    async fn search(&self, _: &SearchQuery) -> Result<SearchPage> {
        Err(Error::EasynewsHttp { status: 503 })
    }
}

#[async_trait::async_trait]
impl MetadataProvider for Offline {
    async fn find_show(&self, _: &str, _: Option<u16>) -> Result<Vec<ShowMatch>> {
        Ok(Vec::new())
    }
    async fn episodes(&self, _: u32, _: u32) -> Result<Vec<Episode>> {
        Err(Error::Metadata {
            message: "fixture metadata is offline".into(),
        })
    }
    async fn seasons(&self, _: u32) -> Result<Vec<u32>> {
        Ok(Vec::new())
    }
    async fn latest_aired_season(&self, _: u32) -> Result<Option<u32>> {
        Ok(None)
    }
}

#[async_trait::async_trait]
impl Clock for Offline {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
    async fn sleep(&self, _: Duration) {}
}

#[async_trait::async_trait]
impl Transport for Offline {
    async fn fetch(&self, _: FetchRequest, _: ProgressSink) -> Result<FetchedFile> {
        panic!("season search cannot fetch files")
    }
}

pub(in crate::get) fn app(tmp: &tempfile::TempDir) -> Result<Usenaut> {
    Ok(Usenaut::new(
        Config::default(),
        Secrets {
            easynews: EasynewsCredentials {
                username: "fixture".into(),
                password: Secret::new("fixture"),
            },
            tmdb_api_key: None,
            indexer_api_key: None,
        },
        VideoPrefs::defaults()?,
        Deps {
            search: Arc::new(Offline),
            transport: Arc::new(Offline),
            clock: Arc::new(Offline),
            home: tmp.path().into(),
            llm: None,
            metadata: Arc::new(Offline),
        },
    ))
}

pub(in crate::get) fn row(marker: &str) -> serde_json::Result<Row> {
    serde_json::from_value(json!({
        "hash": marker, "fn": format!("Example.Show.{marker}.1080p.WEB.x264-LAB"),
        "extension": ".mkv", "sig": "fixture", "rawSize": 5000000000u64,
        "type": "VIDEO", "runtime": 3600, "xres": 1920, "yres": 1080,
        "alangs": ["eng"]
    }))
}

pub(in crate::get) fn source(
    query: &str,
    scene_episode: bool,
    number: u32,
    rows: Vec<Row>,
) -> serde_json::Result<RowSource> {
    let mut page: SearchPage = serde_json::from_value(json!({
        "page": number, "numPages": 3, "sid": "fixture", "downURL": "https://fixture.invalid/download",
        "dlFarm": "fixture", "dlPort": 443, "data": []
    }))?;
    page.rows = rows;
    Ok(RowSource {
        query: query.into(),
        scene_episode,
        file_type: FileType::Video,
        page: Arc::new(page),
    })
}

#[test]
fn agent_rows_keep_distinct_signing_pages_and_share_the_same_page() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let app = app(&tmp)?;
    let mut search = Searching::new(&app, parse_request("Example Show s01"), None, 1);
    for (marker, query, scene, number, expected_pages) in [
        ("S01E01", "example show s01", false, 1, 1),
        ("S01E02", "example show s01", false, 1, 1),
        ("S01E03", "example show s01", false, 2, 2),
        ("S01E04", "an alias s01", false, 1, 3),
        ("S01E05", "an alias s01", true, 1, 4),
    ] {
        let row = row(marker)?;
        let source = source(query, scene, number, vec![row.clone()])?;
        let scored = Scored {
            candidate: Candidate::from_row(&row),
            score: 0,
            parts: Vec::new(),
        };
        search.add_agent_row(scored, &source);
        assert_eq!(search.pages.len(), expected_pages, "{marker}");
        let page = &search.pages[search.page_of[marker]];
        assert_eq!(
            (page.query.as_str(), page.scene_episode, page.page.page),
            (query, scene, number)
        );
    }
    Ok(())
}

#[tokio::test]
async fn failed_gap_search_records_which_query_failed() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let app = app(&tmp)?;
    let mut search = Searching::new(&app, parse_request("Example Show s01"), None, 1);
    let query = "example show s01e02";
    assert!(search.run(query, Some(2)).await.is_err());
    assert_eq!(search.rules.len(), 1);
    let rule = &search.rules[0];
    assert_eq!(rule.rule.as_deref(), Some("episode search"));
    assert_eq!(rule.query.as_deref(), Some(query));
    assert_eq!(
        rule.attempts,
        [crate::agent::Attempt {
            query: query.into(),
            file_type: FileType::Video,
        }]
    );
    assert!(rule.failed);
    Ok(())
}

#[test]
fn reuse_only_pages_that_contain_a_single_episode_in_this_season() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let app = app(&tmp)?;
    let mut search = Searching::new(&app, parse_request("Example Show s01"), None, 1);
    search.reuse_page(
        &source("example show s01", false, 1, vec![row("S01E01E02")?])?,
        None,
    );
    assert!(search.pages.is_empty());
    assert_eq!(search.unmapped_kept, 0);
    search.reuse_page(
        &source("example show s01", false, 2, vec![row("S01E02")?])?,
        None,
    );
    assert_eq!(search.by_episode.keys().copied().collect::<Vec<_>>(), [2]);
    assert_eq!(search.pages.len(), 1);
    Ok(())
}

#[tokio::test]
async fn opening_retained_rows_survives_a_later_metadata_outage() -> TestResult {
    use crate::{
        agent::{DigDeps, Facts, Nobody, Outcome, RulesOutcome, ShowFacts, dig},
        get::Started,
        prefs::Bar,
        resolve::{Reading, Resolved},
    };
    let tmp = tempfile::tempdir()?;
    let app = app(&tmp)?;
    let text = "Example Show s01";
    let reading = Resolved {
        reading: Reading::Typed,
        reason: "fixture".into(),
    };
    let facts = Facts::new(text, reading.clone(), Bar::P1080, app.prefs.clone());
    let mut dug = dig(
        &DigDeps {
            search: &Offline,
            llm: None,
            metadata: &Offline,
            history: None,
            prefs: &app.prefs,
            behaviour: &app.config.behaviour,
        },
        facts,
        RulesOutcome::default(),
        1,
        &Nobody,
        &mut |_| {},
    )
    .await;
    let first = row("S01E01")?;
    dug.sources.insert(
        first.hash.clone(),
        source("example show s01", false, 1, vec![first.clone()])?,
    );
    dug.own_season_rows.push(Scored {
        candidate: Candidate::from_row(&first),
        score: 10,
        parts: Vec::new(),
    });
    let show = ShowFacts {
        show: ShowMatch {
            tvmaze_id: 1,
            name: "Example Show".into(),
            premiered_year: None,
            status: "Ended".into(),
        },
        season: Some(1),
        seasons: vec![1],
        episodes: vec![Episode {
            season: 1,
            number: 1,
            name: "First".into(),
            aired: true,
            airdate: None,
            runtime_mins: Some(60),
        }],
    };
    let result = app
        .open_agent_outcome(
            Outcome::Season(1),
            dug,
            show,
            crate::request::parse_request_llm(text, None).await,
            (text, reading.reason),
            None,
        )
        .await?;
    let Started::Season(season) = result else {
        return Err("expected a season".into());
    };
    assert_eq!(season.aired(), &[1]);
    assert_eq!(season.plans[0].episodes[0].candidate.row.hash, "S01E01");
    Ok(())
}
