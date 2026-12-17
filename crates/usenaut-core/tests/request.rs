//! Acceptance tests for G-03: `parse_request`, regex only.

use std::sync::Mutex;
use usenaut_core::llm::Job;

use async_trait::async_trait;
use serde_json::{Value, json};
use usenaut_core::error::Result as CoreResult;
use usenaut_core::llm::LlmClient;
use usenaut_core::prefs::Bar;
use usenaut_core::request::{
    Request, RequestKind, parse_overrides, parse_request, parse_request_llm,
};

fn req(text: &str) -> Request {
    parse_request(text)
}

#[test]
fn a_season_request() {
    let r = req("severance s02");
    assert_eq!(r.kind, RequestKind::Season);
    assert_eq!(r.title, "severance");
    assert_eq!(r.season, Some(2));
    assert!(r.episodes.is_empty());
    assert_eq!(r.year, None);
}

#[test]
fn an_episode_request() {
    let r = req("the bear s02e03");
    assert_eq!(r.kind, RequestKind::Episode);
    assert_eq!(r.title, "the bear");
    assert_eq!(r.season, Some(2));
    assert_eq!(r.episodes, [3]);
    assert_eq!(r.year, None);
}

#[test]
fn a_movie_with_a_bare_or_bracketed_year() {
    for text in ["dune part two 2024", "dune part two (2024)"] {
        let r = req(text);
        assert_eq!(r.kind, RequestKind::Movie, "{text}");
        assert_eq!(r.title, "dune part two", "{text}");
        assert_eq!(r.year, Some(2024), "{text}");
        assert_eq!(r.season, None, "{text}");
        assert!(r.episodes.is_empty(), "{text}");
    }
}

#[test]
fn the_five_in_babylon_5_is_neither_a_year_nor_a_season() {
    let r = req("babylon 5 s05");
    assert_eq!(r.kind, RequestKind::Season);
    assert_eq!(r.title, "babylon 5");
    assert_eq!(r.season, Some(5));
    assert_eq!(r.year, None);

    let r = req("babylon 5");
    assert_eq!(r.kind, RequestKind::Movie);
    assert_eq!(r.title, "babylon 5");
    assert_eq!(r.year, None);
    assert_eq!(r.season, None);
}

#[test]
fn a_plain_title_is_a_movie_with_no_year() {
    let r = req("dune part two");
    assert_eq!(r.kind, RequestKind::Movie);
    assert_eq!(r.title, "dune part two");
    assert_eq!(r.year, None);
}

#[test]
fn markers_are_case_insensitive_and_the_title_keeps_its_case() {
    let r = req("The Bear S02E03");
    assert_eq!(r.kind, RequestKind::Episode);
    assert_eq!(r.title, "The Bear");
    assert_eq!((r.season, r.episodes.as_slice()), (Some(2), &[3][..]));
    let r = req("Severance S02");
    assert_eq!(r.kind, RequestKind::Season);
    assert_eq!(r.title, "Severance");
}

#[test]
fn an_episode_range_expands() {
    let r = req("the bear s02e01-e03");
    assert_eq!(r.kind, RequestKind::Episode);
    assert_eq!(r.title, "the bear");
    assert_eq!(r.season, Some(2));
    assert_eq!(r.episodes, [1, 2, 3]);
    assert_eq!(req("the bear s02e01-03").episodes, [1, 2, 3]);
    // A backwards range is the same range.
    assert_eq!(req("the bear s02e03-e01").episodes, [1, 2, 3]);
}

#[test]
fn extra_whitespace_is_trimmed() {
    let r = req("  the bear  s02e03 ");
    assert_eq!(r.title, "the bear");
    assert_eq!(r.episodes, [3]);
}

#[test]
fn a_year_before_the_season_marker_is_found_and_a_year_only_title_is_kept() {
    let r = req("show 2021 s02");
    assert_eq!(
        (r.title.as_str(), r.year, r.season),
        ("show", Some(2021), Some(2))
    );
    let r = req("2012");
    assert_eq!(r.title, "2012");
    assert_eq!(r.year, None);
    // Not a year: out of range, or glued to the title.
    assert_eq!(req("movie 1899").year, None);
    assert_eq!(req("movie 2100").year, None);
    assert_eq!(req("movie1999").year, None);
}

#[test]
fn a_marker_in_the_middle_of_the_title_is_not_a_marker() {
    let r = req("s02 the movie");
    assert_eq!(r.kind, RequestKind::Movie);
    assert_eq!(r.title, "s02 the movie");
}

#[test]
fn a_lone_marker_is_a_title_and_numbers_beyond_three_digits_are_not_markers() {
    let r = req("s02");
    assert_eq!(
        (r.kind, r.title.as_str(), r.season),
        (RequestKind::Movie, "s02", None)
    );
    // Up to three digits are a season or episode number; four are not.
    let r = req("show s100e100");
    assert_eq!((r.season, r.episodes), (Some(100), vec![100]));
    let r = req("show s1234");
    assert_eq!(
        (r.kind, r.title.as_str()),
        (RequestKind::Movie, "show s1234")
    );
    let r = req("show s01e1234");
    assert_eq!(
        (r.kind, r.title.as_str()),
        (RequestKind::Movie, "show s01e1234")
    );
}

#[test]
fn a_range_expands_up_to_a_hundred_episodes_past_the_first_and_no_further() {
    assert_eq!(req("show s01e01-e101").episodes.len(), 101);
    // Wider than the cap: the range is cut at the cap, not collapsed.
    assert_eq!(req("show s01e01-e102").episodes.len(), 101);
    assert_eq!(req("show s01e01-e102").episodes.last(), Some(&101));
    assert_eq!(req("show s01e200-e050").episodes.first(), Some(&50));
    assert_eq!(req("show s01e200-e050").episodes.len(), 101);
    assert_eq!(
        req("show s01e60-e70").episodes,
        (60..=70).collect::<Vec<u32>>()
    );
    // A repeated episode is a single one.
    assert_eq!(req("show s01e05-e05").episodes, [5]);
}

#[test]
fn a_year_is_exactly_four_digits() {
    assert_eq!(req("movie 02024").year, None);
    assert_eq!(req("movie +2024").year, None);
    assert_eq!(req("movie (2024").year, None);
    assert_eq!(req("movie 2024)").year, None);
    assert_eq!(req("movie 1900").year, Some(1900));
    assert_eq!(req("movie 2099").year, Some(2099));
}

// ---- HTF-01: the quality bar in a request's words ----

#[test]
fn a_trailing_in_4k_sets_the_bar_and_leaves_the_title() {
    let r = req("dune part two in 4k");
    assert_eq!(r.title, "dune part two");
    assert_eq!(r.kind, RequestKind::Movie);
    assert_eq!(r.overrides.bar, Some(Bar::P2160));
    assert!(r.overrides.exclude_resolutions.is_empty());
}

#[test]
fn every_positive_ask_sets_its_bar() {
    for (text, bar) in [
        ("dune part two in 4k", Bar::P2160),
        ("dune part two 4k", Bar::P2160),
        ("dune part two in uhd", Bar::P2160),
        ("dune part two UHD", Bar::P2160),
        ("dune part two 2160p", Bar::P2160),
        ("dune part two in 1080p", Bar::P1080),
        ("dune part two 1080p", Bar::P1080),
        ("dune part two in 720p", Bar::P720),
        ("dune part two 720p", Bar::P720),
        ("Dune Part Two IN 4K", Bar::P2160),
    ] {
        let r = req(text);
        assert_eq!(r.overrides.bar, Some(bar), "{text}");
        assert_eq!(r.title.to_lowercase(), "dune part two", "{text}");
    }
}

#[test]
fn no_or_not_a_resolution_at_the_end_is_an_exclusion_not_a_bar() {
    for text in ["dune part two no 4k", "dune part two not 4k"] {
        let r = req(text);
        assert_eq!(r.title, "dune part two", "{text}");
        assert_eq!(r.overrides.bar, None, "{text}");
        assert_eq!(r.overrides.exclude_resolutions, [2160], "{text}");
    }
    let r = req("dune part two no 720p");
    assert_eq!(r.overrides.exclude_resolutions, [720]);
    assert_eq!(r.overrides.bar, None);
}

#[test]
fn the_bar_ask_is_stripped_before_the_markers_are_read() {
    let r = req("babylon 5 s03e01 in 4k");
    assert_eq!(r.kind, RequestKind::Episode);
    assert_eq!(r.title, "babylon 5");
    assert_eq!((r.season, r.episodes.as_slice()), (Some(3), &[1][..]));
    assert_eq!(r.overrides.bar, Some(Bar::P2160));

    let r = req("dune part two 2024 in 4k");
    assert_eq!((r.title.as_str(), r.year), ("dune part two", Some(2024)));
    assert_eq!(r.overrides.bar, Some(Bar::P2160));

    let r = req("severance s02 no 4k");
    assert_eq!(r.kind, RequestKind::Season);
    assert_eq!(r.title, "severance");
    assert_eq!(r.overrides.exclude_resolutions, [2160]);
}

#[test]
fn a_resolution_word_that_is_all_there_is_stays_a_title() {
    for text in ["4k", "in 4k", "no 4k"] {
        let r = req(text);
        assert_eq!(r.title, text, "{text}");
        assert_eq!(r.overrides.bar, None, "{text}");
        assert!(r.overrides.exclude_resolutions.is_empty(), "{text}");
    }
    // A resolution in the middle is part of the title.
    let r = req("the 4k collection");
    assert_eq!(r.title, "the 4k collection");
    assert_eq!(r.overrides.bar, None);
}

#[test]
fn refine_words_learn_in_res_and_a_bare_res_as_a_bar() {
    for (text, bar) in [
        ("in 1080p", Bar::P1080),
        ("in 4k", Bar::P2160),
        ("4k", Bar::P2160),
        ("uhd", Bar::P2160),
        ("in 720p", Bar::P720),
        ("720p", Bar::P720),
    ] {
        let o = parse_overrides(text);
        assert_eq!(o.as_ref().and_then(|o| o.bar), Some(bar), "{text}");
        assert!(
            o.is_some_and(|o| o.exclude_resolutions.is_empty()),
            "{text}"
        );
    }
}

#[test]
fn refine_no_4k_is_an_exclusion_and_so_are_not_and_without() {
    let no = parse_overrides("no 4k");
    assert_eq!(no.as_ref().and_then(|o| o.bar), None);
    assert_eq!(no.map(|o| o.exclude_resolutions), Some(vec![2160]));
    for text in ["not 4k", "without 4k"] {
        let o = parse_overrides(text);
        assert_eq!(o.as_ref().and_then(|o| o.bar), None, "{text}");
        assert_eq!(o.map(|o| o.exclude_resolutions), Some(vec![2160]), "{text}");
    }
    // Together with the words it already read.
    let both = parse_overrides("in 4k, under 10gb");
    assert_eq!(both.as_ref().and_then(|o| o.bar), Some(Bar::P2160));
    assert_eq!(both.and_then(|o| o.max_size_gb), Some(10.0));
}

#[test]
fn the_bar_is_part_of_overrides_merge_and_is_empty() {
    let mut a = parse_overrides("in 4k").unwrap_or_default();
    assert!(!a.is_empty());
    let b = parse_overrides("in 1080p").unwrap_or_default();
    // A new bar replaces the old; no bar leaves it.
    assert_eq!(a.clone().merge(&b).bar, Some(Bar::P1080));
    let none = parse_overrides("no 720p").unwrap_or_default();
    assert_eq!(a.clone().merge(&none).bar, Some(Bar::P2160));
    a.bar = None;
    assert!(a.is_empty());
}

/// An LLM that answers every call with `answer` and keeps what it was sent.
struct Canned {
    answer: Value,
    schemas: Mutex<Vec<Value>>,
}

impl Canned {
    fn new(answer: Value) -> Self {
        Self {
            answer,
            schemas: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl LlmClient for Canned {
    async fn chat_json(
        &self,
        _job: &Job,
        _system: &str,
        _user: &str,
        _schema_name: &str,
        schema: &Value,
    ) -> CoreResult<Value> {
        if let Ok(mut schemas) = self.schemas.lock() {
            schemas.push(schema.clone());
        }
        Ok(self.answer.clone())
    }
}

fn answer(title: &str, bar: Value) -> Value {
    json!({"kind": "Movie", "title": title, "latest_season": false, "overrides": {
        "exclude_resolutions": [], "max_resolution": null, "max_size_gb": null, "bar": bar}})
}

#[tokio::test]
async fn an_llm_bar_the_user_did_not_type_is_dropped() {
    let fake = Canned::new(answer("dune part two", json!("2160p")));
    let parsed = parse_request_llm("new dune part two", Some(&fake)).await;
    assert_eq!(parsed.degraded, None);
    assert_eq!(parsed.request.overrides.bar, None);
    assert_eq!(parsed.notes, ["LLM bar 2160p dropped: not in your request"]);
    assert_eq!(parsed.request.title, "dune part two");
    // Each bar needs its own words: what the rules read from the words stands instead.
    for (typed, llm, wanted) in [
        ("1080p", "2160p", Bar::P1080),
        ("720p", "1080p", Bar::P720),
        ("4k", "720p", Bar::P2160),
    ] {
        let fake = Canned::new(answer("dune part two", json!(llm)));
        let parsed = parse_request_llm(&format!("new dune part two {typed}"), Some(&fake)).await;
        assert_eq!(
            parsed.request.overrides.bar,
            Some(wanted),
            "{typed} vs {llm}"
        );
    }
}

#[tokio::test]
async fn an_llm_bar_the_user_typed_is_kept() {
    for (typed, bar, wanted) in [
        ("in 4k", "2160p", Bar::P2160),
        ("uhd", "2160p", Bar::P2160),
        ("in 2160p", "2160p", Bar::P2160),
        ("in 1080p", "1080p", Bar::P1080),
        ("in 720p", "720p", Bar::P720),
    ] {
        let fake = Canned::new(answer("dune part two", json!(bar)));
        let parsed = parse_request_llm(&format!("new dune part two {typed}"), Some(&fake)).await;
        assert_eq!(parsed.request.overrides.bar, Some(wanted), "{typed}");
    }
}

#[tokio::test]
async fn a_bar_the_rules_found_stands_when_the_llm_carries_none() {
    let fake = Canned::new(answer("dune part two", Value::Null));
    let parsed = parse_request_llm("new dune part two in 4k", Some(&fake)).await;
    assert_eq!(parsed.degraded, None);
    assert_eq!(parsed.request.overrides.bar, Some(Bar::P2160));
    // And when the LLM names a bar the user did not type, the typed one stands.
    let fake = Canned::new(answer("dune part two", json!("720p")));
    let parsed = parse_request_llm("new dune part two in 4k", Some(&fake)).await;
    assert_eq!(parsed.request.overrides.bar, Some(Bar::P2160));
    // An answer from an older schema, with no `bar` at all, is still read.
    let mut old = answer("dune part two", Value::Null);
    if let Some(o) = old["overrides"].as_object_mut() {
        o.remove("bar");
    }
    let parsed = parse_request_llm("new dune part two in 4k", Some(&Canned::new(old))).await;
    assert_eq!(parsed.degraded, None);
    assert_eq!(parsed.request.overrides.bar, Some(Bar::P2160));
}

#[tokio::test]
async fn the_request_schema_asks_for_a_nullable_bar() {
    let fake = Canned::new(answer("dune part two", Value::Null));
    parse_request_llm("new dune part two", Some(&fake)).await;
    let schemas = fake.schemas.lock().map(|s| s.clone()).unwrap_or_default();
    let overrides = &schemas[0]["properties"]["overrides"];
    let required: Vec<&str> = overrides["required"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert!(required.contains(&"bar"), "{overrides}");
    let bar = &overrides["properties"]["bar"];
    assert_eq!(
        bar["enum"],
        json!(["2160p", "1080p", "720p", null]),
        "{bar}"
    );
    assert_eq!(bar["type"], json!(["string", "null"]), "{bar}");
}

// ---- HTF-01 fix round: modifiers, titles from the LLM, mid-text bars ----

#[test]
fn without_a_resolution_at_the_end_is_an_exclusion_like_no_and_not() {
    let r = req("dune part two without 4k");
    assert_eq!(r.title, "dune part two");
    assert_eq!(r.overrides.bar, None);
    assert_eq!(r.overrides.exclude_resolutions, [2160]);
}

#[test]
fn a_resolution_after_a_limit_word_is_not_a_wish_and_the_title_keeps_its_words() {
    for text in [
        "dune part two max 1080p",
        "dune part two under 1080p",
        "dune part two below 1080p",
        "dune part two over 720p",
        "dune part two above 720p",
        "dune part two up to 1080p",
        "dune part two -4k",
    ] {
        let r = req(text);
        assert_eq!(r.title, text, "{text}");
        assert_eq!(r.overrides.bar, None, "{text}");
        assert!(r.overrides.exclude_resolutions.is_empty(), "{text}");
    }
}

#[test]
fn an_in_ask_still_strips_after_a_limit_word_earlier_in_the_title() {
    let r = req("under the dome in 4k");
    assert_eq!(r.title, "under the dome");
    assert_eq!(r.overrides.bar, Some(Bar::P2160));
}

#[tokio::test]
async fn a_title_the_llm_returns_with_the_ask_in_it_loses_the_ask() {
    let fake = Canned::new(answer("dune part two in 4k", json!("2160p")));
    let parsed = parse_request_llm("new dune part two in 4k", Some(&fake)).await;
    assert_eq!(parsed.request.title, "dune part two");
    assert_eq!(parsed.request.overrides.bar, Some(Bar::P2160));
    let fake = Canned::new(answer("dune part two 1080p", Value::Null));
    let parsed = parse_request_llm("new dune part two 1080p", Some(&fake)).await;
    assert_eq!(parsed.request.title, "dune part two");
}

#[tokio::test]
async fn an_llm_bar_typed_in_the_middle_of_the_text_is_kept() {
    let fake = Canned::new(answer("dune part two", json!("2160p")));
    let parsed = parse_request_llm("new 4k dune part two", Some(&fake)).await;
    assert_eq!(parsed.request.overrides.bar, Some(Bar::P2160));
    assert!(parsed.notes.is_empty(), "{:?}", parsed.notes);
}

#[tokio::test]
async fn an_llm_bar_for_a_resolution_the_request_excludes_is_dropped_with_a_note() {
    let mut said = answer("dune", json!("2160p"));
    said["overrides"]["exclude_resolutions"] = json!(["2160p"]);
    let parsed = parse_request_llm("dune new, no 4k", Some(&Canned::new(said))).await;
    assert_eq!(parsed.degraded, None);
    assert_eq!(parsed.request.overrides.bar, None);
    assert_eq!(parsed.request.overrides.exclude_resolutions, [2160]);
    assert_eq!(
        parsed.notes,
        ["LLM bar 2160p dropped: you excluded that resolution"]
    );
}

#[tokio::test]
async fn an_excluded_resolution_is_not_put_back_by_the_rules_reading_of_in_4k() {
    let mut said = answer("dune part two", json!("2160p"));
    said["overrides"]["exclude_resolutions"] = json!(["2160p"]);
    let parsed = parse_request_llm("new dune part two in 4k", Some(&Canned::new(said))).await;
    assert_eq!(parsed.degraded, None);
    assert_eq!(parsed.request.overrides.bar, None);
    assert_eq!(parsed.request.overrides.exclude_resolutions, [2160]);
    assert_eq!(
        parsed.notes,
        ["LLM bar 2160p dropped: you excluded that resolution"]
    );
}
