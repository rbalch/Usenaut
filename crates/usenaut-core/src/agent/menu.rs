use super::{Attempt, Facts, MenuOption, Move, StepRecord};
use crate::{easynews::FileType, metadata::normalise_title};

pub(super) fn normalize(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(super) fn checked(
    facts: &Facts,
    done: &[StepRecord],
    query: &str,
    file_type: FileType,
) -> bool {
    let key = normalize(query);
    (file_type == FileType::Video && facts.searched.iter().any(|q| normalize(q) == key))
        || facts
            .attempted
            .iter()
            .chain(done.iter().flat_map(|step| &step.attempts))
            .any(|attempt| attempt.file_type == file_type && normalize(&attempt.query) == key)
        || (file_type == FileType::Video
            && done
                .iter()
                .filter(|step| step.attempts.is_empty())
                .filter_map(|step| step.query.as_ref())
                .any(|q| normalize(q) == key))
}

pub(super) fn archive_queries(facts: &Facts, done: &[StepRecord]) -> Vec<Attempt> {
    let title = facts.request.as_ref().map_or_else(
        || crate::request::parse_request(&facts.typed).title,
        |r| r.title.clone(),
    );
    let mut names = vec![title];
    names.extend(film_queries(facts));
    if let Some(request) = &facts.request
        && let Some(year) = request.year
    {
        names.push(format!("{} {year}", request.title));
    }
    let mut result: Vec<Attempt> = Vec::new();
    for name in names {
        let query = normalize(&name);
        if !query.is_empty()
            && !checked(facts, done, &query, FileType::Archive)
            && !result.iter().any(|a| a.query == query)
        {
            result.push(Attempt {
                query,
                file_type: FileType::Archive,
            });
        }
    }
    result
}

fn film_queries(facts: &Facts) -> Vec<String> {
    let Some(film) = &facts.film else {
        return Vec::new();
    };
    let mut names = Vec::new();
    if let Some(year) = film.year {
        names.push(format!("{} {year}", film.title));
    }
    names.extend(film.alternative_titles.iter().map(|alt| alt.title.clone()));
    names.push(film.original_title.clone());
    names
}

pub(super) fn season_query(facts: &Facts, n: u32) -> Option<String> {
    facts
        .show
        .as_ref()
        .map(|f| format!("{} s{n:02}", normalize(&f.show.name)))
}

pub fn build(facts: &Facts, done: &[StepRecord]) -> Vec<MenuOption> {
    let mut moves = Vec::new();
    let mut searches = Vec::new();
    if let Some(show) = &facts.show {
        let name = normalize(&show.show.name);
        if let Some(season) = show.season {
            searches.push(format!("{name} s{season:02}"));
            searches.push(format!("{name} season {season}"));
            if let Some(first) = show
                .episodes
                .iter()
                .filter(|ep| ep.aired && ep.season == season)
                .map(|ep| ep.number)
                .min()
            {
                searches.push(format!(
                    "{}.s{season:02}e{first:02}",
                    normalise_title(&name, false).replace(' ', ".")
                ));
            }
        }
        searches.push(name.clone());
        if let Some(year) = show.show.premiered_year {
            searches.push(format!("{name} {year}"));
        }
        if let (Some(season), Some(aliases)) = (show.season, &facts.other_names) {
            searches.extend(aliases.iter().map(|alias| format!("{alias} s{season:02}")));
        }
    } else if facts
        .request
        .as_ref()
        .is_none_or(|request| request.kind == crate::request::RequestKind::Movie)
    {
        searches.extend(film_queries(facts));
    }
    for search in searches {
        let query = normalize(&search);
        if !query.is_empty() && !checked(facts, done, &query, FileType::Video) {
            let mv = Move::Search { query };
            if !moves.contains(&mv) {
                moves.push(mv);
            }
        }
    }
    if let Some(show) = &facts.show {
        if facts.other_names.is_none() {
            moves.push(Move::OtherNames);
        }
        let mut seasons = show.seasons.clone();
        seasons.sort_unstable();
        seasons.dedup();
        seasons.retain(|&n| {
            season_query(facts, n).is_some_and(|q| !checked(facts, done, &q, FileType::Video))
        });
        moves.extend(seasons.iter().map(|&n| Move::Season { n }));
        if !seasons.is_empty() {
            moves.push(Move::WholeShow);
        }
    } else if facts
        .request
        .as_ref()
        .is_none_or(|request| request.kind == crate::request::RequestKind::Movie)
        && !archive_queries(facts, done).is_empty()
    {
        moves.push(Move::RarSets);
    }
    let mut menu: Vec<_> = moves
        .into_iter()
        .filter(|mv| !done.iter().any(|step| step.mv.as_ref() == Some(mv)))
        .take(12)
        .enumerate()
        .map(|(i, mv)| MenuOption {
            id: format!("m{}", i + 1),
            describes: mv.description(),
            mv,
        })
        .collect();
    menu.push(MenuOption {
        id: "stop".into(),
        mv: Move::Stop,
        describes: "stop".into(),
    });
    menu
}
