//! The title ladder: when a movie search finds nothing that meets the request's bar, search
//! the film's other titles, then phrases the local LLM suggests, stopping after the first
//! step where something meets the bar.
//!
//! Step `1` is the request's own search; `2a` is the deterministic variants
//! ([`title_variants`]); `2b` is what the LLM suggests from the film's facts. Every query of a
//! step runs before the bar is checked, so the step's report lines are always complete. Rows
//! accumulate across steps, each remembering what found it ([`Provenance`]); a row found by
//! another title of the film may be named by it ([`TitleAlias`]) as well as by the request's.
//! The LLM is asked at most once, and only for phrases to search: it supplies no fact, and the
//! rows it leads to face the same filters, runtime check included, as any other.

mod variants;

use std::collections::{HashMap, HashSet};

use crate::config::BehaviourConfig;
use crate::easynews::{FileType, Row, SearchBackend, SearchQuery, search_all};
use crate::error::Result;
use crate::get::movie;
use crate::llm::jobs::title_phrases;
use crate::llm::{LlmClient, RulesOnlyReason};
use crate::metadata::{FilmFacts, MetadataProvider};
use crate::prefs::{Bar, VideoPrefs};
use crate::rank::{Ranking, TitleAlias, grade, rank_for_movie_aliased, repost_key};
use crate::request::{Request, search_text};

pub use variants::title_variants;
use variants::{is_year, kept_alternatives, query_text};

/// Why step 2b did not run when the LLM could not be reached.
pub const LLM_OFFLINE: &str = "LLM offline";
/// Why step 2b did not run for want of a film to ask about.
pub const NO_FILM_FACTS: &str = "no film facts";

/// How a row was found; each variant holds the query text that found it.
#[derive(Debug, Clone, PartialEq)]
pub enum Provenance {
    /// The request's own title, step 1.
    Title(String),
    /// One of TMDB's alternative titles for the film.
    TmdbAlternative(String),
    /// A rule: the short title plus the year.
    Rule(String),
    /// A phrase the LLM suggested.
    LlmPhrase(String),
}

impl Provenance {
    /// The query that found the row.
    pub fn query(&self) -> &str {
        match self {
            Provenance::Title(q)
            | Provenance::TmdbAlternative(q)
            | Provenance::Rule(q)
            | Provenance::LlmPhrase(q) => q,
        }
    }

    /// What kind of query it was, as `--why` says it.
    pub fn kind(&self) -> &'static str {
        match self {
            Provenance::Title(_) => "title",
            Provenance::TmdbAlternative(_) => "TMDB alternative title",
            Provenance::Rule(_) => "rule",
            Provenance::LlmPhrase(_) => "LLM phrase",
        }
    }
}

/// One query of the climb, or a step that did not run.
#[derive(Debug, Clone, PartialEq)]
pub struct StepReport {
    /// `"1"`, `"2a"` or `"2b"`.
    pub step: String,
    /// The text searched; `None` for a step that was skipped.
    pub query: Option<String>,
    /// Ranked rows (rows past the filters) this query added.
    pub new_rows: usize,
    /// Of those, how many meet the bar and were not found unchecked.
    pub met: usize,
    /// Why the step did not run.
    pub skipped: Option<String>,
}

impl StepReport {
    /// The line that reports this query, such as
    /// `step 2a "transformers 2 2009": 3 new, 1 meets 1080p`.
    pub fn line(&self, bar: Bar) -> String {
        if let Some(reason) = &self.skipped {
            return format!("step {} skipped: {reason}", self.step);
        }
        let what = if self.step == "1" {
            "candidates"
        } else {
            "new"
        };
        let met = if self.met == 0 {
            format!("none meets {bar}")
        } else {
            format!("{} meets {bar}", self.met)
        };
        let query = self
            .query
            .as_deref()
            .map_or(String::new(), |q| format!(" \"{q}\""));
        format!("step {}{query}: {} {what}, {met}", self.step, self.new_rows)
    }
}

/// What the climb found.
pub struct Climb {
    /// Every row found by every step that ran, ranked.
    pub ranking: Ranking,
    pub steps: Vec<StepReport>,
    /// What found each row, by the row's hash.
    pub provenance: HashMap<String, Provenance>,
    /// Hashes of ranked rows an LLM phrase found that have no runtime of their own, so the
    /// film's runtime could not be checked against them.
    pub unchecked: HashSet<String>,
    pub bar: Bar,
    /// The first search's last page fetched and the number of pages it has.
    pub page: (u32, u32),
}

/// What looking a film up found, and what the user is told about how.
#[derive(Debug, Clone, PartialEq)]
pub struct Lookup {
    /// `None`: no film, or the provider looks up no films.
    pub facts: Option<FilmFacts>,
    /// Lines to show before the search, as `get` shows them: `using "X" for "Y"`,
    /// `TMDB has no "Y"; using "X"`, `also possible: ...`, `year fixed: ...`.
    pub banners: Vec<String>,
    /// Why the LLM could not suggest a title when it was asked and could not answer.
    pub llm_failure: Option<RulesOnlyReason>,
}

/// Look the film `request` names up on TMDB and read its facts. `text` is what the user typed,
/// which is all the LLM is told when TMDB has no film of that title. `Ok(None)`: no film, or
/// the provider looks up no films. `Err`: TMDB could not be asked. Use [`lookup_film_with`]
/// to learn when another film than the one named was taken.
pub async fn lookup_film(
    metadata: &dyn MetadataProvider,
    llm: Option<&dyn LlmClient>,
    request: &Request,
    text: &str,
) -> Result<Option<FilmFacts>> {
    Ok(lookup_film_with(metadata, llm, request, text).await?.facts)
}

/// As [`lookup_film`], with the banners the resolution wrote: a film taken in place of the one
/// named (a spelling TMDB fixed, an LLM suggestion, a year it corrected) is never silent.
pub async fn lookup_film_with(
    metadata: &dyn MetadataProvider,
    llm: Option<&dyn LlmClient>,
    request: &Request,
    text: &str,
) -> Result<Lookup> {
    let resolution = movie::resolve(metadata, llm, request, text).await;
    if let Some(error) = resolution.metadata_error {
        return Err(error);
    }
    let facts = match resolution.found {
        Some(found) => metadata.film_facts(found.tmdb_id).await?,
        None => None,
    };
    Ok(Lookup {
        facts,
        banners: resolution.banners,
        llm_failure: resolution.llm_failure,
    })
}

/// What a climb searches for and is held to.
#[derive(Clone, Copy)]
pub struct Case<'a> {
    pub request: &'a Request,
    pub facts: Option<&'a FilmFacts>,
    pub prefs: &'a VideoPrefs,
    pub behaviour: &'a BehaviourConfig,
    pub bar: Bar,
}

/// [`climb_with`] over the first page of every query, and nothing said while it runs.
pub async fn climb(
    search: &dyn SearchBackend,
    llm: Option<&dyn LlmClient>,
    request: &Request,
    facts: Option<&FilmFacts>,
    prefs: &VideoPrefs,
    behaviour: &BehaviourConfig,
    bar: Bar,
) -> Result<Climb> {
    let case = Case {
        request,
        facts,
        prefs,
        behaviour,
        bar,
    };
    climb_with(search, llm, &case, 1, &mut |_| {}).await
}

/// Search for `case.request`, then climb the ladder until something meets `case.bar`: step 1
/// is its own title, step 2a the variants of [`title_variants`], step 2b the LLM's phrases.
/// Every query fetches up to `pages` pages, and `progress` hears each step's report as it is
/// made.
///
/// Step 2b is reported only when there is an `llm` to ask: skipped for want of facts (checked
/// first, so nothing is asked), or because the LLM could not answer.
pub async fn climb_with(
    search: &dyn SearchBackend,
    llm: Option<&dyn LlmClient>,
    case: &Case<'_>,
    pages: u32,
    progress: &mut dyn FnMut(&StepReport),
) -> Result<Climb> {
    let mut climber = Climber {
        search,
        case: *case,
        pages: pages.max(1),
        rows: Vec::new(),
        seen: HashSet::new(),
        provenance: HashMap::new(),
        aliases: HashMap::new(),
        groups: HashMap::new(),
        steps: Vec::new(),
        page: (1, 1),
        progress,
    };
    let first = query_text(&search_text(case.request));
    let mut earlier = vec![first.clone()];
    let one = vec![(first.clone(), Provenance::Title(first))];
    if climber.step("1", one).await? {
        return Ok(climber.finish());
    }
    let variants = title_variants(case.facts, case.request, case.prefs, case.behaviour);
    earlier.extend(variants.iter().map(|(q, _)| q.clone()));
    if climber.step("2a", variants).await? {
        return Ok(climber.finish());
    }
    if let Some(llm) = llm {
        match climber.phrases(llm, &earlier).await {
            Ok(phrases) => {
                climber.step("2b", phrases).await?;
            }
            Err(reason) => climber.skip("2b", reason),
        }
    }
    Ok(climber.finish())
}

/// The climb in progress: every row found so far and what found it.
struct Climber<'a> {
    search: &'a dyn SearchBackend,
    case: Case<'a>,
    pages: u32,
    rows: Vec<Row>,
    seen: HashSet<String>,
    provenance: HashMap<String, Provenance>,
    aliases: HashMap<String, TitleAlias>,
    /// The first row of each set of reposts, which keeps the set's provenance.
    groups: HashMap<(String, u64), String>,
    steps: Vec<StepReport>,
    page: (u32, u32),
    progress: &'a mut dyn FnMut(&StepReport),
}

impl Climber<'_> {
    fn report(&mut self, report: StepReport) {
        (self.progress)(&report);
        self.steps.push(report);
    }

    fn skip(&mut self, step: &str, reason: &str) {
        self.report(StepReport {
            step: step.to_owned(),
            query: None,
            new_rows: 0,
            met: 0,
            skipped: Some(reason.to_owned()),
        });
    }

    /// Run every query of `step`, then say whether any of them found a row that meets the bar.
    async fn step(&mut self, step: &str, queries: Vec<(String, Provenance)>) -> Result<bool> {
        let mut met = 0;
        for (text, how) in queries {
            met += self.query(step, &text, how).await?;
        }
        Ok(met > 0)
    }

    /// Search `text`, keep the rows not seen before, and report what they add. Returns how
    /// many of the new ranked rows meet the bar.
    async fn query(&mut self, step: &str, text: &str, how: Provenance) -> Result<usize> {
        let found = search_all(
            self.search,
            &SearchQuery::new(text, FileType::Video),
            self.pages,
        )
        .await?;
        if step == "1" {
            self.page = (found.page, found.num_pages);
        }
        let alias = alias_of(text);
        let mut fresh = HashSet::new();
        for row in found.rows {
            if !self.seen.insert(row.hash.clone()) {
                continue;
            }
            let key = repost_key(&row);
            match self.groups.get(&key).cloned() {
                // A repost of a row already found is that row: it keeps how it was found.
                Some(first) => {
                    if let Some(how) = self.provenance.get(&first).cloned() {
                        self.provenance.insert(row.hash.clone(), how);
                    }
                    if let Some(alias) = self.aliases.get(&first).cloned() {
                        self.aliases.insert(row.hash.clone(), alias);
                    }
                }
                None => {
                    self.groups.insert(key.clone(), row.hash.clone());
                    fresh.insert(key);
                    self.provenance.insert(row.hash.clone(), how.clone());
                    // Only a title other than the request's needs an alias.
                    if !matches!(how, Provenance::Title(_)) {
                        self.aliases.insert(row.hash.clone(), alias.clone());
                    }
                }
            }
            self.rows.push(row);
        }
        let ranking = self.rank();
        let unchecked = self.unchecked_in(&ranking);
        let runtime = self.case.facts.and_then(|f| f.runtime_mins);
        let added: Vec<_> = ranking
            .candidates
            .iter()
            .filter(|s| fresh.contains(&repost_key(&s.candidate.row)))
            .collect();
        let met = added
            .iter()
            .filter(|s| {
                !unchecked.contains(&s.candidate.row.hash)
                    && grade(&s.candidate, self.case.prefs, runtime).meets(self.case.bar)
            })
            .count();
        let new_rows = added.len();
        self.report(StepReport {
            step: step.to_owned(),
            query: Some(text.to_owned()),
            new_rows,
            met,
            skipped: None,
        });
        Ok(met)
    }

    fn rank(&self) -> Ranking {
        rank_for_movie_aliased(
            &self.rows,
            self.case.request,
            self.case.prefs,
            self.case.behaviour,
            self.case.facts.and_then(|f| f.runtime_mins),
            &self.aliases,
        )
    }

    /// The hashes of `ranking`'s rows that an LLM phrase found and that have no runtime of
    /// their own: the film's runtime was never checked against them.
    fn unchecked_in(&self, ranking: &Ranking) -> HashSet<String> {
        ranking
            .candidates
            .iter()
            .filter(|s| s.candidate.runtime_secs.is_none())
            .map(|s| &s.candidate.row.hash)
            .filter(|hash| matches!(self.provenance.get(*hash), Some(Provenance::LlmPhrase(_))))
            .cloned()
            .collect()
    }

    /// The queries of step 2b: what the LLM suggests from the film's facts, normalised and
    /// without any query already run. `Err` carries why the step cannot run.
    async fn phrases(
        &mut self,
        llm: &dyn LlmClient,
        earlier: &[String],
    ) -> std::result::Result<Vec<(String, Provenance)>, &'static str> {
        let max = self.case.behaviour.max_variant_queries;
        let Some(facts) = self.case.facts else {
            return Err(NO_FILM_FACTS);
        };
        if max == 0 {
            return Err("no variant queries allowed");
        }
        let alternatives = kept_alternatives(facts, self.case.prefs);
        let phrases = match title_phrases(llm, facts, &alternatives, max).await {
            Ok(phrases) => phrases,
            Err(RulesOnlyReason::Invalid) => return Err("LLM answer discarded"),
            Err(_) => return Err(LLM_OFFLINE),
        };
        let mut seen: HashSet<String> = earlier.iter().cloned().collect();
        let queries: Vec<(String, Provenance)> = phrases
            .iter()
            .map(|p| query_text(p))
            .filter(|text| !text.is_empty() && seen.insert(text.clone()))
            .take(max)
            .map(|text| (text.clone(), Provenance::LlmPhrase(text)))
            .collect();
        if queries.is_empty() {
            return Err("no new phrases");
        }
        Ok(queries)
    }

    fn finish(self) -> Climb {
        let ranking = self.rank();
        let unchecked = self.unchecked_in(&ranking);
        Climb {
            ranking,
            steps: self.steps,
            provenance: self.provenance,
            unchecked,
            bar: self.case.bar,
            page: self.page,
        }
    }
}

/// The title words of a query and the year at its end: `transformers 2 2009` is the alias
/// `transformers 2` of 2009. A query that is nothing but a year keeps it as words.
fn alias_of(query: &str) -> TitleAlias {
    if let Some((words, last)) = query.rsplit_once(' ')
        && is_year(last)
    {
        return TitleAlias {
            words: words.to_owned(),
            year: last.parse().ok(),
        };
    }
    TitleAlias {
        words: query.to_owned(),
        year: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alias_is_the_query_without_its_year() {
        let alias = |q| alias_of(q);
        assert_eq!(
            alias("transformers 2 2009"),
            TitleAlias {
                words: "transformers 2".to_owned(),
                year: Some(2009)
            }
        );
        assert_eq!(
            alias("rotf"),
            TitleAlias {
                words: "rotf".to_owned(),
                year: None
            }
        );
        // A query that is only a year keeps it as its words.
        assert_eq!(
            alias("2012"),
            TitleAlias {
                words: "2012".to_owned(),
                year: None
            }
        );
        assert_eq!(alias("2012 2009").words, "2012");
        assert_eq!(alias("film 1899").year, None);
    }

    #[test]
    fn a_provenance_names_its_query_and_its_kind() {
        let all = [
            (Provenance::Title("a".to_owned()), "title"),
            (
                Provenance::TmdbAlternative("a".to_owned()),
                "TMDB alternative title",
            ),
            (Provenance::Rule("a".to_owned()), "rule"),
            (Provenance::LlmPhrase("a".to_owned()), "LLM phrase"),
        ];
        for (how, kind) in all {
            assert_eq!(how.query(), "a");
            assert_eq!(how.kind(), kind);
        }
    }
}
