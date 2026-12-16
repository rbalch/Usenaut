#[path = "support/fake_llm.rs"]
mod fake_llm;

use fake_llm::{FakeLlm, unreachable_error};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use usenaut_core::{
    agent::{self, DigDeps, DigEnd, Dug, Facts, Move, RulesOutcome, ShowFacts, StepRecord},
    config::BehaviourConfig,
    error::Error,
    metadata::{AltTitle, Episode, FilmFacts, ShowMatch},
    prefs::{Bar, VideoPrefs},
    resolve::{Reading, Resolved},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn facts() -> Result<Facts, Box<dyn std::error::Error>> {
    let mut facts = Facts::new(
        "rick and morty s01",
        Resolved {
            reading: Reading::Typed,
            reason: "read as TV".into(),
        },
        Bar::P1080,
        VideoPrefs::defaults()?,
    );
    facts.searched.push(" Rick  and Morty S01 ".into());
    facts.show = Some(ShowFacts {
        show: ShowMatch {
            tvmaze_id: 216,
            name: "Rick and Morty".into(),
            premiered_year: Some(2013),
            status: "Running".into(),
        },
        season: Some(1),
        seasons: vec![1, 2, 3],
        episodes: vec![Episode {
            season: 1,
            number: 1,
            name: "Pilot".into(),
            airdate: None,
            runtime_mins: Some(23),
            aired: true,
        }],
    });
    Ok(facts)
}

#[test]
fn menu_orders_deterministic_templates_and_skips_attempts() -> TestResult {
    let facts = facts()?;
    let menu = agent::menu::build(&facts, &[]);
    let queries: Vec<_> = menu
        .iter()
        .filter_map(|o| match &o.mv {
            Move::Search { query } => Some(query.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        queries,
        [
            "rick and morty season 1",
            "rick.and.morty.s01e01",
            "rick and morty",
            "rick and morty 2013"
        ]
    );
    assert_eq!(
        menu.iter().map(|o| &o.mv).skip(4).collect::<Vec<_>>(),
        [
            &Move::OtherNames,
            &Move::Season { n: 2 },
            &Move::Season { n: 3 },
            &Move::WholeShow,
            &Move::Stop
        ]
    );
    assert_eq!(menu.last().map(|o| o.id.as_str()), Some("stop"));
    for (i, option) in menu.iter().take(menu.len() - 1).enumerate() {
        assert_eq!(option.id, format!("m{}", i + 1));
    }
    let done = StepRecord {
        mv: Some(menu[0].mv.clone()),
        query: Some(queries[0].to_owned()),
        ..StepRecord::default()
    };
    assert!(
        !agent::menu::build(&facts, &[done])
            .iter()
            .any(|o| o.mv == menu[0].mv)
    );
    Ok(())
}

#[test]
fn caps_menu_and_deduplicates_aliases() -> TestResult {
    let mut facts = facts()?;
    facts.other_names = Some((0..32).map(|n| format!("Alias {n}")).collect());
    let menu = agent::menu::build(&facts, &[]);
    assert_eq!(menu.len(), 13);
    assert_eq!(menu.last().map(|o| o.id.as_str()), Some("stop"));
    facts.other_names = Some(vec![
        "rick and morty".into(),
        "Alias".into(),
        " ALIAS ".into(),
    ]);
    let menu = agent::menu::build(&facts, &[]);
    assert_eq!(
        menu.iter()
            .filter(|o| matches!(&o.mv,Move::Search{query} if query=="alias s01"))
            .count(),
        1
    );
    Ok(())
}

#[test]
fn film_has_separate_archive_queries() -> TestResult {
    let mut facts = Facts::new(
        "a film",
        Resolved {
            reading: Reading::AsTyped { film: None },
            reason: "read as typed".into(),
        },
        Bar::P1080,
        VideoPrefs::defaults()?,
    );
    facts.film = Some(FilmFacts {
        tmdb_id: 1,
        title: "A Film".into(),
        year: Some(2024),
        runtime_mins: Some(100),
        imdb_id: None,
        original_title: "Film Original".into(),
        original_language: "en".into(),
        alternative_titles: vec![AltTitle {
            country: "US".into(),
            title: "Another Name".into(),
        }],
        collection: vec![],
    });
    let menu = agent::menu::build(&facts, &[]);
    assert_eq!(
        menu.into_iter().map(|o| o.mv).collect::<Vec<_>>(),
        [
            Move::Search {
                query: "a film 2024".into()
            },
            Move::Search {
                query: "another name".into()
            },
            Move::Search {
                query: "film original".into()
            },
            Move::RarSets,
            Move::Stop
        ]
    );
    Ok(())
}

#[test]
fn context_counts_drops_and_quotes_outside_values() -> TestResult {
    let mut facts = facts()?;
    facts.typed = "name\nINJECT".into();
    facts.had = vec![2, 5];
    let steps = [StepRecord {
        reason: "why\nINJECT".into(),
        dropped: vec![("sample".into(), 129)],
        ..StepRecord::default()
    }];
    let output = agent::context::render(&facts, &steps, &agent::menu::build(&facts, &[]), 3);
    assert!(
        output.contains("129 sample")
            && output.contains("2")
            && output.contains("5")
            && output.contains("moves left: 3")
    );
    assert!(output.contains(r#""name\nINJECT""#) && output.contains(r#""why\nINJECT""#));
    assert!(!output.contains("\nINJECT"));
    Ok(())
}

fn scripted(ids: Vec<Result<serde_json::Value, Error>>) -> FakeLlm {
    let next = AtomicUsize::new(0);
    let values = std::sync::Mutex::new(ids.into_iter());
    FakeLlm::new(move |call| {
        assert_eq!(call.schema_name, "next_move");
        assert!(call.system.contains("data"));
        assert!(!call.user.is_empty());
        assert_eq!(call.schema["type"], "object");
        next.fetch_add(1, Ordering::Relaxed);
        values
            .lock()
            .ok()
            .and_then(|mut i| i.next())
            .unwrap_or_else(|| Err(unreachable_error()))
    })
}

async fn run(
    model: Option<&FakeLlm>,
    cap: usize,
    failing: bool,
) -> Result<(Dug, Vec<String>, Vec<StepRecord>), Box<dyn std::error::Error>> {
    let facts = facts()?;
    let mut page: usenaut_core::easynews::SearchPage = serde_json::from_str(include_str!(
        "../../../docs/specs/easynews-api/fixtures/search-empty.json"
    ))?;
    page.rows.clear();
    let search = EmptySearch {
        page,
        failing,
        queries: std::sync::Mutex::new(Vec::new()),
    };
    let metadata = usenaut_core::metadata::tvmaze::Tvmaze::new(
        "http://127.0.0.1:1",
        std::sync::Arc::new(usenaut_core::metadata::SystemCalendar),
    )?;
    let mut steps = vec![];
    let dug = agent::dig(
        &DigDeps {
            search: &search,
            llm: model.map(|m| m as &dyn usenaut_core::llm::LlmClient),
            metadata: &metadata,
            history: None,
            prefs: &facts.prefs.clone(),
            behaviour: &BehaviourConfig::default(),
        },
        facts,
        RulesOutcome::default(),
        cap,
        &mut |step| steps.push(step.clone()),
    )
    .await;
    Ok((dug, search.queries.into_inner().unwrap_or_default(), steps))
}

#[tokio::test]
async fn script_counts_moves_and_preserves_order_on_failed_queries() -> TestResult {
    let llm = scripted(
        (0..3)
            .map(|_| Ok(json!({"move":"m1","reason":"test"})))
            .collect(),
    );
    let (dug, _, steps) = run(Some(&llm), 3, true).await?;
    assert_eq!(dug.end, DigEnd::OutOfMoves);
    assert_eq!(dug.steps, steps);
    assert!(steps[0].failed);
    assert_eq!(
        steps
            .iter()
            .filter_map(|s| s.query.as_deref())
            .collect::<Vec<_>>(),
        [
            "rick and morty season 1",
            "rick.and.morty.s01e01",
            "rick and morty"
        ]
    );
    assert_eq!(
        dug.end.banner(3).as_deref(),
        Some("inkling made 3 moves; nothing meets your bar")
    );
    Ok(())
}

#[tokio::test]
async fn invalid_moves_do_not_search_and_take_precedence_at_the_cap() -> TestResult {
    let llm = scripted(vec![
        Ok(json!({"move":"made-up","reason":"compare this"})),
        Ok(json!({"move":77})),
    ]);
    let (dug, queries, steps) = run(Some(&llm), 2, false).await?;
    assert_eq!(dug.end, DigEnd::NoUsableAnswer);
    assert!(queries.is_empty());
    assert_eq!(steps.len(), 2);
    assert!(steps.iter().all(|s| s.mv.is_none()));
    Ok(())
}

#[tokio::test]
async fn stop_counts_and_length_is_bounded() -> TestResult {
    let long = "à".repeat(300);
    let llm = scripted(vec![
        Ok(json!({"move":"m1","reason":long})),
        Ok(json!({"move":"stop","reason":"done"})),
    ]);
    let (dug, queries, steps) = run(Some(&llm), 8, false).await?;
    assert_eq!(queries.len(), 1);
    assert_eq!(steps[0].reason, "à".repeat(160));
    assert_eq!(steps[1].mv, Some(Move::Stop));
    assert_eq!(
        dug.end.banner(2).as_deref(),
        Some("inkling stopped after 2 moves: done")
    );
    Ok(())
}

#[tokio::test]
async fn first_and_later_outages_degrade_to_completed_searches() -> TestResult {
    let early = scripted(vec![Err(unreachable_error())]);
    let late = scripted(vec![
        Ok(json!({"move":"m1","reason":"test"})),
        Err(Error::LlmTruncated),
    ]);
    assert_eq!(run(Some(&early), 8, false).await?.0.end, DigEnd::NoLlm);
    let (dug, queries, steps) = run(Some(&late), 8, false).await?;
    assert_eq!(dug.end, DigEnd::Unreachable);
    assert_eq!(queries.len(), 1);
    assert_eq!(steps.len(), 1);
    Ok(())
}

#[tokio::test]
async fn no_model_or_zero_cap_make_no_call() -> TestResult {
    assert_eq!(run(None, 8, false).await?.0.end, DigEnd::NoLlm);
    let llm = FakeLlm::down();
    let (_, queries, steps) = run(Some(&llm), 0, false).await?;
    assert!(queries.is_empty() && steps.is_empty() && llm.calls().is_empty());
    Ok(())
}

struct EmptySearch {
    page: usenaut_core::easynews::SearchPage,
    failing: bool,
    queries: std::sync::Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl usenaut_core::easynews::SearchBackend for EmptySearch {
    async fn search(
        &self,
        q: &usenaut_core::easynews::SearchQuery,
    ) -> usenaut_core::error::Result<usenaut_core::easynews::SearchPage> {
        self.queries
            .lock()
            .map_err(|e| Error::Unsupported {
                what: e.to_string(),
            })?
            .push(q.text.clone());
        if self.failing && q.text == "rick and morty season 1" {
            return Err(Error::Unsupported {
                what: "fake search failed".into(),
            });
        }
        Ok(self.page.clone())
    }
}
