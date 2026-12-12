//! Deterministic title variants: the film's other titles, as queries.

use std::collections::HashSet;

use super::Provenance;
use crate::config::BehaviourConfig;
use crate::metadata::{FilmFacts, normalise_title};
use crate::prefs::VideoPrefs;
use crate::request::{Request, search_text};

/// Is `word` a four-digit year, as a release name writes one?
pub(super) fn is_year(word: &str) -> bool {
    word.len() == 4
        && word.bytes().all(|b| b.is_ascii_digit())
        && word
            .parse::<u16>()
            .is_ok_and(|y| (1900..=2099).contains(&y))
}

/// Does the normalised `text` hold a year word?
fn has_year(text: &str) -> bool {
    text.split(' ').any(is_year)
}

/// What a row is searched for under: the words Easynews is sent for `title`.
pub(super) fn query_text(title: &str) -> String {
    normalise_title(title, false)
}

/// The alternative titles of `facts` written for one of the prefs' countries, as TMDB spells
/// them, each once.
pub(super) fn kept_alternatives(facts: &FilmFacts, prefs: &VideoPrefs) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for alt in &facts.alternative_titles {
        let wanted = prefs
            .language
            .title_countries
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&alt.country));
        if wanted && !kept.contains(&alt.title) {
            kept.push(alt.title.clone());
        }
    }
    kept
}

/// `title` up to its first `:` or ` - `, when there is one.
fn short_title(title: &str) -> Option<&str> {
    let cut = [title.find(':'), title.find(" - ")]
        .into_iter()
        .flatten()
        .min()?;
    Some(&title[..cut])
}

/// The queries step 2a runs, in order, with what each came from: each alternative title kept
/// by the prefs' countries (with the film's year appended when its title holds none), then the
/// short title plus the year. Normalised like the first search's text, never equal to it or
/// to each other, and at most `behaviour.max_variant_queries`. With no `facts` only the short
/// title of the request's own words runs, and only with the year typed.
pub fn title_variants(
    facts: Option<&FilmFacts>,
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
) -> Vec<(String, Provenance)> {
    title_variants_after(
        facts,
        request,
        prefs,
        behaviour,
        &query_text(&search_text(request)),
    )
}

/// As [`title_variants`] when the first search is `first`, which is never a variant.
pub(super) fn title_variants_after(
    facts: Option<&FilmFacts>,
    request: &Request,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
    first: &str,
) -> Vec<(String, Provenance)> {
    let (canonical, year) = match facts {
        Some(f) => (f.title.as_str(), f.year),
        None => (request.title.as_str(), request.year),
    };
    let mut wanted: Vec<(String, bool)> = Vec::new();
    if let Some(facts) = facts {
        for title in kept_alternatives(facts, prefs) {
            let text = query_text(&title);
            let text = match year {
                Some(y) if !has_year(&text) && !text.is_empty() => format!("{text} {y}"),
                _ => text,
            };
            wanted.push((text, false));
        }
    }
    if let (Some(short), Some(year)) = (short_title(canonical), year) {
        let short = query_text(short);
        if !short.is_empty() && short != query_text(canonical) {
            wanted.push((format!("{short} {year}"), true));
        }
    }
    let mut seen: HashSet<String> = HashSet::from([first.to_owned()]);
    wanted
        .into_iter()
        .filter(|(text, _)| !text.is_empty() && seen.insert(text.clone()))
        .map(|(text, rule)| {
            let how = if rule {
                Provenance::Rule(text.clone())
            } else {
                Provenance::TmdbAlternative(text.clone())
            };
            (text, how)
        })
        .take(behaviour.max_variant_queries)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::AltTitle;
    use crate::request::parse_request;

    fn facts(title: &str, year: Option<u16>, alts: &[(&str, &str)]) -> FilmFacts {
        FilmFacts {
            tmdb_id: 1,
            title: title.to_owned(),
            year,
            runtime_mins: None,
            imdb_id: None,
            original_title: title.to_owned(),
            original_language: "en".to_owned(),
            alternative_titles: alts
                .iter()
                .map(|(country, title)| AltTitle {
                    country: (*country).to_owned(),
                    title: (*title).to_owned(),
                })
                .collect(),
            collection: Vec::new(),
        }
    }

    fn run(f: Option<&FilmFacts>, typed: &str) -> Vec<String> {
        let prefs = VideoPrefs::defaults().unwrap_or_else(|e| panic!("{e}"));
        title_variants(
            f,
            &parse_request(typed),
            &prefs,
            &BehaviourConfig::default(),
        )
        .into_iter()
        .map(|(q, _)| q)
        .collect()
    }

    #[test]
    fn a_year_word_is_four_digits_between_1900_and_2099() {
        for yes in ["1900", "2009", "2099"] {
            assert!(is_year(yes), "{yes}");
        }
        for no in ["1899", "2100", "209", "20090", "20a9", "", "-2009"] {
            assert!(!is_year(no), "{no}");
        }
    }

    #[test]
    fn a_short_title_ends_at_the_first_colon_or_spaced_dash() {
        assert_eq!(short_title("Dune: Part Two"), Some("Dune"));
        assert_eq!(short_title("Dune - Part Two"), Some("Dune"));
        assert_eq!(short_title("A - B: C"), Some("A"));
        assert_eq!(short_title("A: B - C"), Some("A"));
        assert_eq!(short_title("Spider-Man"), None);
        assert_eq!(short_title("Alien"), None);
    }

    #[test]
    fn a_title_that_holds_a_year_keeps_it_and_one_that_does_not_gets_the_films() {
        let f = facts(
            "Blade Runner 2049",
            Some(2017),
            &[("US", "Blade Runner 2"), ("GB", "Blade Runner 2049")],
        );
        assert_eq!(
            run(Some(&f), "blade runner 2049"),
            ["blade runner 2 2017", "blade runner 2049"],
            "a title with a year in it gets no second one"
        );
    }

    #[test]
    fn a_variant_equal_to_the_first_search_is_left_out() {
        let f = facts(
            "Alien",
            None,
            &[("US", "ALIEN!"), ("GB", "Alien: Director's Cut")],
        );
        assert_eq!(run(Some(&f), "alien"), ["alien director s cut"]);
    }

    #[test]
    fn a_film_with_no_year_gets_titles_as_they_are_and_no_short_title() {
        let f = facts("Dune: Part Two", None, &[("US", "Dune 2")]);
        assert_eq!(run(Some(&f), "dune part two"), ["dune 2"]);
    }

    #[test]
    fn a_country_matches_in_any_case_and_a_title_is_kept_once() {
        let f = facts(
            "Alien",
            Some(1979),
            &[("us", "Alien 1"), ("US", "Alien 1"), ("DE", "Das Wesen")],
        );
        assert_eq!(run(Some(&f), "alien"), ["alien 1 1979"]);
    }

    #[test]
    fn the_short_title_is_not_a_variant_when_it_is_the_whole_title() {
        let f = facts("Dune: ", Some(2021), &[]);
        assert_eq!(run(Some(&f), "dune 2021"), Vec::<String>::new());
    }

    #[test]
    fn a_zero_cap_means_no_variants() {
        let f = facts("A: B", Some(2000), &[("US", "C")]);
        let prefs = VideoPrefs::defaults().unwrap_or_else(|e| panic!("{e}"));
        let none = BehaviourConfig {
            max_variant_queries: 0,
            ..BehaviourConfig::default()
        };
        assert!(title_variants(Some(&f), &parse_request("x"), &prefs, &none).is_empty());
    }
}
