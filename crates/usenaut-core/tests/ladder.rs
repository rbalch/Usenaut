//! Acceptance tests for HTF-02, the title ladder: variants from TMDB facts and rules, the LLM's
//! phrases, the climb and the facts lookup, over fakes only. Nothing here touches the network.

use std::collections::HashSet;
use std::error::Error;
use std::path::PathBuf;
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{Value, json};
use usenaut_core::config::{BehaviourConfig, Config};
use usenaut_core::easynews::{SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::{Error as CoreError, Result};
use usenaut_core::ladder::{
    Case, Climb, Provenance, StepReport, climb, climb_with, lookup_film, lookup_film_with,
    title_variants,
};
use usenaut_core::llm::LlmClient;
use usenaut_core::metadata::{
    AltTitle, Episode, FilmFacts, MetadataProvider, MovieMatch, ShowMatch,
};
use usenaut_core::prefs::{Bar, VideoPrefs};
use usenaut_core::request::{Request, parse_request};

type TestResult = std::result::Result<(), Box<dyn Error>>;

// ---- fakes -----------------------------------------------------------------------------------

/// Answers each query (lower-cased) with its page, any other with an empty page; records every
/// query it was asked.
struct FakeSearch {
    pages: Vec<(String, SearchPage)>,
    queries: Mutex<Vec<String>>,
}

impl FakeSearch {
    fn new(pages: Vec<(&str, Vec<Value>)>) -> FakeSearch {
        FakeSearch {
            pages: pages
                .into_iter()
                .map(|(q, rows)| (q.to_lowercase(), page_of(rows)))
                .collect(),
            queries: Mutex::new(Vec::new()),
        }
    }

    fn queries(&self) -> Vec<String> {
        self.queries.lock().map(|q| q.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl SearchBackend for FakeSearch {
    async fn search(&self, q: &SearchQuery) -> Result<SearchPage> {
        if let Ok(mut queries) = self.queries.lock() {
            queries.push(q.text.clone());
        }
        let wanted = q.text.to_lowercase();
        Ok(self
            .pages
            .iter()
            .find(|(query, _)| *query == wanted)
            .map_or_else(|| page_of(Vec::new()), |(_, page)| page.clone()))
    }
}

/// One recorded LLM call.
#[derive(Clone)]
struct Call {
    system: String,
    user: String,
    schema_name: String,
    schema: Value,
}

/// Answers every call with `answer`, or fails as unreachable when it is `None`.
struct FakeLlm {
    answer: Option<Value>,
    calls: Mutex<Vec<Call>>,
}

impl FakeLlm {
    fn phrases(phrases: &[&str]) -> FakeLlm {
        FakeLlm {
            answer: Some(json!({"phrases": phrases})),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Answers every call with `answer`, whatever it is.
    fn answering(answer: Value) -> FakeLlm {
        FakeLlm {
            answer: Some(answer),
            calls: Mutex::new(Vec::new()),
        }
    }

    fn down() -> FakeLlm {
        FakeLlm {
            answer: None,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().map(|c| c.clone()).unwrap_or_default()
    }

    fn phrase_calls(&self) -> Vec<Call> {
        self.calls()
            .into_iter()
            .filter(|c| c.schema_name == "title_phrases")
            .collect()
    }
}

#[async_trait]
impl LlmClient for FakeLlm {
    async fn chat_json(
        &self,
        system: &str,
        user: &str,
        schema_name: &str,
        schema: &Value,
    ) -> Result<Value> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(Call {
                system: system.to_owned(),
                user: user.to_owned(),
                schema_name: schema_name.to_owned(),
                schema: schema.clone(),
            });
        }
        self.answer
            .clone()
            .ok_or_else(|| CoreError::LlmUnreachable {
                message: "connection refused".to_owned(),
            })
    }
}

// ---- rows and pages --------------------------------------------------------------------------

fn page_of(rows: Vec<Value>) -> SearchPage {
    let n = rows.len();
    serde_json::from_value(json!({
        "sid": "s", "results": n, "numPages": 1, "page": 1, "perPage": 250, "returned": n,
        "downURL": "http://127.0.0.1:1/dl", "dlFarm": "auto", "dlPort": 443, "data": rows,
    }))
    .unwrap_or_else(|e| panic!("a page from JSON: {e}"))
}

/// A video row. `runtime` in seconds; `None` leaves the field out, as Easynews does.
fn row(name: &str, hash: &str, gib: f64, runtime: Option<u64>, width: u32) -> Value {
    let mut row = json!({
        "hash": hash, "fn": name, "extension": ".mkv",
        "rawSize": (gib * 1024.0 * 1024.0 * 1024.0) as u64,
        "xres": width, "yres": width * 9 / 16, "alangs": ["eng"], "sig": "s",
        "passwd": false, "virus": false, "type": "VIDEO",
    });
    if let Some(secs) = runtime {
        row["runtime"] = json!(secs);
    }
    row
}

const STEP_1: &str = "transformers revenge of the fallen";
/// 150 minutes, the demo film's runtime.
const RUNTIME_SECS: u64 = 9000;

/// A row found by the film's own title that is too small to meet any bar.
fn junk() -> Value {
    row(
        "Transformers.Revenge.of.the.Fallen.2009.480p.DVDRip.XviD-GRP",
        "junk",
        1.4,
        Some(RUNTIME_SECS),
        640,
    )
}

/// A 1080p row named for the film's other title, which meets the bar.
fn good(name: &str, hash: &str) -> Value {
    row(name, hash, 9.0, Some(RUNTIME_SECS), 1920)
}

fn good_two() -> Value {
    good("Transformers.2.2009.1080p.WEB-DL.x264-GRP", "good-two")
}

// ---- the demo film ---------------------------------------------------------------------------

fn fixture(name: &str) -> std::result::Result<Value, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tmdb")
        .join(name);
    Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?)
}

/// `Transformers: Revenge of the Fallen`, as the captured TMDB answers read.
fn demo_facts() -> FilmFacts {
    let movie = fixture("movie-8373.json").unwrap_or_default();
    let collection = fixture("collection-8650.json").unwrap_or_default();
    let alternative_titles = movie["alternative_titles"]["titles"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|t| AltTitle {
            country: t["iso_3166_1"].as_str().unwrap_or_default().to_owned(),
            title: t["title"].as_str().unwrap_or_default().to_owned(),
        })
        .collect();
    let mut films: Vec<(String, Option<u16>)> = collection["parts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|p| {
            (
                p["title"].as_str().unwrap_or_default().to_owned(),
                p["release_date"]
                    .as_str()
                    .and_then(|d| d.get(..4))
                    .and_then(|y| y.parse().ok()),
            )
        })
        .collect();
    films.sort_by_key(|(_, year)| *year);
    FilmFacts {
        tmdb_id: 8373,
        title: "Transformers: Revenge of the Fallen".to_owned(),
        year: Some(2009),
        runtime_mins: Some(150),
        imdb_id: Some("tt1055369".to_owned()),
        original_title: "Transformers: Revenge of the Fallen".to_owned(),
        original_language: "en".to_owned(),
        alternative_titles,
        collection: films,
    }
}

fn request() -> Request {
    parse_request("transformers revenge of the fallen")
}

fn prefs() -> std::result::Result<VideoPrefs, Box<dyn Error>> {
    Ok(VideoPrefs::defaults()?)
}

fn queries_of(variants: &[(String, Provenance)]) -> Vec<&str> {
    variants.iter().map(|(q, _)| q.as_str()).collect()
}

const DEMO_VARIANTS: [&str; 4] = [
    "transformers 2 2009",
    "transformers 2 revenge of the fallen 2009",
    "transformers ii revenge of the fallen 2009",
    "transformers 2009",
];

// ---- title_variants --------------------------------------------------------------------------

#[test]
fn the_demo_film_has_exactly_the_four_variants_in_order() -> TestResult {
    let facts = demo_facts();
    let got = title_variants(
        Some(&facts),
        &request(),
        &prefs()?,
        &BehaviourConfig::default(),
    );
    assert_eq!(queries_of(&got), DEMO_VARIANTS);
    assert_eq!(
        got[0].1,
        Provenance::TmdbAlternative("transformers 2 2009".to_owned())
    );
    assert_eq!(
        got[3].1,
        Provenance::Rule("transformers 2009".to_owned()),
        "the short title is a rule, not a TMDB title"
    );
    Ok(())
}

#[test]
fn the_variant_cap_is_max_variant_queries() -> TestResult {
    let facts = demo_facts();
    let behaviour = BehaviourConfig {
        max_variant_queries: 2,
        ..BehaviourConfig::default()
    };
    let got = title_variants(Some(&facts), &request(), &prefs()?, &behaviour);
    assert_eq!(queries_of(&got), &DEMO_VARIANTS[..2]);
    assert_eq!(BehaviourConfig::default().max_variant_queries, 4);
    Ok(())
}

#[test]
fn with_no_facts_and_no_colon_in_the_title_there_are_no_variants() -> TestResult {
    let got = title_variants(
        None,
        &parse_request("the matrix 1999"),
        &prefs()?,
        &BehaviourConfig::default(),
    );
    assert_eq!(queries_of(&got), Vec::<&str>::new());
    Ok(())
}

#[test]
fn with_no_facts_the_short_title_of_the_request_is_tried_but_only_with_a_year() -> TestResult {
    let behaviour = BehaviourConfig::default();
    let with_year = title_variants(
        None,
        &parse_request("Dune: Part Two 2024"),
        &prefs()?,
        &behaviour,
    );
    assert_eq!(queries_of(&with_year), ["dune 2024"]);
    assert_eq!(with_year[0].1, Provenance::Rule("dune 2024".to_owned()));
    let no_year = title_variants(
        None,
        &parse_request("Dune: Part Two"),
        &prefs()?,
        &behaviour,
    );
    assert!(no_year.is_empty(), "{no_year:?}");
    Ok(())
}

#[test]
fn only_titles_of_the_prefs_countries_are_variants() -> TestResult {
    let facts = demo_facts();
    let mut german = prefs()?;
    german.language.title_countries = vec!["DE".to_owned()];
    let got = title_variants(
        Some(&facts),
        &request(),
        &german,
        &BehaviourConfig::default(),
    );
    assert_eq!(
        queries_of(&got),
        [
            "transformers die rache 2009",
            "transformers 2 die rache 2009",
            "transformers 2009"
        ]
    );
    Ok(())
}

#[test]
fn the_title_countries_default_and_load_from_a_prefs_file() -> TestResult {
    assert_eq!(
        prefs()?.language.title_countries,
        ["US", "GB", "CA", "AU", "NZ", "IE"]
    );
    let custom = VideoPrefs::from_toml_str("[language]\ntitle_countries = [\"FR\"]\n")?;
    assert_eq!(custom.language.title_countries, ["FR"]);
    let config = Config::from_toml_str("[behaviour]\nmax_variant_queries = 3\n")?;
    assert_eq!(config.behaviour.max_variant_queries, 3);
    Ok(())
}

// ---- StepReport::line ------------------------------------------------------------------------

#[test]
fn a_step_line_says_what_the_query_found_and_whether_it_meets_the_bar() {
    let report = |step: &str, query: &str, new_rows, met| StepReport {
        step: step.to_owned(),
        query: Some(query.to_owned()),
        new_rows,
        met,
        skipped: None,
    };
    assert_eq!(
        report("1", STEP_1, 2, 0).line(Bar::P1080),
        "step 1 \"transformers revenge of the fallen\": 2 candidates, none meets 1080p"
    );
    assert_eq!(
        report("2a", "transformers 2 2009", 3, 1).line(Bar::P1080),
        "step 2a \"transformers 2 2009\": 3 new, 1 meets 1080p"
    );
    assert_eq!(
        report("2b", "rotf 2009", 0, 0).line(Bar::P2160),
        "step 2b \"rotf 2009\": 0 new, none meets 2160p"
    );
    let skipped = StepReport {
        step: "2b".to_owned(),
        query: None,
        new_rows: 0,
        met: 0,
        skipped: Some("no film facts".to_owned()),
    };
    assert_eq!(skipped.line(Bar::P1080), "step 2b skipped: no film facts");
}

// ---- the climb -------------------------------------------------------------------------------

fn steps_of(climb: &Climb) -> Vec<&str> {
    climb.steps.iter().map(|s| s.step.as_str()).collect()
}

fn names_of(climb: &Climb) -> Vec<String> {
    climb
        .ranking
        .candidates
        .iter()
        .map(|s| s.candidate.row.name.clone())
        .collect()
}

async fn run(
    search: &FakeSearch,
    llm: Option<&FakeLlm>,
    facts: Option<&FilmFacts>,
) -> std::result::Result<Climb, Box<dyn Error>> {
    Ok(climb(
        search,
        llm.map(|l| l as &dyn LlmClient),
        &request(),
        facts,
        &prefs()?,
        &BehaviourConfig::default(),
        Bar::P1080,
    )
    .await?)
}

#[tokio::test]
async fn a_step_one_that_meets_the_bar_runs_one_step_and_asks_no_llm() -> TestResult {
    let facts = demo_facts();
    let search = FakeSearch::new(vec![(
        STEP_1,
        vec![good(
            "Transformers.Revenge.of.the.Fallen.2009.1080p.WEB-DL.x264-GRP",
            "a",
        )],
    )]);
    let llm = FakeLlm::phrases(&["rotf 2009"]);
    let got = run(&search, Some(&llm), Some(&facts)).await?;
    assert_eq!(steps_of(&got), ["1"]);
    assert_eq!(got.steps[0].met, 1);
    assert_eq!(got.steps[0].new_rows, 1);
    assert_eq!(search.queries(), [STEP_1]);
    assert!(llm.calls().is_empty(), "{:?}", llm.calls().len());
    assert_eq!(got.bar, Bar::P1080);
    Ok(())
}

#[tokio::test]
async fn a_2a_that_meets_the_bar_stops_there_after_every_query_of_the_step() -> TestResult {
    let facts = demo_facts();
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk()]),
        ("transformers 2 2009", vec![good_two()]),
    ]);
    let llm = FakeLlm::phrases(&["rotf 2009"]);
    let got = run(&search, Some(&llm), Some(&facts)).await?;
    assert_eq!(steps_of(&got), ["1", "2a", "2a", "2a", "2a"]);
    let mut asked = vec![STEP_1];
    asked.extend(DEMO_VARIANTS);
    assert_eq!(
        search.queries(),
        asked,
        "every variant runs before the check"
    );
    assert!(llm.phrase_calls().is_empty());
    // The first query found the row; the rest found nothing new.
    assert_eq!(got.steps[1].query.as_deref(), Some("transformers 2 2009"));
    assert_eq!((got.steps[1].new_rows, got.steps[1].met), (1, 1));
    assert_eq!((got.steps[2].new_rows, got.steps[2].met), (0, 0));
    assert_eq!(got.steps[0].met, 0);
    assert_eq!(
        got.provenance.get("good-two"),
        Some(&Provenance::TmdbAlternative(
            "transformers 2 2009".to_owned()
        ))
    );
    assert_eq!(
        got.provenance.get("junk"),
        Some(&Provenance::Title(STEP_1.to_owned()))
    );
    Ok(())
}

#[tokio::test]
async fn when_neither_1_nor_2a_meets_the_bar_the_llm_is_asked_once_and_each_phrase_searched()
-> TestResult {
    let facts = demo_facts();
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk()]),
        (
            "rotf 2009",
            vec![good("ROTF.2009.1080p.WEB-DL.x264-GRP", "rotf")],
        ),
    ]);
    // The second phrase repeats a variant and the first spells itself in capitals.
    let llm = FakeLlm::phrases(&["ROTF 2009!", "Transformers 2 2009", "revenge fallen 2009"]);
    let got = run(&search, Some(&llm), Some(&facts)).await?;
    assert_eq!(
        steps_of(&got),
        ["1", "2a", "2a", "2a", "2a", "2b", "2b"],
        "{:?}",
        got.steps
    );
    assert_eq!(llm.phrase_calls().len(), 1);
    assert_eq!(llm.calls().len(), 1);
    let queries = search.queries();
    assert_eq!(
        &queries[5..],
        ["rotf 2009", "revenge fallen 2009"],
        "a phrase equal to an earlier query is not searched again"
    );
    assert_eq!(got.steps[5].query.as_deref(), Some("rotf 2009"));
    assert_eq!(
        got.steps[5].met, 1,
        "a phrase row with a runtime of its own counts"
    );
    Ok(())
}

#[tokio::test]
async fn the_title_phrases_call_carries_facts_only_and_asks_for_at_most_the_cap() -> TestResult {
    let facts = demo_facts();
    let search = FakeSearch::new(vec![(STEP_1, vec![junk()])]);
    let llm = FakeLlm::phrases(&[]);
    let _ = run(&search, Some(&llm), Some(&facts)).await?;
    let calls = llm.phrase_calls();
    let [call] = calls.as_slice() else {
        return Err(format!("one title_phrases call, got {}", calls.len()).into());
    };
    for fact in [
        "Transformers: Revenge of the Fallen",
        "2009",
        "Transformers 2",
        "Transformers II: Revenge of the Fallen (2009)",
        "Transformers: Dark of the Moon",
        "Transformers: Age of Extinction",
    ] {
        assert!(call.user.contains(fact), "{fact}: {}", call.user);
    }
    // Nothing Easynews said, and no row, is in what was sent.
    for text in [&call.user, &call.system] {
        assert!(!text.contains("DVDRip") && !text.contains("GRP"), "{text}");
    }
    assert_eq!(call.schema["type"], "object");
    assert_eq!(call.schema["additionalProperties"], false);
    assert_eq!(call.schema["required"], json!(["phrases"]));
    assert_eq!(call.schema["properties"]["phrases"]["maxItems"], 4);
    assert_eq!(
        call.schema["properties"]
            .as_object()
            .map(serde_json::Map::len),
        Some(1),
        "no other field"
    );
    // A smaller cap is asked for as a smaller cap.
    let behaviour = BehaviourConfig {
        max_variant_queries: 2,
        ..BehaviourConfig::default()
    };
    let llm = FakeLlm::phrases(&[]);
    climb(
        &search,
        Some(&llm as &dyn LlmClient),
        &request(),
        Some(&facts),
        &prefs()?,
        &behaviour,
        Bar::P1080,
    )
    .await?;
    assert_eq!(
        llm.phrase_calls()[0].schema["properties"]["phrases"]["maxItems"],
        2
    );
    Ok(())
}

#[tokio::test]
async fn an_llm_that_is_down_skips_2b_and_the_rows_so_far_stand() -> TestResult {
    let facts = demo_facts();
    let search = FakeSearch::new(vec![(STEP_1, vec![junk()])]);
    let llm = FakeLlm::down();
    let got = run(&search, Some(&llm), Some(&facts)).await?;
    let last = got.steps.last().ok_or("no steps")?;
    assert_eq!(last.step, "2b");
    assert_eq!(last.skipped.as_deref(), Some("LLM offline"));
    assert_eq!(last.query, None);
    assert_eq!(got.ranking.candidates.len(), 1);
    assert_eq!(llm.phrase_calls().len(), 1, "it was asked and failed");
    Ok(())
}

#[tokio::test]
async fn with_no_facts_2b_is_skipped_for_it_and_the_llm_is_not_asked() -> TestResult {
    let search = FakeSearch::new(vec![(STEP_1, vec![junk()])]);
    let llm = FakeLlm::phrases(&["rotf 2009"]);
    let got = run(&search, Some(&llm), None).await?;
    let last = got.steps.last().ok_or("no steps")?;
    assert_eq!(
        (last.step.as_str(), last.skipped.as_deref()),
        ("2b", Some("no film facts"))
    );
    assert!(llm.phrase_calls().is_empty());
    assert!(llm.calls().is_empty());
    // With the LLM down as well, the missing facts are the reason, and nothing is asked.
    let down = FakeLlm::down();
    let got = run(&search, Some(&down), None).await?;
    assert_eq!(
        got.steps.last().and_then(|s| s.skipped.as_deref()),
        Some("no film facts")
    );
    assert!(down.calls().is_empty());
    Ok(())
}

#[tokio::test]
async fn with_no_llm_there_is_no_2b_report_at_all() -> TestResult {
    let facts = demo_facts();
    let search = FakeSearch::new(vec![(STEP_1, vec![junk()])]);
    let got = run(&search, None, Some(&facts)).await?;
    assert_eq!(steps_of(&got), ["1", "2a", "2a", "2a", "2a"]);
    let got = run(&search, None, None).await?;
    assert_eq!(steps_of(&got), ["1"]);
    Ok(())
}

#[tokio::test]
async fn a_tmdb_alternative_that_ends_in_a_year_gives_an_alias_without_it() -> TestResult {
    let facts = demo_facts();
    let query = "transformers ii revenge of the fallen 2009";
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk()]),
        (
            query,
            vec![
                good(
                    "Transformers.II.Revenge.of.the.Fallen.2009.1080p.WEB-DL.x264-GRP",
                    "ii-2009",
                ),
                good(
                    "Transformers.II.Revenge.of.the.Fallen.2007.1080p.WEB-DL.x264-GRP",
                    "ii-2007",
                ),
            ],
        ),
    ]);
    let got = run(&search, None, Some(&facts)).await?;
    assert_eq!(
        names_of(&got)
            .iter()
            .filter(|n| n.starts_with("Transformers.II"))
            .collect::<Vec<_>>(),
        ["Transformers.II.Revenge.of.the.Fallen.2009.1080p.WEB-DL.x264-GRP"],
        "the alias is the title words, and the year is checked against the row's own"
    );
    assert!(
        got.ranking
            .dropped
            .iter()
            .any(|d| d.candidate.row.hash == "ii-2007"),
        "a row of another year is dropped"
    );
    assert_eq!(
        got.provenance.get("ii-2009"),
        Some(&Provenance::TmdbAlternative(query.to_owned()))
    );
    Ok(())
}

#[tokio::test]
async fn a_row_found_by_a_variant_passes_the_title_check_by_its_alias_only_there() -> TestResult {
    let facts = demo_facts();
    let name = "Transformers.2.2009.1080p.WEB-DL.x264-GRP";
    // Found by `transformers 2 2009`, and by the die-rache alias, which has no year in the name.
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk()]),
        (
            "transformers 2 2009",
            vec![
                good(name, "alias"),
                good("Transformers 2 - Die Rache", "die-rache"),
            ],
        ),
    ]);
    let got = run(&search, None, Some(&facts)).await?;
    let names = names_of(&got);
    assert!(names.iter().any(|n| n == name), "{names:?}");
    assert!(
        names.iter().any(|n| n == "Transformers 2 - Die Rache"),
        "{names:?}"
    );

    // The same name found by step 1 alone does not pass: only the film's own title does there.
    let search = FakeSearch::new(vec![(STEP_1, vec![good(name, "alias")])]);
    let got = run(&search, None, None).await?;
    assert!(names_of(&got).is_empty(), "{:?}", names_of(&got));
    assert!(
        got.ranking.dropped[0]
            .reasons
            .iter()
            .any(|r| r == "title mismatch"),
        "{:?}",
        got.ranking.dropped[0].reasons
    );
    Ok(())
}

#[tokio::test]
async fn the_runtime_filter_applies_to_every_row_of_every_step() -> TestResult {
    let facts = demo_facts();
    let short = row(
        "Transformers.2.2009.1080p.WEB-DL.x264-SHORT",
        "short",
        9.0,
        Some(4300),
        1920,
    );
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk()]),
        ("transformers 2 2009", vec![short]),
    ]);
    let got = run(&search, None, Some(&facts)).await?;
    assert!(
        got.ranking
            .dropped
            .iter()
            .any(|d| d.candidate.row.hash == "short"
                && d.reasons.iter().any(|r| r == "runtime mismatch")),
        "{:?}",
        got.ranking.dropped
    );
    Ok(())
}

#[tokio::test]
async fn a_phrase_only_row_with_no_runtime_is_kept_marked_and_never_stops_the_climb() -> TestResult
{
    let facts = demo_facts();
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk()]),
        (
            "rotf 2009",
            vec![row(
                "ROTF.2009.1080p.WEB-DL.x264-GRP",
                "rotf",
                9.0,
                None,
                1920,
            )],
        ),
    ]);
    let llm = FakeLlm::phrases(&["rotf 2009", "revenge fallen 2009"]);
    let got = run(&search, Some(&llm), Some(&facts)).await?;
    assert!(
        names_of(&got)
            .iter()
            .any(|n| n == "ROTF.2009.1080p.WEB-DL.x264-GRP"),
        "{:?}",
        names_of(&got)
    );
    assert_eq!(got.unchecked, HashSet::from(["rotf".to_owned()]));
    assert_eq!(
        got.provenance.get("rotf"),
        Some(&Provenance::LlmPhrase("rotf 2009".to_owned()))
    );
    let two_b: Vec<&StepReport> = got.steps.iter().filter(|s| s.step == "2b").collect();
    assert_eq!(two_b.len(), 2, "the second phrase still ran: {two_b:?}");
    assert_eq!((two_b[0].new_rows, two_b[0].met), (1, 0));
    assert_eq!(
        search.queries().last().map(String::as_str),
        Some("revenge fallen 2009")
    );
    Ok(())
}

#[tokio::test]
async fn a_row_found_again_keeps_the_first_step_that_found_it_and_is_not_new() -> TestResult {
    let facts = demo_facts();
    let again = good(
        "Transformers.Revenge.of.the.Fallen.2009.1080p.WEB-DL.x264-GRP",
        "same",
    );
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk(), again.clone()]),
        ("transformers 2 2009", vec![again]),
    ]);
    let got = run(&search, None, Some(&facts)).await?;
    assert_eq!(got.steps[0].met, 1, "step 1 already meets the bar");
    assert_eq!(steps_of(&got), ["1"], "so the climb stops there");
    // Have step 1 not meet the bar: a row both queries return is new only to the first.
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk()]),
        ("transformers 2 2009", vec![junk()]),
    ]);
    let got = run(&search, None, Some(&facts)).await?;
    assert_eq!(got.steps[1].new_rows, 0, "{:?}", got.steps[1]);
    assert_eq!(
        got.provenance.get("junk"),
        Some(&Provenance::Title(STEP_1.to_owned()))
    );
    assert_eq!(got.ranking.candidates.len(), 1);
    Ok(())
}

#[tokio::test]
async fn the_page_is_the_first_searchs_and_pages_reach_every_query() -> TestResult {
    let facts = demo_facts();
    let mut first = page_of(vec![junk()]);
    first.num_pages = 3;
    let mut other = page_of(vec![]);
    other.num_pages = 7;
    let search = FakeSearch {
        pages: vec![
            (STEP_1.to_owned(), first),
            ("transformers 2 2009".to_owned(), other),
        ],
        queries: Mutex::new(Vec::new()),
    };
    let got = run(&search, None, Some(&facts)).await?;
    assert_eq!(got.page, (1, 3));
    Ok(())
}

/// Two pages of one row each for every query, recording `(query, page)`.
struct TwoPages(Mutex<Vec<(String, u32)>>);

#[async_trait]
impl SearchBackend for TwoPages {
    async fn search(&self, q: &SearchQuery) -> Result<SearchPage> {
        if let Ok(mut asked) = self.0.lock() {
            asked.push((q.text.clone(), q.page));
        }
        let hash = format!("{}-{}", q.text, q.page);
        let mut page = page_of(vec![row(
            &format!("Unrelated.{hash}"),
            &hash,
            1.0,
            None,
            640,
        )]);
        page.num_pages = 2;
        page.page = q.page;
        Ok(page)
    }
}

#[tokio::test]
async fn every_query_of_every_step_fetches_the_pages_asked_for_and_progress_hears_each_step()
-> TestResult {
    let facts = demo_facts();
    let search = TwoPages(Mutex::new(Vec::new()));
    let (request, prefs, behaviour) = (request(), prefs()?, BehaviourConfig::default());
    let case = Case {
        request: &request,
        facts: Some(&facts),
        prefs: &prefs,
        behaviour: &behaviour,
        bar: Bar::P1080,
    };
    let mut heard = Vec::new();
    let got = climb_with(&search, None, &case, 2, &mut |r: &StepReport| {
        heard.push(r.clone());
    })
    .await?;
    let asked = search.0.lock().map(|a| a.clone()).unwrap_or_default();
    assert_eq!(asked.len(), 10, "{asked:?}");
    for (i, (_, page)) in asked.iter().enumerate() {
        assert_eq!(*page, 1 + (i as u32 % 2), "{asked:?}");
    }
    assert_eq!(heard, got.steps);
    assert_eq!(got.page, (2, 2), "the last page fetched, of two");
    Ok(())
}

async fn last_skip(
    search: &FakeSearch,
    llm: &FakeLlm,
    behaviour: &BehaviourConfig,
) -> std::result::Result<Option<String>, Box<dyn Error>> {
    let facts = demo_facts();
    let got = climb(
        search,
        Some(llm as &dyn LlmClient),
        &request(),
        Some(&facts),
        &prefs()?,
        behaviour,
        Bar::P1080,
    )
    .await?;
    Ok(got.steps.last().and_then(|s| s.skipped.clone()))
}

#[tokio::test]
async fn phrases_that_repeat_earlier_queries_leave_2b_skipped_for_want_of_new_ones() -> TestResult {
    let search = FakeSearch::new(vec![(STEP_1, vec![junk()])]);
    let llm = FakeLlm::phrases(&[
        "Transformers 2 2009!",
        "  ",
        "Transformers Revenge Of The Fallen",
    ]);
    let skipped = last_skip(&search, &llm, &BehaviourConfig::default()).await?;
    assert_eq!(skipped.as_deref(), Some("no new phrases"));
    assert_eq!(llm.phrase_calls().len(), 1);
    assert_eq!(search.queries().len(), 5, "no phrase was searched");
    Ok(())
}

#[tokio::test]
async fn an_answer_outside_the_schema_is_discarded_and_is_not_offline() -> TestResult {
    let search = FakeSearch::new(vec![(STEP_1, vec![junk()])]);
    let llm = FakeLlm::answering(json!({"nope": 1}));
    let skipped = last_skip(&search, &llm, &BehaviourConfig::default()).await?;
    assert_eq!(skipped.as_deref(), Some("LLM answer discarded"));
    Ok(())
}

#[tokio::test]
async fn with_no_variant_queries_allowed_2b_is_skipped_and_the_llm_not_asked() -> TestResult {
    let search = FakeSearch::new(vec![(STEP_1, vec![junk()])]);
    let llm = FakeLlm::phrases(&["rotf 2009"]);
    let behaviour = BehaviourConfig {
        max_variant_queries: 0,
        ..BehaviourConfig::default()
    };
    let skipped = last_skip(&search, &llm, &behaviour).await?;
    assert_eq!(skipped.as_deref(), Some("no variant queries allowed"));
    assert!(llm.calls().is_empty());
    Ok(())
}

#[tokio::test]
async fn a_repost_of_a_found_row_keeps_how_the_first_was_found_and_is_not_new() -> TestResult {
    let facts = demo_facts();
    let mut newer = junk();
    newer["hash"] = "junk-repost".into();
    newer["ts"] = 2_000_000_000_i64.into();
    let mut older = junk();
    older["ts"] = 1_000_000_000_i64.into();
    let search = FakeSearch::new(vec![
        (STEP_1, vec![older]),
        ("transformers 2 2009", vec![newer]),
    ]);
    let got = run(&search, None, Some(&facts)).await?;
    assert_eq!(got.ranking.candidates.len(), 1);
    assert_eq!(
        got.ranking.candidates[0].candidate.row.hash, "junk-repost",
        "the merge keeps the newest post"
    );
    assert_eq!(
        got.provenance.get("junk-repost"),
        Some(&Provenance::Title(STEP_1.to_owned()))
    );
    assert_eq!(got.steps[1].new_rows, 0, "{:?}", got.steps[1]);
    Ok(())
}

#[tokio::test]
async fn a_repost_of_a_row_a_variant_found_is_named_by_the_same_alias() -> TestResult {
    let facts = demo_facts();
    let name = "Transformers.2.2009.1080p.WEB-DL.x264-GRP";
    let mut older = good(name, "first");
    older["ts"] = 1_000_000_000_i64.into();
    let mut newer = good(name, "repost");
    newer["ts"] = 2_000_000_000_i64.into();
    let search = FakeSearch::new(vec![
        (STEP_1, vec![junk()]),
        ("transformers 2 2009", vec![older]),
        ("transformers 2 revenge of the fallen 2009", vec![newer]),
    ]);
    let got = run(&search, None, Some(&facts)).await?;
    let kept: Vec<&str> = got
        .ranking
        .candidates
        .iter()
        .map(|s| s.candidate.row.hash.as_str())
        .filter(|h| *h != "junk")
        .collect();
    assert_eq!(
        kept,
        ["repost"],
        "the merge keeps the newest post, and it passes the title check"
    );
    assert_eq!(
        got.provenance.get("repost"),
        Some(&Provenance::TmdbAlternative(
            "transformers 2 2009".to_owned()
        ))
    );
    Ok(())
}

#[tokio::test]
async fn a_film_taken_in_place_of_the_one_typed_comes_with_its_banner() -> TestResult {
    let films = FakeFilms::new(Finds::Film);
    let typed = parse_request("transformers revenge of the falen");
    let got = lookup_film_with(&films, None, &typed, "transformers revenge of the falen").await?;
    assert_eq!(got.facts, Some(demo_facts()));
    assert_eq!(
        got.banners,
        [
            "using \"Transformers: Revenge of the Fallen (2009)\" for \"transformers revenge of the falen\""
        ]
    );
    let exact = lookup_film_with(&films, None, &request(), STEP_1).await?;
    assert!(exact.banners.is_empty(), "{:?}", exact.banners);
    Ok(())
}

// ---- lookup_film -----------------------------------------------------------------------------

/// What the fake TMDB's `find_movie` does.
enum Finds {
    Nothing,
    Film,
    NoMovies,
    Down,
}

struct FakeFilms {
    finds: Finds,
    facts: FilmFacts,
    asked_facts: Mutex<Vec<u32>>,
}

impl FakeFilms {
    fn new(finds: Finds) -> FakeFilms {
        FakeFilms {
            finds,
            facts: demo_facts(),
            asked_facts: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl MetadataProvider for FakeFilms {
    async fn find_show(&self, _title: &str, _year: Option<u16>) -> Result<Vec<ShowMatch>> {
        Ok(Vec::new())
    }
    async fn episodes(&self, _show_id: u32, _season: u32) -> Result<Vec<Episode>> {
        Ok(Vec::new())
    }
    async fn seasons(&self, _show_id: u32) -> Result<Vec<u32>> {
        Ok(Vec::new())
    }
    async fn latest_aired_season(&self, _show_id: u32) -> Result<Option<u32>> {
        Ok(None)
    }
    async fn find_movie(
        &self,
        _title: &str,
        _year: Option<u16>,
    ) -> Result<Option<Vec<MovieMatch>>> {
        match self.finds {
            Finds::NoMovies => Ok(None),
            Finds::Nothing => Ok(Some(Vec::new())),
            Finds::Down => Err(CoreError::Metadata {
                message: "the request failed".to_owned(),
            }),
            Finds::Film => Ok(Some(vec![MovieMatch {
                tmdb_id: self.facts.tmdb_id,
                title: self.facts.title.clone(),
                year: self.facts.year,
                popularity: 1.0,
                runtime_mins: self.facts.runtime_mins,
            }])),
        }
    }
    async fn film_facts(&self, tmdb_id: u32) -> Result<Option<FilmFacts>> {
        if let Ok(mut asked) = self.asked_facts.lock() {
            asked.push(tmdb_id);
        }
        Ok(Some(self.facts.clone()))
    }
}

#[tokio::test]
async fn lookup_film_resolves_the_film_and_reads_its_facts() -> TestResult {
    let films = FakeFilms::new(Finds::Film);
    let got = lookup_film(
        &films,
        None,
        &request(),
        "transformers revenge of the fallen",
    )
    .await?;
    assert_eq!(got, Some(demo_facts()));
    assert_eq!(
        films
            .asked_facts
            .lock()
            .map(|a| a.clone())
            .unwrap_or_default(),
        [8373]
    );
    Ok(())
}

#[tokio::test]
async fn lookup_film_is_none_when_there_is_no_film_and_an_error_when_tmdb_is_down() -> TestResult {
    for finds in [Finds::Nothing, Finds::NoMovies] {
        let films = FakeFilms::new(finds);
        let got = lookup_film(&films, None, &request(), "no such film").await?;
        assert_eq!(got, None);
        assert!(
            films
                .asked_facts
                .lock()
                .map(|a| a.is_empty())
                .unwrap_or(false)
        );
    }
    let films = FakeFilms::new(Finds::Down);
    let got = lookup_film(&films, None, &request(), "anything").await;
    let message = got
        .err()
        .map(|e| e.to_string())
        .ok_or("an error was wanted")?;
    assert!(message.contains("the request failed"), "{message}");
    Ok(())
}
