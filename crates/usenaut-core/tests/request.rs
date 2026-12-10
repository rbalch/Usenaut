//! Acceptance tests for G-03: `parse_request`, regex only.

use usenaut_core::request::{Request, RequestKind, parse_request};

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
