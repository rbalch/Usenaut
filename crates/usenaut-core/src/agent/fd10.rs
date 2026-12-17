use super::{
    DigDeps, DigEnd, Dug, Facts, FileType, Move, ShowFacts, StepRecord, execute, initial_step,
};
use crate::{
    config::BehaviourConfig,
    easynews::{Row, SearchBackend, SearchPage, SearchQuery},
    error::{Error, Result},
    metadata::{Episode, MetadataProvider, ShowMatch},
    prefs::{Bar, VideoPrefs},
    rank::{Candidate, Dropped, Ranking},
    request::parse_request,
    resolve::{Reading, Resolved},
};
use serde_json::json;

type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

fn row(name: &str, hash: &str, size: u64, seconds: u32) -> serde_json::Result<Row> {
    serde_json::from_value(json!({
        "hash": hash, "fn": name, "extension": ".mkv", "sig": "fixture",
        "rawSize": size, "type": "VIDEO", "runtime": seconds, "xres": 1920,
        "yres": 1080, "alangs": ["eng"]
    }))
}

fn page(page: u32, pages: u32, rows: Vec<Row>) -> serde_json::Result<SearchPage> {
    let mut result: SearchPage = serde_json::from_value(json!({
        "page": page, "numPages": pages, "sid": format!("fixture-page-{page}"),
        "downURL": "https://fixture.invalid/download", "dlFarm": "fixture",
        "dlPort": 443, "data": []
    }))?;
    result.rows = rows;
    Ok(result)
}

fn episode(season: u32, number: u32, aired: bool, runtime_mins: u32) -> Episode {
    Episode {
        season,
        number,
        aired,
        runtime_mins: Some(runtime_mins),
        name: format!("Episode {number}"),
        airdate: None,
    }
}

struct Metadata(Vec<Episode>);

#[async_trait::async_trait]
impl MetadataProvider for Metadata {
    async fn find_show(&self, _: &str, _: Option<u16>) -> Result<Vec<ShowMatch>> {
        Ok(Vec::new())
    }
    async fn episodes(&self, _: u32, season: u32) -> Result<Vec<Episode>> {
        Ok(self
            .0
            .iter()
            .filter(|episode| episode.season == season)
            .cloned()
            .collect())
    }
    async fn seasons(&self, _: u32) -> Result<Vec<u32>> {
        Ok(vec![1, 2])
    }
    async fn latest_aired_season(&self, _: u32) -> Result<Option<u32>> {
        Ok(Some(2))
    }
    async fn other_names(&self, _: u32, _: &str) -> Result<Vec<String>> {
        Ok(vec!["Another Show Name".into()])
    }
}

struct Pages(Vec<SearchPage>);
#[async_trait::async_trait]
impl SearchBackend for Pages {
    async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        self.0
            .get(query.page.saturating_sub(1) as usize)
            .cloned()
            .ok_or_else(|| Error::Unsupported {
                what: format!("no fixture page {}", query.page),
            })
    }
}

fn facts(text: &str, episodes: Option<Vec<Episode>>) -> Result<Facts> {
    let mut facts = Facts::new(
        text,
        Resolved {
            reading: Reading::Typed,
            reason: "fixture".into(),
        },
        Bar::P1080,
        VideoPrefs::defaults()?,
    );
    facts.request = Some(parse_request(text));
    facts.show = episodes.map(|episodes| ShowFacts {
        show: ShowMatch {
            tvmaze_id: 12,
            name: "Example Show".into(),
            premiered_year: None,
            status: "Ended".into(),
        },
        season: facts.request.as_ref().and_then(|request| request.season),
        seasons: vec![1, 2],
        episodes,
    });
    Ok(facts)
}

async fn search_move(
    mut facts: Facts,
    mv: Move,
    pages: Vec<SearchPage>,
    metadata: Metadata,
) -> (Facts, Dug, StepRecord) {
    let prefs = facts.prefs.clone();
    let search = Pages(pages);
    let deps = DigDeps {
        search: &search,
        llm: None,
        metadata: &metadata,
        history: None,
        prefs: &prefs,
        behaviour: &BehaviourConfig::default(),
    };
    let request = parse_request(&facts.typed);
    let runtime = facts.runtime_mins;
    let mut dug = Dug::new(DigEnd::NoLlm);
    let mut step = StepRecord {
        n: 1,
        mv: Some(mv),
        ..StepRecord::default()
    };
    execute(
        &deps,
        &mut facts,
        &request,
        runtime,
        &mut dug,
        &mut Default::default(),
        &mut step,
    )
    .await;
    (facts, dug, step)
}

fn search(query: &str) -> Move {
    Move::Search {
        query: query.into(),
    }
}

#[test]
fn search_record_reports_query_and_all_dropped_rows() -> TestResult {
    let candidate = Candidate::from_row(&row("sample", "sample", 1, 1)?);
    let drop = Dropped {
        candidate,
        reasons: vec!["sample".into()],
    };
    let ranking = Ranking {
        candidates: Vec::new(),
        dropped: vec![drop.clone(), drop],
        clear_winner: false,
    };
    let step = initial_step("example show s01", FileType::Video, 2, &ranking, true);
    assert_eq!(step.rule.as_deref(), Some("search"));
    assert!(step.meets_bar);
    assert_eq!(
        step.rule_line(),
        "search \"example show s01\": 2 rows · 0 kept (2 sample)"
    );
    Ok(())
}

#[tokio::test]
async fn episode_searches_only_offer_the_full_season_after_a_season_query() -> TestResult {
    let episodes = vec![
        episode(1, 1, true, 60),
        episode(1, 2, true, 60),
        episode(1, 3, false, 20),
    ];
    for (query, scope, complete) in [
        ("example show s01", None, true),
        ("example show season 1", None, false),
        ("example.show.s01e01", Some(1), false),
    ] {
        let first = row(
            "Example.Show.S01E01.1080p.WEB.x264-LAB",
            "e1",
            5_000_000_000,
            3600,
        )?;
        let later = row(
            "Example.Show.S01E02.1080p.WEB.x264-LAB",
            "e2",
            5_000_000_000,
            3600,
        )?;
        let future = row(
            "Example.Show.S01E03.1080p.WEB.x264-LAB",
            "e3",
            5_000_000_000,
            3600,
        )?;
        let short = row(
            "Example.Show.S01E01.1080p.WEB.x264-SHORT",
            "short",
            5_000_000_000,
            1200,
        )?;
        let mut input = facts("Example Show s01e01", Some(episodes.clone()))?;
        input.runtime_mins = Some(60);
        let (_, dug, step) = search_move(
            input,
            search(query),
            vec![
                page(1, 2, vec![first])?,
                page(2, 2, vec![later, short, future])?,
            ],
            Metadata(episodes.clone()),
        )
        .await;
        assert_eq!(dug.tv_pages.len(), 2, "{query}");
        assert!(
            dug.tv_pages.iter().all(|page| page.only == scope),
            "{query}"
        );
        assert_eq!(dug.season_pages.contains_key(&1), complete, "{query}");
        assert_eq!(
            step.season_found,
            scope.is_none().then_some((1, 2)),
            "{query}"
        );
        assert_eq!(dug.sources["e2"].page.page, 2, "{query}");
        assert_eq!(step.kept, 1, "{step:?}");
    }
    Ok(())
}

#[tokio::test]
async fn searching_another_season_does_not_add_rows_to_episode_refinement() -> TestResult {
    let episodes = vec![
        episode(1, 1, true, 60),
        episode(2, 1, true, 50),
        episode(2, 2, false, 50),
    ];
    let (_, dug, step) = search_move(
        facts("Example Show s01e01", Some(episodes.clone()))?,
        Move::Season { n: 2 },
        vec![page(
            1,
            1,
            vec![
                row(
                    "Example.Show.S02E01.1080p.WEB.x264-LAB",
                    "aired",
                    5_000_000_000,
                    3600,
                )?,
                row(
                    "Example.Show.S02E02.1080p.WEB.x264-LAB",
                    "future",
                    5_000_000_000,
                    3600,
                )?,
            ],
        )?],
        Metadata(episodes),
    )
    .await;
    assert!(dug.episode_rows.is_empty());
    assert!(dug.episode_pages.is_empty());
    assert_eq!(step.kept, 1, "{step:?}");
    Ok(())
}

#[tokio::test]
async fn repeated_first_film_row_ends_the_search_window() -> TestResult {
    let first = row(
        "Sample.Film.1080p.WEB.x264-LAB",
        "first",
        5_000_000_000,
        3600,
    )?;
    let later = row(
        "Sample.Film.1080p.WEB.x264-LAB",
        "later",
        5_000_000_000,
        3600,
    )?;
    let (_, dug, step) = search_move(
        facts("Sample Film", None)?,
        search("sample film"),
        vec![
            page(1, 2, vec![first.clone()])?,
            page(2, 2, vec![first, later])?,
        ],
        Metadata(Vec::new()),
    )
    .await;
    assert_eq!(step.found, 1);
    assert!(!dug.sources.contains_key("later"));
    Ok(())
}

struct ChooseAliases;

#[async_trait::async_trait]
impl crate::llm::LlmClient for ChooseAliases {
    async fn chat_json(
        &self,
        _: &crate::llm::Job,
        _: &str,
        prompt: &str,
        schema_name: &str,
        _: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        if schema_name == "name_rescue" {
            return Ok(json!({"names":[{"id":"n2","source":"bluray"}]}));
        }
        if prompt.contains("another show name s01") {
            return Ok(json!({"move":"stop","reason":"saw the alias","question":"","options":[]}));
        }
        let id = prompt
            .lines()
            .find_map(|line| {
                line.trim()
                    .split_once(": ")
                    .filter(|(_, label)| *label == "\"other names\"")
                    .map(|(id, _)| id.trim_end_matches(':'))
            })
            .ok_or_else(|| Error::Unsupported {
                what: "no alias move".into(),
            })?;
        Ok(json!({"move":id,"reason":"try aliases","question":"","options":[]}))
    }
}

#[tokio::test]
async fn other_names_adds_provider_aliases_to_the_next_search_menu() -> TestResult {
    let facts = facts("Example Show s01e01", Some(vec![episode(1, 1, true, 60)]))?;
    let prefs = facts.prefs.clone();
    let search = Pages(Vec::new());
    let result = super::dig(
        &DigDeps {
            search: &search,
            llm: Some(&ChooseAliases),
            metadata: &Metadata(Vec::new()),
            history: None,
            prefs: &prefs,
            behaviour: &BehaviourConfig::default(),
        },
        facts,
        super::RulesOutcome::default(),
        2,
        &super::Nobody,
        &mut |_| {},
    )
    .await;
    assert_eq!(result.steps[0].mv, Some(Move::OtherNames));
    assert_eq!(result.steps[0].kept, 1);
    assert_eq!(
        result.end,
        DigEnd::Stopped {
            reason: "saw the alias".into()
        }
    );
    Ok(())
}

#[tokio::test]
async fn requested_episode_can_be_found_before_its_metadata_and_drops_are_counted() -> TestResult {
    let (_, _, step) = search_move(
        facts("Example Show s01e01", Some(Vec::new()))?,
        search("example.show.s01e01"),
        vec![page(
            1,
            1,
            vec![
                row(
                    "Example.Show.S01E01.1080p.WEB.x264-LAB",
                    "episode",
                    5_000_000_000,
                    3600,
                )?,
                row(
                    "Example.Show.S01E01.1080p.WEB.x264-LAB.sample",
                    "sample-a",
                    5_000_000,
                    4,
                )?,
                row(
                    "Example.Show.S01E01.1080p.WEB.x264-OTHER.sample",
                    "sample-b",
                    5_000_000,
                    4,
                )?,
            ],
        )?],
        Metadata(Vec::new()),
    )
    .await;
    assert_eq!(step.kept, 1, "{step:?}");
    assert!(step.dropped.contains(&("sample".into(), 2)), "{step:?}");
    Ok(())
}

#[tokio::test]
async fn season_option_needs_matching_retained_results() -> TestResult {
    let episodes = vec![episode(1, 1, true, 60)];
    let source = page(
        1,
        1,
        vec![row(
            "Example.Show.S01E01.1080p.WEB.x264-LAB",
            "episode",
            5_000_000_000,
            3600,
        )?],
    )?;
    for (typed, offered) in [("Example Show s01", true), ("Example Show s01e01", false)] {
        let (facts, dug, step) = search_move(
            facts(typed, Some(episodes.clone()))?,
            search("example.show.s01e01"),
            vec![source.clone()],
            Metadata(episodes.clone()),
        )
        .await;
        assert_eq!(step.kept, 1);
        let options = super::questions::outcomes(
            &facts,
            &dug,
            &DigDeps {
                search: &Pages(Vec::new()),
                llm: None,
                metadata: &Metadata(Vec::new()),
                history: None,
                prefs: &facts.prefs,
                behaviour: &BehaviourConfig::default(),
            },
        );
        let season = options
            .iter()
            .find(|entry| entry.option.id == "open_season:1");
        assert_eq!(
            season.map(|entry| entry.option.backed_by.as_str()),
            offered.then_some("from step 1")
        );
    }
    let facts = facts("Example Show s01", Some(episodes))?;
    let empty = Dug::new(DigEnd::NoLlm);
    let options = super::questions::outcomes(
        &facts,
        &empty,
        &DigDeps {
            search: &Pages(Vec::new()),
            llm: None,
            metadata: &Metadata(Vec::new()),
            history: None,
            prefs: &facts.prefs,
            behaviour: &BehaviourConfig::default(),
        },
    );
    assert!(
        options
            .iter()
            .all(|entry| entry.option.id != "open_season:1")
    );
    Ok(())
}

#[tokio::test]
async fn bulk_options_count_only_aired_missing_episodes_with_matching_retained_rows() -> TestResult
{
    use crate::history::{DownloadRecord, History, MediaKind};
    let tmp = tempfile::tempdir()?;
    let history = History::open_in(tmp.path())?;
    history.record_download(&DownloadRecord {
        at: "2024-07-01 00:00".into(),
        choice: None,
        kind: MediaKind::Tv,
        title: "Example Show".into(),
        year: None,
        season: Some(1),
        episode: Some(1),
        path: tmp.path().join("owned.mkv"),
        size: 1,
        release: "already-owned".into(),
        group: None,
        score: 0,
        breakdown: Vec::new(),
    })?;
    let episodes = vec![
        episode(1, 1, true, 60),
        episode(1, 2, true, 60),
        episode(1, 3, false, 60),
    ];
    let mut input = facts("Example Show s01e01", Some(episodes.clone()))?;
    input.show.as_mut().ok_or("missing show")?.seasons = vec![1];
    let (facts, mut dug, _) = search_move(
        input,
        search("example show s01"),
        vec![page(
            1,
            1,
            vec![
                row(
                    "Example.Show.S01E01.1080p.WEB.x264-LAB",
                    "e1",
                    5_000_000_000,
                    3600,
                )?,
                row(
                    "Example.Show.S01E02.1080p.WEB.x264-LAB",
                    "e2",
                    5_000_000_000,
                    3600,
                )?,
                row(
                    "Example.Show.S01E03.1080p.WEB.x264-LAB",
                    "e3",
                    5_000_000_000,
                    3600,
                )?,
            ],
        )?],
        Metadata(episodes.clone()),
    )
    .await;
    let counts = |dug: &Dug| {
        super::questions::outcomes(
            &facts,
            dug,
            &DigDeps {
                search: &Pages(Vec::new()),
                llm: None,
                metadata: &Metadata(episodes.clone()),
                history: Some(&history),
                prefs: &facts.prefs,
                behaviour: &BehaviourConfig::default(),
            },
        )
        .into_iter()
        .find(|entry| entry.option.id == "go_desperate")
        .map(|entry| entry.option.text)
    };
    let evidence = dug.season_pages.get_mut(&1).ok_or("missing evidence")?;
    evidence.episodes.push(episode(2, 3, true, 60));
    assert!(counts(&dug).is_some_and(|text| text.ends_with("(1 new; you have 1)")));
    dug.tv_pages[0].only = Some(1);
    assert!(counts(&dug).is_some_and(|text| text.ends_with("(0 new; you have 1)")));
    Ok(())
}

#[tokio::test]
async fn best_result_keeps_the_stronger_result_and_the_first_tie() -> TestResult {
    let episodes = vec![episode(1, 1, true, 60)];
    let mut facts = facts("Example Show s01", Some(episodes.clone()))?;
    facts.prefs.weights.size = 0;
    let mut weaker = row(
        "Example.Show.S01E01.720p.WEB.x264-WEAK",
        "weak",
        4_000_000_000,
        3600,
    )?;
    weaker.xres = Some(1280);
    weaker.yres = Some(720);
    let first = row(
        "Example.Show.S01E01.1080p.WEB.x264-FIRST",
        "first",
        5_000_000_000,
        3600,
    )?;
    let tied = row(
        "Example.Show.S01E01.1080p.WEB.x264-TIED",
        "tied",
        5_100_000_000,
        3600,
    )?;
    let (_, dug, step) = search_move(
        facts,
        search("example show s01"),
        vec![page(1, 1, vec![weaker, first, tied])?],
        Metadata(episodes),
    )
    .await;
    assert_eq!(dug.rows.len(), 3);
    assert_eq!(dug.rows[0].score, dug.rows[1].score);
    assert!(dug.rows[1].score > dug.rows[2].score);
    assert_eq!(step.best, Some(super::brief(&dug.rows[0])));
    assert_ne!(
        dug.rows[0].candidate.row.raw_size,
        dug.rows[1].candidate.row.raw_size
    );
    Ok(())
}

struct Routes(Vec<(String, FileType, Vec<Row>)>);

#[async_trait::async_trait]
impl SearchBackend for Routes {
    async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        let rows = self
            .0
            .iter()
            .find(|(text, kind, _)| text == &query.text.to_lowercase() && *kind == query.file_type)
            .map(|(_, _, rows)| rows.clone())
            .unwrap_or_default();
        page(1, 1, rows).map_err(|e| Error::Unsupported {
            what: e.to_string(),
        })
    }
}

fn archive(name: &str, passworded: bool) -> serde_json::Result<Vec<Row>> {
    [".rar", ".r00", ".r01"]
        .iter()
        .map(|ext| {
            serde_json::from_value(json!({
                "hash": format!("{name}{ext}"), "fn": name, "extension": ext,
                "rawSize": 3000000000u64, "runtime": 0, "xres": 0, "yres": 0, "vcodec": "NONE",
                "passwd": passworded, "poster": "fixture-poster",
                "subject": format!("\"{name}{ext}\" yEnc (1/1)"), "ts": 1700000000,
                "type": "ARCHIVE", "sig": "fixture"
            }))
        })
        .collect()
}

#[tokio::test]
async fn archive_moves_count_only_touched_sets_and_preserve_search_provenance() -> TestResult {
    use crate::ladder::{Case, Provenance, RowSource, Step, climb_with, rank_agent_archives};
    use std::sync::Arc;
    let existing = archive("Example.Film.720p.WEB-DL.x264-OLD", false)?;
    let existing_hash = existing[0].hash.clone();
    let found = archive("Example.Film.1080p.WEB-DL.x264-NEW", false)?;
    let found_hash = found[0].hash.clone();
    let protected = archive("Example.Film.1080p.WEB-DL.x264-LOCKED", true)?;
    let mut facts = facts("Example Film", None)?;
    let request = parse_request("Example Film");
    let behaviour = BehaviourConfig::default();
    let prefs = facts.prefs.clone();
    let backend = Routes(vec![(
        "example film".into(),
        FileType::Archive,
        existing.clone(),
    )]);
    let mut climb = climb_with(
        &backend,
        None,
        &Case {
            request: &request,
            facts: None,
            prefs: &prefs,
            behaviour: &behaviour,
            bar: Bar::P1080,
            max_step: Step::Archives,
        },
        1,
        None,
        &mut |_| {},
    )
    .await?;
    let original = climb
        .rule_steps
        .iter()
        .find(|record| record.rule.as_deref() == Some("title ladder 3"))
        .ok_or("missing archive rule")?;
    assert_eq!(
        (original.found, original.kept, original.meets_bar),
        (3, 1, false)
    );
    let archive_source = |query: &str, rows| -> serde_json::Result<RowSource> {
        Ok(RowSource {
            query: query.into(),
            file_type: FileType::Archive,
            scene_episode: false,
            page: Arc::new(page(1, 1, rows)?),
        })
    };
    facts.archive_pool = Some(climb.pool.clone());
    let mut dug = Dug::new(DigEnd::NoLlm);
    dug.archive_pages.push(archive_source(
        "example film 2024",
        [found, protected].concat(),
    )?);
    let mut step = StepRecord {
        n: 1,
        ..StepRecord::default()
    };
    let mut dropped = Default::default();
    rank_agent_archives(
        &mut facts,
        &mut dug,
        &request,
        Some(100),
        &behaviour,
        &mut step,
        &mut dropped,
    );
    assert_eq!(step.kept, 1);
    assert!(step.meets_bar);
    assert_eq!(dropped.get("passworded"), Some(&1));
    assert_eq!(dug.rows[0].candidate.row.hash, found_hash);
    let mut high_bar = self::facts("Example Film", None)?;
    high_bar.bar = Bar::P2160;
    let mut rejected = Dug::new(DigEnd::NoLlm);
    rejected.archive_pages = dug.archive_pages.clone();
    let mut high_step = StepRecord::default();
    rank_agent_archives(
        &mut high_bar,
        &mut rejected,
        &request,
        Some(100),
        &behaviour,
        &mut high_step,
        &mut Default::default(),
    );
    assert_eq!(high_step.kept, 1);
    assert!(!high_step.meets_bar);

    dug.archive_pages
        .push(archive_source("example film alternate", existing)?);
    climb.absorb_agent(&dug, &request, None, &prefs, &behaviour);
    assert!(matches!(
        climb.provenance.get(&found_hash),
        Some(Provenance::Inkling { step: 1, .. })
    ));
    let Some(Provenance::Archive { queries }) = climb.provenance.get(&existing_hash) else {
        return Err("missing prior archive provenance".into());
    };
    assert_eq!(
        queries,
        &[
            ("example film".into(), false),
            ("example film alternate".into(), false)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn film_rule_steps_report_only_their_own_rows_and_note_skipped_facts() -> TestResult {
    use crate::ladder::{Case, Step, climb_with};
    let request = parse_request("Example Film 2024");
    let prefs = VideoPrefs::defaults()?;
    let metadata = crate::metadata::FilmFacts {
        tmdb_id: 1,
        title: "Example Film".into(),
        year: Some(2024),
        runtime_mins: None,
        imdb_id: None,
        original_title: "Example Film".into(),
        original_language: "en".into(),
        alternative_titles: vec![crate::metadata::AltTitle {
            country: "US".into(),
            title: "Example Film Alternate".into(),
        }],
        collection: Vec::new(),
    };
    let mut item = row(
        "Example.Film.2024.1080p.WEB-DL.x264-LAB",
        "video",
        9_000_000_000,
        7200,
    )?;
    item.alangs = Some(vec!["eng".into()]);
    let backend = Routes(vec![(
        "example film 2024".into(),
        FileType::Video,
        vec![item],
    )]);
    let mut case = Case {
        request: &request,
        facts: Some(&metadata),
        prefs: &prefs,
        behaviour: &BehaviourConfig::default(),
        bar: Bar::P2160,
        max_step: Step::Phrases,
    };
    let climb = climb_with(
        &backend,
        None,
        &case,
        1,
        Some("example film 2024"),
        &mut |_| {},
    )
    .await?;
    assert_eq!(
        (climb.rule_steps[0].kept, climb.rule_steps[0].meets_bar),
        (1, false)
    );
    assert!(climb.rule_steps.iter().skip(1).any(|step| step.found == 0));
    assert!(
        climb
            .rule_steps
            .iter()
            .skip(1)
            .filter(|step| step.found == 0)
            .all(|step| step.kept == 0)
    );
    case.bar = Bar::P1080;
    let climb = climb_with(
        &backend,
        None,
        &case,
        1,
        Some("example film 2024"),
        &mut |_| {},
    )
    .await?;
    assert!(climb.rule_steps[0].meets_bar);
    case.bar = Bar::P2160;
    case.facts = None;
    let climb = climb_with(&backend, Some(&ChooseAliases), &case, 1, None, &mut |_| {}).await?;
    assert!(
        climb
            .rule_steps
            .iter()
            .any(|step| step.rule.as_deref() == Some("title ladder 2b")
                && step.skipped.as_deref() == Some(crate::ladder::NO_FILM_FACTS))
    );
    Ok(())
}

#[tokio::test]
async fn name_rescue_reports_how_many_rows_it_read_and_reordered() -> TestResult {
    use crate::ladder::{Case, Step, climb_with};
    let request = parse_request("Example Film");
    let prefs = VideoPrefs::defaults()?;
    let backend = Routes(vec![(
        "example film".into(),
        FileType::Video,
        vec![
            row("Example.Film", "a", 9_000_000_000, 7200)?,
            row("Example Film", "b", 9_000_000_000, 7200)?,
        ],
    )]);
    let climb = climb_with(
        &backend,
        Some(&ChooseAliases),
        &Case {
            request: &request,
            facts: None,
            prefs: &prefs,
            behaviour: &BehaviourConfig::default(),
            bar: Bar::P2160,
            max_step: Step::Rescue,
        },
        1,
        None,
        &mut |_| {},
    )
    .await?;
    let report = climb
        .rule_steps
        .iter()
        .find(|record| record.rule.as_deref() == Some("read bare release names"))
        .ok_or("name rescue report missing")?;
    assert_eq!((report.found, report.kept, report.meets_bar), (2, 2, false));
    assert_eq!(report.reason, "2 ranking positions changed");
    assert_eq!(
        report.best.as_ref().and_then(|row| row.source.as_deref()),
        Some("bluray")
    );
    Ok(())
}

#[test]
fn completed_video_queries_do_not_hide_archive_aliases() -> TestResult {
    use super::{Attempt, menu};
    use crate::metadata::{AltTitle, FilmFacts};

    let mut facts = facts("Example Film", None)?;
    facts.film = Some(FilmFacts {
        tmdb_id: 42,
        title: "Example Film".into(),
        year: None,
        runtime_mins: None,
        imdb_id: None,
        original_title: " Alias Two ".into(),
        original_language: "en".into(),
        alternative_titles: vec![
            AltTitle {
                country: "GB".into(),
                title: "Alias One".into(),
            },
            AltTitle {
                country: "US".into(),
                title: "ALIAS   TWO".into(),
            },
        ],
        collection: Vec::new(),
    });
    facts.attempted.push(Attempt {
        query: "Alias One".into(),
        file_type: FileType::Archive,
    });
    let done = [StepRecord {
        query: Some(" example  film ".into()),
        ..StepRecord::default()
    }];
    assert!(menu::checked(
        &facts,
        &done,
        "example film",
        FileType::Video
    ));
    assert!(!menu::checked(
        &facts,
        &done,
        "example film",
        FileType::Archive
    ));
    assert_eq!(
        menu::archive_queries(&facts, &done)
            .iter()
            .map(|item| item.query.as_str())
            .collect::<Vec<_>>(),
        ["example film", "alias two"]
    );
    Ok(())
}

#[tokio::test]
async fn season_search_excludes_unaired_episodes_even_if_their_numbers_exist_elsewhere()
-> TestResult {
    let episodes = vec![
        episode(1, 1, true, 60),
        episode(1, 2, false, 60),
        episode(2, 2, true, 60),
    ];
    let (_, dug, step) = search_move(
        facts("Example Show s01", Some(episodes.clone()))?,
        search("example show s01"),
        vec![page(
            1,
            1,
            vec![
                row(
                    "Example.Show.S01E01.1080p.WEB.x264-LAB",
                    "aired",
                    5_000_000_000,
                    3600,
                )?,
                row(
                    "Example.Show.S01E02.1080p.WEB.x264-LAB",
                    "future",
                    5_000_000_000,
                    3600,
                )?,
            ],
        )?],
        Metadata(episodes),
    )
    .await;
    assert_eq!(step.kept, 1);
    assert_eq!(dug.rows[0].candidate.row.hash, "aired");
    Ok(())
}

#[tokio::test]
async fn each_archive_search_record_counts_its_own_set() -> TestResult {
    use crate::ladder::{Case, Step, climb_with};
    use crate::metadata::{AltTitle, FilmFacts};
    let request = parse_request("Example Film");
    let prefs = VideoPrefs::defaults()?;
    let movie = FilmFacts {
        tmdb_id: 12,
        title: "Example Film".into(),
        year: None,
        runtime_mins: Some(100),
        imdb_id: None,
        original_title: "Example Film".into(),
        original_language: "en".into(),
        alternative_titles: vec![AltTitle {
            country: "US".into(),
            title: "Example Alternate".into(),
        }],
        collection: Vec::new(),
    };
    let video = row(
        "Example.Alternate.1080p.WEB-DL.x264-LAB",
        "video-hit",
        9_000_000_000,
        6000,
    )?;
    let backend = Routes(vec![
        ("example alternate".into(), FileType::Video, vec![video]),
        (
            "example film".into(),
            FileType::Archive,
            archive("Example.Film.1080p.WEB-DL.x264-FIRST", false)?,
        ),
        (
            "example alternate".into(),
            FileType::Archive,
            archive("Example.Alternate.1080p.WEB-DL.x264-SECOND", false)?,
        ),
    ]);
    let climb = climb_with(
        &backend,
        None,
        &Case {
            request: &request,
            facts: Some(&movie),
            prefs: &prefs,
            behaviour: &BehaviourConfig::default(),
            bar: Bar::P2160,
            max_step: Step::Archives,
        },
        1,
        None,
        &mut |_| {},
    )
    .await?;
    let counts: Vec<_> = climb
        .rule_steps
        .iter()
        .filter(|step| step.rule.as_deref() == Some("title ladder 3"))
        .map(|step| (step.query.as_deref(), step.kept))
        .collect();
    assert_eq!(
        counts,
        [(Some("example film"), 1), (Some("example alternate"), 1)]
    );
    Ok(())
}
