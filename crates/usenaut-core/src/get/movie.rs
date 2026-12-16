//! A movie in the `get` flow: resolving the request against TMDB before anything is searched.
//!
//! TMDB decides what the film is called; the LLM may only propose another title to look up
//! when TMDB has none for the typed one. The year the user typed is a hint, never a filter.
//! Whatever comes back is untrusted text: it names files (after sanitising) and is shown by
//! the adapter through `printable`, and it is never put into a prompt.

use crate::error::Error;
use crate::llm::jobs::did_you_mean;
use crate::llm::{LlmClient, RulesOnlyReason};
use crate::metadata::{METADATA_UNAVAILABLE_BANNER, MetadataProvider, MovieMatch, normalise_title};
use crate::request::Request;

/// Shown when TMDB, and so the LLM's suggestions, knew no such film.
const NOT_FOUND_BANNER: &str = "not found on TMDB: names from the request";

/// The film a movie request resolved to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MovieFound {
    pub tmdb_id: u32,
    /// As TMDB spells it, which rows are matched against and files are named from.
    pub title: String,
    pub year: Option<u16>,
    /// What a release's length is checked against, when TMDB said.
    pub runtime_mins: Option<u32>,
}

/// What resolving a movie request found.
#[derive(Debug, Default)]
pub(crate) struct Resolution {
    /// `None`: no lookup, or no film: the request's own words stand.
    pub found: Option<MovieFound>,
    /// Lines for the session's banner list.
    pub banners: Vec<String>,
    /// Why the LLM could not be used, when it was asked and could not answer.
    pub llm_failure: Option<RulesOnlyReason>,
    /// The film is not the one the user named: an LLM suggestion stands in for the title.
    pub swapped: bool,
    /// What TMDB said when it could not be asked (a fixed, key-free message).
    pub metadata_error: Option<Error>,
}

/// Look `request`'s film up. `text` is what the user typed, which is all the LLM is told.
pub(crate) async fn resolve(
    metadata: &dyn MetadataProvider,
    llm: Option<&dyn LlmClient>,
    request: &Request,
    text: &str,
) -> Resolution {
    let movies = metadata.find_movie(&request.title, request.year).await;
    resolve_with_lookup(metadata, llm, request, text, movies).await
}

pub(super) async fn resolve_with_lookup(
    metadata: &dyn MetadataProvider,
    llm: Option<&dyn LlmClient>,
    request: &Request,
    text: &str,
    movies: crate::resolve::Movies,
) -> Resolution {
    let mut out = Resolution::default();
    let unavailable = |mut out: Resolution, error: Error| {
        out.found = None;
        out.metadata_error = Some(error);
        out.swapped = false;
        out.banners = vec![METADATA_UNAVAILABLE_BANNER.to_owned()];
        out
    };
    let matches = match movies {
        // This provider looks up no movies: nothing to say.
        Ok(None) => return out,
        Err(e) => return unavailable(out, e),
        Ok(Some(matches)) => matches,
    };
    let original_title = normalise_title(&request.title, true);
    if let Some(chosen) = choose_movie(matches, &original_title) {
        // Say so when the film is not the one named, apart from how it is spelt.
        if normalise_title(&chosen.title, true) != original_title {
            out.banners.push(format!(
                "using \"{}\" for \"{}\"",
                label(&chosen),
                request.title
            ));
        }
        adopt(&mut out, request, chosen);
        return out;
    }

    // TMDB has nothing under this title: the LLM proposes, TMDB decides.
    out.banners.push(NOT_FOUND_BANNER.to_owned());
    let Some(llm) = llm else {
        return out;
    };
    let suggestions = match did_you_mean(llm, text).await {
        Ok(suggestions) => suggestions,
        Err(reason) => {
            out.llm_failure = Some(reason);
            return out;
        }
    };
    let mut found: Vec<MovieMatch> = Vec::new();
    for title in suggestions {
        let normalised = normalise_title(&title, true);
        if normalised == original_title {
            continue;
        }
        match metadata.find_movie(&title, request.year).await {
            Err(e) => return unavailable(out, e),
            Ok(Some(matches)) => {
                // Two suggestions can be the same film.
                if let Some(m) = choose_movie(matches, &normalised)
                    && !found.iter().any(|f| f.tmdb_id == m.tmdb_id)
                {
                    found.push(m);
                }
            }
            Ok(None) => {}
        }
    }
    // The most popular suggestion; the first of equals.
    let mut best = None;
    for (i, m) in found.iter().enumerate() {
        if best.is_none_or(|b: usize| m.popularity > found[b].popularity) {
            best = Some(i);
        }
    }
    let Some(best) = best else {
        return out;
    };
    let chosen = found.remove(best);
    out.banners = vec![format!(
        "TMDB has no \"{}\"; using \"{}\"",
        request.title,
        label(&chosen)
    )];
    if !found.is_empty() {
        let others: Vec<String> = found.iter().map(label).collect();
        out.banners
            .push(format!("also possible: {}", others.join(", ")));
    }
    out.swapped = true;
    adopt(&mut out, request, chosen);
    out
}

/// Use the detail lookup's choice while keeping the provider's best fallback.
fn choose_movie(matches: Vec<MovieMatch>, normalised_title: &str) -> Option<MovieMatch> {
    let index = MovieMatch::released_title_index(&matches, normalised_title).unwrap_or(0);
    matches.into_iter().nth(index)
}

/// `Title (2024)`, or `Title` when TMDB has no date.
fn label(m: &MovieMatch) -> String {
    match m.year {
        Some(year) => format!("{} ({year})", m.title),
        None => m.title.clone(),
    }
}

/// Take `chosen` as the film, saying so when it fixes the year the user typed.
fn adopt(out: &mut Resolution, request: &Request, chosen: MovieMatch) {
    if let (Some(typed), Some(year)) = (request.year, chosen.year)
        && typed != year
    {
        out.banners.push(format!(
            "year fixed: you typed {typed}, TMDB has {} as {year}",
            chosen.title
        ));
    }
    out.found = Some(MovieFound {
        tmdb_id: chosen.tmdb_id,
        title: chosen.title,
        year: chosen.year,
        runtime_mins: chosen.runtime_mins,
    });
}
