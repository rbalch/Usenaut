use std::{error::Error, sync::Mutex, time::Duration};

use usenaut_core::{
    error::{Error as CoreError, Result},
    metadata::{Episode, MetadataProvider, MovieMatch, ShowMatch},
    request::parse_request,
    resolve::{Reading, resolve},
};

type TestResult = std::result::Result<(), Box<dyn Error>>;

#[derive(Default)]
struct Provider {
    show: Option<ShowMatch>,
    films: Option<Vec<MovieMatch>>,
    fails: (bool, bool),
    barrier: Option<tokio::sync::Barrier>,
    calls: Mutex<Vec<(&'static str, String, Option<u16>)>>,
}

fn unavailable() -> CoreError {
    CoreError::Unsupported {
        what: "fixture unavailable".to_owned(),
    }
}

#[async_trait::async_trait]
impl MetadataProvider for Provider {
    async fn find_show(&self, title: &str, year: Option<u16>) -> Result<Vec<ShowMatch>> {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(("show", title.to_owned(), year));
        if let Some(barrier) = &self.barrier {
            barrier.wait().await;
        }
        if self.fails.0 {
            Err(unavailable())
        } else {
            Ok(self.show.clone().into_iter().collect())
        }
    }
    async fn find_movie(&self, title: &str, year: Option<u16>) -> Result<Option<Vec<MovieMatch>>> {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(("film", title.to_owned(), year));
        if let Some(barrier) = &self.barrier {
            barrier.wait().await;
        }
        if self.fails.1 {
            Err(unavailable())
        } else {
            Ok(self.films.clone())
        }
    }
    async fn episodes(&self, _: u32, _: u32) -> Result<Vec<Episode>> {
        Err(unavailable())
    }
    async fn seasons(&self, _: u32) -> Result<Vec<u32>> {
        Err(unavailable())
    }
    async fn latest_aired_season(&self, _: u32) -> Result<Option<u32>> {
        Err(unavailable())
    }
}

fn show(name: &str) -> ShowMatch {
    ShowMatch {
        tvmaze_id: 1,
        name: name.to_owned(),
        premiered_year: None,
        status: String::new(),
    }
}

fn film(id: u32, name: &str, released: bool) -> MovieMatch {
    MovieMatch {
        tmdb_id: id,
        title: name.to_owned(),
        year: Some(1996),
        released,
        popularity: 1.0,
        runtime_mins: Some(98),
    }
}

#[tokio::test]
async fn known_show_beats_unreleased_film() {
    let show = show("Rick and Morty");
    let metadata = Provider {
        show: Some(show.clone()),
        films: Some(vec![film(1, "Untitled Rick and Morty Film", false)]),
        ..Provider::default()
    };
    let result = resolve(&parse_request("rick and morty"), &metadata).await;
    assert_eq!(result.reading, Reading::Show { show });
    assert_eq!(
        result.reason,
        "read as TV: TVmaze has the show, TMDB's film is unreleased"
    );
}

#[tokio::test]
async fn first_released_exact_film_wins_over_a_higher_hit() {
    let film_match = film(2, "The Dune: Part Two", true);
    let metadata = Provider {
        films: Some(vec![
            film(1, "Dune Part Two", false),
            film_match.clone(),
            film(3, "Dune Part Two", true),
        ]),
        ..Provider::default()
    };
    let result = resolve(&parse_request("dune part two"), &metadata).await;
    assert_eq!(result.reading, Reading::Film { film: film_match });
    assert_eq!(
        result.reason,
        "read as a film: TMDB has it, TVmaze has no show by that name"
    );
}

#[tokio::test]
async fn conflicting_metadata_keeps_both_hits() {
    let show = show("Fargo");
    let film = film(1, "Fargo", true);
    let metadata = Provider {
        show: Some(show.clone()),
        films: Some(vec![film.clone()]),
        ..Provider::default()
    };
    let result = resolve(&parse_request("fargo"), &metadata).await;
    assert_eq!(result.reading, Reading::Ambiguous { show, film });
    assert_eq!(
        result.reason,
        "both a show and a film; reading it as the film"
    );
}

#[tokio::test]
async fn typed_tv_needs_no_classifier_lookups() {
    let metadata = Provider::default();
    for (text, kind) in [
        ("babylon 5 s05", "a season"),
        ("babylon 5 s05e03", "an episode"),
    ] {
        let result = resolve(&parse_request(text), &metadata).await;
        assert_eq!(result.reading, Reading::Typed);
        assert_eq!(
            result.reason,
            format!("read as TV: the request names {kind}")
        );
    }
    assert!(
        metadata
            .calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    );
}

#[tokio::test]
async fn failures_report_only_the_unavailable_providers() {
    let request = parse_request("fargo");
    for (fails, expected) in [
        (
            (true, false),
            "read as a film: TMDB has it (TVmaze unreachable)",
        ),
        (
            (false, true),
            "read as TV: TVmaze has the show (TMDB unreachable)",
        ),
        (
            (true, true),
            "read as typed (TVmaze unreachable) (TMDB unreachable)",
        ),
    ] {
        let metadata = Provider {
            show: Some(show("Fargo")),
            films: Some(vec![film(1, "Fargo", true)]),
            fails,
            ..Provider::default()
        };
        let result = resolve(&request, &metadata).await;
        assert_eq!(result.reason, expected);
        match fails {
            (true, false) => assert!(matches!(result.reading, Reading::Film { .. })),
            (false, true) => assert!(matches!(result.reading, Reading::Show { .. })),
            _ => assert_eq!(result.reading, Reading::AsTyped { film: None }),
        }
    }
}

#[tokio::test]
async fn no_movie_provider_is_not_an_outage() {
    let result = resolve(&parse_request("fargo"), &Provider::default()).await;
    assert_eq!(result.reading, Reading::AsTyped { film: None });
    assert_eq!(result.reason, "read as typed");
}

#[tokio::test]
async fn metadata_lookups_start_together_and_receive_the_year() -> TestResult {
    let metadata = Provider {
        barrier: Some(tokio::sync::Barrier::new(2)),
        ..Provider::default()
    };
    let request = parse_request("the office 2005");
    let _ = tokio::time::timeout(Duration::from_secs(2), resolve(&request, &metadata)).await?;
    let mut calls = metadata.calls.into_inner()?;
    calls.sort();
    assert_eq!(
        calls,
        [
            ("film", "the office".to_owned(), Some(2005)),
            ("show", "the office".to_owned(), Some(2005))
        ]
    );
    Ok(())
}

struct AnswerTitle(usenaut_core::agent::Answer);

#[async_trait::async_trait]
impl usenaut_core::agent::Questions for AnswerTitle {
    fn can_answer(&self) -> bool {
        true
    }

    async fn ask(&self, q: &usenaut_core::agent::Question) -> usenaut_core::agent::Answer {
        assert_eq!(q.text, "fargo: the show or the film?");
        assert_eq!(
            q.options[0].text,
            "The show: Fargo, season count unavailable"
        );
        assert_eq!(q.options[1].text, "The film: Fargo (1996)");
        assert_eq!(q.options[2].text, "Stop");
        assert_eq!(q.options[0].backed_by, "TVmaze · season count unavailable");
        assert_eq!(q.options[1].backed_by, "TMDB · 1996");
        assert!(q.options[2].backed_by.is_empty());
        self.0.clone()
    }
}

#[tokio::test]
async fn settle_uses_only_the_actual_pair_and_handles_missing_details() {
    use usenaut_core::{
        agent::{Answer, Nobody},
        resolve::{Settled, settle},
    };
    let show = show("Fargo");
    let film = film(275, "Fargo", true);
    let resolved = usenaut_core::resolve::Resolved {
        reading: Reading::Ambiguous {
            show: show.clone(),
            film: film.clone(),
        },
        reason: "both a show and a film; reading it as the film".into(),
    };
    let req = parse_request("fargo");
    let metadata = Provider::default();
    for (choice, expected, reason) in [
        (0, Reading::Show { show }, "read as TV: you chose the show"),
        (
            1,
            Reading::Film { film: film.clone() },
            "read as a film: you chose the film",
        ),
    ] {
        let got = settle(
            &req,
            resolved.clone(),
            &metadata,
            &AnswerTitle(Answer::Chose(choice)),
        )
        .await;
        assert_eq!(
            got,
            Settled::Read(usenaut_core::resolve::Resolved {
                reading: expected,
                reason: reason.into()
            })
        );
    }
    assert_eq!(
        settle(
            &req,
            resolved.clone(),
            &metadata,
            &AnswerTitle(Answer::Stop)
        )
        .await,
        Settled::Stopped
    );
    assert_eq!(
        settle(&req, resolved, &metadata, &Nobody).await,
        Settled::Read(usenaut_core::resolve::Resolved {
            reading: Reading::Film { film },
            reason: "both a show and a film; reading it as the film (nobody to ask)".into(),
        })
    );
}

#[tokio::test]
async fn fd10_only_matching_unreleased_film_changes_show_reason() {
    let matched_show = show("Fargo");
    for films in [vec![], vec![film(42, "Unrelated Film", false)]] {
        let metadata = Provider {
            show: Some(matched_show.clone()),
            films: Some(films),
            ..Provider::default()
        };
        let result = resolve(&parse_request("fargo"), &metadata).await;
        assert_eq!(
            result.reading,
            Reading::Show {
                show: matched_show.clone()
            }
        );
        assert_eq!(result.reason, "read as TV: TVmaze has the show");
    }
}
