//! Read a title as a show or a film using metadata.
use crate::error::Result;
use crate::metadata::{MetadataProvider, MovieMatch, ShowMatch, normalise_title};
use crate::request::{Request, RequestKind};

#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    Typed,
    Show { show: ShowMatch },
    Film { film: MovieMatch },
    Ambiguous { show: ShowMatch, film: MovieMatch },
    AsTyped { film: Option<MovieMatch> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub reading: Reading,
    pub reason: String,
}

pub(crate) type Movies = Result<Option<Vec<MovieMatch>>>;

pub async fn resolve(request: &Request, metadata: &dyn MetadataProvider) -> Resolved {
    with_lookup(request, metadata).await.0
}

/// The film path needs the original lookup outcome to distinguish a disabled provider,
/// an unavailable provider and a successful empty search.
pub(crate) async fn with_lookup(
    request: &Request,
    metadata: &dyn MetadataProvider,
) -> (Resolved, Movies) {
    if request.kind != RequestKind::Movie {
        let kind = if request.kind == RequestKind::Episode {
            "an episode"
        } else {
            "a season"
        };
        return (
            Resolved {
                reading: Reading::Typed,
                reason: format!("read as TV: the request names {kind}"),
            },
            Ok(None),
        );
    }
    let (shows, movies) = tokio::join!(
        metadata.find_show(&request.title, request.year),
        metadata.find_movie(&request.title, request.year),
    );
    let title = normalise_title(&request.title, true);
    let show = shows
        .as_ref()
        .ok()
        .and_then(|hits| {
            hits.iter()
                .find(|hit| normalise_title(&hit.name, true) == title)
        })
        .cloned();
    let films = movies
        .as_ref()
        .ok()
        .and_then(Option::as_deref)
        .unwrap_or_default();
    let film = MovieMatch::released_title_index(films, &title).map(|index| films[index].clone());
    let (reading, reason) = match (show, film) {
        (Some(show), Some(film)) => (
            Reading::Ambiguous { show, film },
            "both a show and a film; reading it as the film".to_owned(),
        ),
        (Some(show), None) => {
            let suffix = if movies.is_err() {
                " (TMDB unreachable)"
            } else if !title.is_empty()
                && films.first().is_some_and(|first| {
                    !first.released && normalise_title(&first.title, true).contains(&title)
                })
            {
                ", TMDB's film is unreleased"
            } else {
                ""
            };
            (
                Reading::Show { show },
                format!("read as TV: TVmaze has the show{suffix}"),
            )
        }
        (None, Some(film)) => {
            let suffix = if shows.is_err() {
                " (TVmaze unreachable)"
            } else {
                ", TVmaze has no show by that name"
            };
            (
                Reading::Film { film },
                format!("read as a film: TMDB has it{suffix}"),
            )
        }
        (None, None) => {
            let mut reason = "read as typed".to_owned();
            if shows.is_err() {
                reason.push_str(" (TVmaze unreachable)");
            }
            if movies.is_err() {
                reason.push_str(" (TMDB unreachable)");
            }
            (
                Reading::AsTyped {
                    film: films.first().cloned(),
                },
                reason,
            )
        }
    };
    (Resolved { reading, reason }, movies)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Settled {
    Read(Resolved),
    Stopped,
}

pub async fn settle(
    request: &Request,
    resolved: Resolved,
    metadata: &dyn MetadataProvider,
    questions: &dyn crate::agent::Questions,
) -> Settled {
    settle_title(&request.title, resolved, metadata, questions).await
}

pub(crate) async fn settle_title(
    typed: &str,
    resolved: Resolved,
    metadata: &dyn MetadataProvider,
    questions: &dyn crate::agent::Questions,
) -> Settled {
    use crate::agent::{Answer, Question, QuestionOption};
    let Reading::Ambiguous { show, film } = resolved.reading else {
        return Settled::Read(resolved);
    };
    if !questions.can_answer() {
        return Settled::Read(Resolved {
            reading: Reading::Film { film },
            reason: format!("{} (nobody to ask)", resolved.reason),
        });
    }
    let year = |year: Option<u16>| year.map_or_else(String::new, |year| format!(" ({year})"));
    let count = metadata.seasons(show.tvmaze_id).await.map_or_else(
        |_| "season count unavailable".into(),
        |seasons| format!("{} seasons", seasons.len()),
    );
    let question = Question {
        text: format!("{typed}: the show or the film?"),
        options: vec![
            QuestionOption {
                id: format!("open_show:{}", show.tvmaze_id),
                text: format!(
                    "The show: {}{}, {count}",
                    show.name,
                    year(show.premiered_year)
                ),
                backed_by: format!("TVmaze · {count}"),
            },
            QuestionOption {
                id: format!("open_film:{}", film.tmdb_id),
                text: format!("The film: {}{}", film.title, year(film.year)),
                backed_by: film
                    .year
                    .map_or_else(|| "TMDB".into(), |year| format!("TMDB · {year}")),
            },
            QuestionOption::stop(),
        ],
    };
    let (reading, reason) = match questions.ask(&question).await {
        Answer::Chose(0) => (Reading::Show { show }, "read as TV: you chose the show"),
        Answer::Chose(1) => (Reading::Film { film }, "read as a film: you chose the film"),
        _ => return Settled::Stopped,
    };
    Settled::Read(Resolved {
        reading,
        reason: reason.into(),
    })
}
