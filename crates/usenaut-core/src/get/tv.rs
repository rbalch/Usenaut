//! TV episodes in the `get` flow: resolving the show and checking the episode against what
//! metadata knows, and ranking a row list for one episode.
//!
//! Metadata advises names and checks; it never blocks a get it cannot answer. When the
//! provider fails or knows no such show, the request's own words are used and the checks are
//! skipped. What it returns is untrusted text: it names files (after sanitising) and is
//! shown by the adapter through `printable`, and it is never put into a prompt.

use crate::config::BehaviourConfig;
use crate::easynews::Row;
use crate::error::{Error, Result};
use crate::metadata::MetadataProvider;
use crate::prefs::VideoPrefs;
use crate::rank::{Ranking, rank_for_episode, rank_for_movie};
use crate::request::Request;

use super::movie::MovieFound;
use super::naming::title_case;

/// The one TV episode a session is about.
#[derive(Debug, Clone)]
pub(super) struct TvEpisode {
    pub season: u32,
    pub episode: u32,
    /// The episode's slot length, when metadata said.
    pub runtime_mins: Option<u32>,
    /// The show's name as metadata spells it, which rows are matched against; `None` when
    /// metadata could not say, and the request's title stands.
    pub canonical: Option<String>,
}

/// What resolving a TV request found.
pub(super) struct Resolved {
    /// The name the files are saved and recorded under.
    pub title: String,
    pub year: Option<u16>,
    pub episode: TvEpisode,
    /// Metadata could not answer: the banner is due and the checks were skipped.
    pub degraded: bool,
    /// Why, when metadata failed (as opposed to knowing no such show). Never has a URL.
    pub reason: Option<String>,
    /// The season's aired episode numbers, ascending; empty for a single episode, and when
    /// metadata could not say.
    pub aired: Vec<u32>,
    pub show: Option<crate::agent::ShowFacts>,
}

/// Resolve `request`'s show and check that season `season` and episode `number` exist and
/// have aired. Asks metadata before anything is searched.
pub(super) async fn resolve(
    metadata: &dyn MetadataProvider,
    request: &Request,
    season: u32,
    number: u32,
) -> Result<Resolved> {
    let from_the_request = |why: Option<Error>| Resolved {
        title: title_case(&request.title),
        year: None,
        episode: TvEpisode {
            season,
            episode: number,
            runtime_mins: None,
            canonical: None,
        },
        degraded: true,
        aired: Vec::new(),
        show: None,
        reason: why.map(|e| match e {
            Error::Metadata { message } => message,
            other => other.to_string(),
        }),
    };
    let shows = match metadata.find_show(&request.title, request.year).await {
        Ok(shows) => shows,
        Err(e) => return Ok(from_the_request(Some(e))),
    };
    let Some(show) = shows.into_iter().next() else {
        return Ok(from_the_request(None));
    };
    let seasons = match metadata.seasons(show.tvmaze_id).await {
        Ok(seasons) => seasons,
        Err(e) => return Ok(from_the_request(Some(e))),
    };
    let episodes = match metadata.episodes(show.tvmaze_id, season).await {
        Ok(episodes) => episodes,
        Err(e) => return Ok(from_the_request(Some(e))),
    };

    if let (Some(&first), Some(&last)) = (seasons.first(), seasons.last())
        && !seasons.contains(&season)
    {
        return Err(Error::NoSuchSeason {
            show: show.name,
            season,
            first,
            last,
        });
    }
    let Some(found) = episodes.iter().find(|e| e.number == number) else {
        if episodes.is_empty() && seasons.is_empty() {
            // Nothing of the show has aired: the episode is not past the end, it is not out.
            return Err(Error::NotAiredYet {
                show: show.name,
                season,
                episode: number,
                airs: None,
            });
        }
        return Err(Error::NoSuchEpisode {
            show: show.name,
            season,
            episode: number,
            first: episodes.iter().map(|e| e.number).min().unwrap_or(0),
            last: episodes.iter().map(|e| e.number).max().unwrap_or(0),
        });
    };
    if !found.aired {
        return Err(Error::NotAiredYet {
            show: show.name,
            season,
            episode: number,
            airs: found.airdate,
        });
    }
    Ok(Resolved {
        year: show.premiered_year,
        episode: TvEpisode {
            season,
            episode: number,
            runtime_mins: found.runtime_mins,
            canonical: Some(show.name.clone()),
        },
        title: show.name.clone(),
        show: Some(crate::agent::ShowFacts {
            show,
            season: Some(season),
            seasons,
            episodes,
        }),
        degraded: false,
        reason: None,
        aired: Vec::new(),
    })
}

/// Resolve `request`'s show and the aired episodes of `season`. Asks metadata before
/// anything is searched. `Resolved::episode` has no episode of its own here (number 0) and
/// carries the shortest aired runtime; `Resolved::aired` lists the aired episodes.
///
/// The season's rules follow [`resolve`]'s: a season the show has not aired is `NoSuchSeason`,
/// a show with nothing aired (or a season whose episodes have all yet to air) is
/// `NotAiredYet`, and metadata that cannot answer degrades to the request's own words with no
/// episode list.
pub(super) async fn resolve_season(
    metadata: &dyn MetadataProvider,
    request: &Request,
    season: u32,
    selected_show: Option<(crate::metadata::ShowMatch, Vec<u32>)>,
) -> Result<Resolved> {
    let from_the_request = |why: Option<Error>| Resolved {
        title: title_case(&request.title),
        year: None,
        episode: TvEpisode {
            season,
            episode: 0,
            runtime_mins: None,
            canonical: None,
        },
        degraded: true,
        reason: why.map(|e| match e {
            Error::Metadata { message } => message,
            other => other.to_string(),
        }),
        aired: Vec::new(),
        show: None,
    };
    let (show, seasons) = if let Some(selection) = selected_show {
        selection
    } else {
        let show = match metadata.find_show(&request.title, request.year).await {
            Ok(shows) => match shows.into_iter().next() {
                Some(show) => show,
                None => return Ok(from_the_request(None)),
            },
            Err(e) => return Ok(from_the_request(Some(e))),
        };
        let seasons = match metadata.seasons(show.tvmaze_id).await {
            Ok(seasons) => seasons,
            Err(e) => return Ok(from_the_request(Some(e))),
        };
        (show, seasons)
    };
    let episodes = match metadata.episodes(show.tvmaze_id, season).await {
        Ok(episodes) => episodes,
        Err(e) => return Ok(from_the_request(Some(e))),
    };

    if let (Some(&first), Some(&last)) = (seasons.first(), seasons.last())
        && !seasons.contains(&season)
    {
        return Err(Error::NoSuchSeason {
            show: show.name,
            season,
            first,
            last,
        });
    }
    let mut aired: Vec<u32> = episodes
        .iter()
        .filter(|e| e.aired)
        .map(|e| e.number)
        .collect();
    aired.sort_unstable();
    aired.dedup();
    if aired.is_empty() {
        let first = episodes.iter().min_by_key(|e| e.number);
        return Err(Error::NotAiredYet {
            show: show.name,
            season,
            episode: first.map_or(1, |e| e.number),
            airs: first.and_then(|e| e.airdate),
        });
    }
    Ok(Resolved {
        year: show.premiered_year,
        episode: TvEpisode {
            season,
            episode: 0,
            runtime_mins: episodes
                .iter()
                .filter(|e| e.aired)
                .filter_map(|e| e.runtime_mins)
                .min(),
            canonical: Some(show.name.clone()),
        },
        title: show.name.clone(),
        show: Some(crate::agent::ShowFacts {
            show,
            season: Some(season),
            seasons,
            episodes,
        }),
        degraded: false,
        reason: None,
        aired,
    })
}

/// Rank `rows` for `request`: for an episode with the runtime floor and the canonical title;
/// otherwise as a movie, with TMDB's title, year and runtime when it knew the film.
pub(super) fn rank_rows(
    rows: &[Row],
    request: &Request,
    tv: Option<&TvEpisode>,
    movie: Option<&MovieFound>,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
) -> Ranking {
    let Some(tv) = tv else {
        let mut request = request.clone();
        if let Some(film) = movie {
            request.title = film.title.clone();
            request.year = film.year.or(request.year);
        }
        return rank_for_movie(
            rows,
            &request,
            prefs,
            behaviour,
            movie.and_then(|m| m.runtime_mins),
        );
    };
    let mut request = request.clone();
    if let Some(name) = &tv.canonical {
        request.title = name.clone();
    }
    rank_for_episode(rows, &request, prefs, behaviour, tv.runtime_mins)
}
