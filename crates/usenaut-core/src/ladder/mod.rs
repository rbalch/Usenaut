//! The title ladder: when a movie search finds nothing that meets the request's bar, search
//! the film's other titles, then phrases the local LLM suggests, stopping after the first
//! step where something meets the bar.
//!
//! Step `1` is the request's own search; `2a` is the deterministic variants
//! ([`title_variants`]); `2b` is what the LLM suggests from the film's facts; `3` searches RAR
//! sets for the step-1 text and for each 2a/2b query that found a row, and ranks them with the
//! video rows. Every query of a step runs before the bar is checked, so the step's report lines
//! are always complete. Rows accumulate across steps, each remembering what found it
//! ([`Provenance`]) and the search it came from ([`RowSource`]); a row or set found by another
//! title of the film may be named by it ([`TitleAlias`]) as well as by the request's. The LLM
//! is asked at most once, and only for phrases to search: it supplies no fact, and the rows it
//! leads to face the same filters, runtime check included, as any other.

mod variants;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::config::BehaviourConfig;
use crate::easynews::{FileType, Row, SearchBackend, SearchPage, SearchQuery, search_all};
use crate::error::Result;
use crate::get::movie;
use crate::llm::jobs::{Rescued, rescue_names, title_phrases};
use crate::llm::{LlmClient, RulesOnlyReason};
use crate::metadata::{FilmFacts, MetadataProvider};
use crate::prefs::{Bar, VideoPrefs};
use crate::rank::{
    ArchiveSet, Candidate, Ranking, TitleAlias, grade, group_sets, merge_rankings,
    rank_for_movie_rescued, rank_sets, repost_key,
};
use crate::request::{Request, search_text};

pub use variants::title_variants;
use variants::{is_year, kept_alternatives, query_text, title_variants_after};

/// Result pages an archive search reads at most.
const ARCHIVE_PAGES: u32 = 3;

/// Why step 2b or the name rescue did not run when the LLM could not be reached.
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
    Inkling {
        step: usize,
        query: String,
    },
    /// A RAR set: every archive query that found it, in step order, each with whether it came
    /// from an LLM phrase.
    Archive {
        queries: Vec<(String, bool)>,
    },
}

impl Provenance {
    /// The query that found the row.
    pub fn query(&self) -> &str {
        match self {
            Provenance::Title(q)
            | Provenance::TmdbAlternative(q)
            | Provenance::Rule(q)
            | Provenance::LlmPhrase(q) => q,
            Provenance::Inkling { query, .. } => query,
            Provenance::Archive { queries } => queries.first().map_or("", |(q, _)| q),
        }
    }

    /// What kind of query it was, as `--why` says it.
    pub fn kind(&self) -> &'static str {
        match self {
            Provenance::Title(_) => "title",
            Provenance::TmdbAlternative(_) => "TMDB alternative title",
            Provenance::Rule(_) => "rule",
            Provenance::LlmPhrase(_) => "LLM phrase",
            Provenance::Inkling { .. } => "inkling",
            Provenance::Archive { .. } => "archive",
        }
    }
}

/// One query of the climb, or a step that did not run.
#[derive(Debug, Clone, PartialEq)]
pub struct StepReport {
    /// `"1"`, `"2a"`, `"2b"` or `"3"`.
    pub step: String,
    /// The text searched; `None` for a step that was skipped.
    pub query: Option<String>,
    /// Ranked rows (rows past the filters) this query added.
    pub new_rows: usize,
    /// Of those, how many meet the bar and were not found unchecked.
    pub met: usize,
    /// Why the step did not run.
    pub skipped: Option<String>,
    /// What the name-rescue step read; `Some` only for step `"r"`.
    pub rescue: Option<RescueCounts>,
}

/// What the name-rescue step did: names sent to the LLM, and rows whose rank changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RescueCounts {
    pub read: usize,
    pub changed: usize,
}

impl StepReport {
    /// The line that reports this query, such as
    /// `step 2a "transformers 2 2009": 3 new, 1 meets 1080p`.
    pub fn line(&self, bar: Bar) -> String {
        if let Some(reason) = &self.skipped {
            return format!("step {} skipped: {reason}", self.step);
        }
        if let Some(rescue) = self.rescue {
            let met = if self.met == 0 {
                format!("none meets {bar}")
            } else {
                format!("{} meet {bar}", self.met)
            };
            return format!(
                "step {} rescue: read {} names, {} changed rank, {met}",
                self.step, rescue.read, rescue.changed
            );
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

/// The furthest step of the ladder a climb may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Title,
    Variants,
    Rescue,
    Phrases,
    Archives,
}

/// The search a row came from: what it takes to download it, and to search again for a fresh
/// signature.
#[derive(Debug, Clone)] // no PartialEq: SearchPage has none
pub struct RowSource {
    pub(crate) scene_episode: bool,
    pub query: String,
    pub file_type: FileType,
    pub page: Arc<SearchPage>,
}

/// What the climb found.
pub struct Climb {
    /// Every row found by every step that ran, ranked.
    pub ranking: Ranking,
    pub steps: Vec<StepReport>,
    pub(crate) rule_steps: Vec<crate::agent::StepRecord>,
    /// What found each row, by the row's hash.
    pub provenance: HashMap<String, Provenance>,
    /// Hashes of ranked rows an LLM phrase found that have no runtime of their own, so the
    /// film's runtime could not be checked against them.
    pub unchecked: HashSet<String>,
    /// The search each row came from, by the row's hash (a set's volumes: each its own).
    pub sources: HashMap<String, RowSource>,
    pub bar: Bar,
    /// The first search's last page fetched and the number of pages it has.
    pub page: (u32, u32),
    /// The first search, which a fallback download of a row with no source of its own uses.
    pub(crate) first: Option<RowSource>,
    /// Everything the ranking was made from, to rank again under a refined request.
    pub(crate) pool: Pool,
}

impl Climb {
    /// Every video row found, in the order found.
    pub(crate) fn video_rows(&self) -> &[Row] {
        &self.pool.rows
    }

    /// The ranking of what was found for `request` (a refined one, perhaps), as the climb
    /// made it: video rows and sets together, `runtime_mins` the film's.
    pub(crate) fn rerank(
        &self,
        request: &Request,
        runtime_mins: Option<u32>,
        prefs: &VideoPrefs,
        behaviour: &BehaviourConfig,
    ) -> Ranking {
        self.pool
            .rank(request, runtime_mins, prefs, behaviour)
            .ranking
    }
}

/// Everything the climb found, kept apart from its ranking so the ranking can be made again.
#[derive(Clone, Default)]
pub(crate) struct Pool {
    rows: Vec<Row>,
    aliases: HashMap<String, TitleAlias>,
    /// What found each video row, by hash.
    provenance: HashMap<String, Provenance>,
    /// What the LLM read from the names of bare rows, by hash; applied to the kept rows after the
    /// filters, so it never changes which rows are kept.
    rescued: HashMap<String, Rescued>,
    archive_rows: Vec<Row>,
    archive_hashes: HashSet<String>,
    /// Every archive query run, in order, with whether an LLM phrase made it.
    archive_queries: Vec<(String, bool)>,
    /// The archive queries (indexes into `archive_queries`) that returned a volume, by the
    /// volume's file name, extension and poster.
    found_by: HashMap<(String, String, String), Vec<usize>>,
}

/// What [`Pool::rank`] makes.
struct Ranked {
    /// Video rows and sets in one order.
    ranking: Ranking,
    /// Hashes of ranked rows and sets with no runtime of their own, found only by LLM phrases.
    unchecked: HashSet<String>,
    /// What found each set, by its first volume's hash: every set grouped, ranked or not.
    sets: HashMap<String, Provenance>,
}

impl Pool {
    fn add_archive_page(
        &mut self,
        source: &RowSource,
        from_phrase: bool,
        sources: &mut HashMap<String, RowSource>,
    ) {
        let at = self.archive_queries.len();
        self.archive_queries
            .push((source.query.clone(), from_phrase));
        for row in &source.page.rows {
            let found = self
                .found_by
                .entry((row.name.clone(), row.extension.clone(), row.poster.clone()))
                .or_default();
            if found.last() != Some(&at) {
                found.push(at);
            }
            if self.archive_hashes.insert(row.hash.clone()) {
                sources
                    .entry(row.hash.clone())
                    .or_insert_with(|| source.clone());
                self.archive_rows.push(row.clone());
            }
        }
    }

    fn rank(
        &self,
        request: &Request,
        runtime_mins: Option<u32>,
        prefs: &VideoPrefs,
        behaviour: &BehaviourConfig,
    ) -> Ranked {
        let video = rank_for_movie_rescued(
            &self.rows,
            request,
            prefs,
            behaviour,
            runtime_mins,
            &self.aliases,
            &self.rescued,
        );
        let grouped = group_sets(&self.archive_rows);
        let mut sets_found = HashMap::new();
        let mut set_aliases = HashMap::new();
        for set in &grouped.sets {
            let Some(first) = set.volumes.first() else {
                continue;
            };
            let mut found: Vec<usize> = set
                .volumes
                .iter()
                .filter_map(|v| {
                    self.found_by
                        .get(&(v.name.clone(), v.extension.clone(), v.poster.clone()))
                })
                .flatten()
                .copied()
                .collect();
            found.sort_unstable();
            found.dedup();
            let queries: Vec<(String, bool)> = found
                .iter()
                .filter_map(|&i| self.archive_queries.get(i).cloned())
                .collect();
            let mut aliases: Vec<String> = Vec::new();
            for (query, _) in &queries {
                let words = alias_of(query).words;
                if !aliases.contains(&words) {
                    aliases.push(words);
                }
            }
            set_aliases.insert(first.hash.clone(), aliases);
            sets_found.insert(first.hash.clone(), Provenance::Archive { queries });
        }
        let sets = rank_sets(
            &grouped.sets,
            &self.rows,
            request,
            prefs,
            behaviour,
            &set_aliases,
        );
        let mut unchecked: HashSet<String> = video
            .candidates
            .iter()
            .filter(|s| s.candidate.runtime_secs.is_none())
            .map(|s| &s.candidate.row.hash)
            .filter(|hash| matches!(self.provenance.get(*hash), Some(Provenance::LlmPhrase(_))))
            .cloned()
            .collect();
        unchecked.extend(
            sets.candidates
                .iter()
                .map(|s| &s.candidate.row.hash)
                .filter(|hash| match sets_found.get(*hash) {
                    Some(Provenance::Archive { queries }) => {
                        !queries.is_empty() && queries.iter().all(|(_, phrase)| *phrase)
                    }
                    _ => false,
                })
                .cloned(),
        );
        let hashes: Vec<String> = unchecked.iter().cloned().collect();
        Ranked {
            ranking: merge_rankings(video, sets, &hashes, behaviour),
            unchecked,
            sets: sets_found,
        }
    }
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
    pub max_step: Step,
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
        max_step: Step::Phrases,
    };
    climb_with(search, llm, &case, 1, None, &mut |_| {}).await
}

/// Search for `case.request`, then climb the ladder until something meets `case.bar` or
/// `case.max_step` is reached: step 1 is `step1` (the request's own words when `None`), step 2a
/// the variants of [`title_variants`], step 2b the LLM's phrases, step 3 the RAR sets of the
/// step-1 text and of each 2a/2b query that found a row. Every query of the video steps
/// fetches up to `pages` pages (an archive query up to three), and `progress` hears each
/// step's report as it is made.
///
/// Step 2b is reported only when there is an `llm` to ask: skipped for want of facts (checked
/// first, so nothing is asked), or because the LLM could not answer.
pub async fn climb_with(
    search: &dyn SearchBackend,
    llm: Option<&dyn LlmClient>,
    case: &Case<'_>,
    pages: u32,
    step1: Option<&str>,
    progress: &mut dyn FnMut(&StepReport),
) -> Result<Climb> {
    let mut climber = Climber {
        search,
        case: *case,
        pages: pages.max(1),
        pool: Pool::default(),
        seen: HashSet::new(),
        groups: HashMap::new(),
        sources: HashMap::new(),
        archive_sources: HashMap::new(),
        ran: Vec::new(),
        ranked_sets: HashSet::new(),
        steps: Vec::new(),
        rule_steps: Vec::new(),
        page: (1, 1),
        first: None,
        progress,
    };
    let first = step1
        .map(query_text)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| query_text(&search_text(case.request)));
    let mut earlier = vec![first.clone()];
    let one = vec![(first.clone(), Provenance::Title(first.clone()))];
    if climber.step("1", one).await? || case.max_step < Step::Variants {
        return Ok(climber.finish());
    }
    let variants =
        title_variants_after(case.facts, case.request, case.prefs, case.behaviour, &first);
    earlier.extend(variants.iter().map(|(q, _)| q.clone()));
    if climber.step("2a", variants).await? || case.max_step < Step::Rescue {
        return Ok(climber.finish());
    }
    if let Some(llm) = llm
        && climber.rescue(llm).await
    {
        return Ok(climber.finish());
    }
    if case.max_step < Step::Phrases {
        return Ok(climber.finish());
    }
    if let Some(llm) = llm {
        match climber.phrases(llm, &earlier).await {
            Ok(phrases) => {
                if climber.step("2b", phrases).await? {
                    return Ok(climber.finish());
                }
            }
            Err(reason) => climber.skip("2b", reason),
        }
    }
    if case.max_step >= Step::Archives {
        climber.archives(&first).await?;
    }
    Ok(climber.finish())
}

/// The climb in progress: every row found so far and what found it.
struct Climber<'a> {
    search: &'a dyn SearchBackend,
    case: Case<'a>,
    pages: u32,
    pool: Pool,
    /// The hashes of the video rows found.
    seen: HashSet<String>,
    /// The hashes of the archive rows found.
    /// The first row of each set of reposts, which keeps the set's provenance.
    groups: HashMap<(String, u64), String>,
    sources: HashMap<String, RowSource>,
    archive_sources: HashMap<String, RowSource>,
    /// Each video query run, in order, with how it came about and how many raw rows it returned.
    ran: Vec<(String, Provenance, usize)>,
    /// The (name, poster) of every set ranked so far.
    ranked_sets: HashSet<(String, String)>,
    steps: Vec<StepReport>,
    rule_steps: Vec<crate::agent::StepRecord>,
    page: (u32, u32),
    first: Option<RowSource>,
    progress: &'a mut dyn FnMut(&StepReport),
}

impl Climber<'_> {
    fn report(&mut self, report: StepReport) {
        (self.progress)(&report);
        self.steps.push(report);
    }

    fn skip(&mut self, step: &str, reason: &str) {
        self.rule_steps.push(crate::agent::StepRecord {
            rule: Some(format!("title ladder {step}")),
            skipped: Some(reason.to_owned()),
            ..Default::default()
        });
        self.report(StepReport {
            step: step.to_owned(),
            query: None,
            new_rows: 0,
            met: 0,
            skipped: Some(reason.to_owned()),
            rescue: None,
        });
    }

    fn runtime(&self) -> Option<u32> {
        self.case.facts.and_then(|f| f.runtime_mins)
    }

    fn rank(&self) -> Ranked {
        self.pool.rank(
            self.case.request,
            self.runtime(),
            self.case.prefs,
            self.case.behaviour,
        )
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
        let page = Arc::new(
            search_all(
                self.search,
                &SearchQuery::new(text, FileType::Video),
                self.pages,
            )
            .await?,
        );
        let source = RowSource {
            scene_episode: false,
            query: text.to_owned(),
            file_type: FileType::Video,
            page: page.clone(),
        };
        if step == "1" {
            self.page = (page.page, page.num_pages);
            self.first = Some(source.clone());
        }
        self.ran
            .push((text.to_owned(), how.clone(), page.rows.len()));
        let alias = alias_of(text);
        let mut fresh = HashSet::new();
        for row in &page.rows {
            if !self.seen.insert(row.hash.clone()) {
                continue;
            }
            self.sources.insert(row.hash.clone(), source.clone());
            let key = repost_key(row);
            match self.groups.get(&key).cloned() {
                // A repost of a row already found is that row: it keeps how it was found.
                Some(first) => {
                    if let Some(how) = self.pool.provenance.get(&first).cloned() {
                        self.pool.provenance.insert(row.hash.clone(), how);
                    }
                    if let Some(alias) = self.pool.aliases.get(&first).cloned() {
                        self.pool.aliases.insert(row.hash.clone(), alias);
                    }
                }
                None => {
                    self.groups.insert(key.clone(), row.hash.clone());
                    fresh.insert(key);
                    self.pool.provenance.insert(row.hash.clone(), how.clone());
                    // Only a title other than the request's needs an alias.
                    if !matches!(how, Provenance::Title(_)) {
                        self.pool.aliases.insert(row.hash.clone(), alias.clone());
                    }
                }
            }
            self.pool.rows.push(row.clone());
        }
        let ranked = self.rank();
        let runtime = self.runtime();
        let added: Vec<_> = ranked
            .ranking
            .candidates
            .iter()
            .filter(|s| fresh.contains(&repost_key(&s.candidate.row)))
            .collect();
        let met = added
            .iter()
            .filter(|s| {
                !ranked.unchecked.contains(&s.candidate.row.hash)
                    && grade(&s.candidate, self.case.prefs, runtime).meets(self.case.bar)
            })
            .count();
        let new_rows = added.len();
        self.record_query(step, &source, &ranked);
        self.report(StepReport {
            step: step.to_owned(),
            query: Some(text.to_owned()),
            new_rows,
            met,
            skipped: None,
            rescue: None,
        });
        Ok(met)
    }

    fn record_query(&mut self, step: &str, source: &RowSource, ranked: &Ranked) {
        let hashes: HashSet<_> = source.page.rows.iter().map(|row| &row.hash).collect();
        let in_page = |candidate: &Candidate| match &candidate.archive {
            Some(set) => {
                source.file_type == FileType::Archive
                    && set.volumes.iter().any(|row| hashes.contains(&row.hash))
            }
            None => source.file_type == FileType::Video && hashes.contains(&candidate.row.hash),
        };
        let ranking = Ranking {
            candidates: ranked
                .ranking
                .candidates
                .iter()
                .filter(|row| in_page(&row.candidate))
                .cloned()
                .collect(),
            dropped: ranked
                .ranking
                .dropped
                .iter()
                .filter(|row| in_page(&row.candidate))
                .cloned()
                .collect(),
            clear_winner: false,
        };
        let meets_bar = ranking.candidates.iter().any(|row| {
            !ranked.unchecked.contains(&row.candidate.row.hash)
                && grade(&row.candidate, self.case.prefs, self.runtime()).meets(self.case.bar)
        });
        let mut record = crate::agent::initial_step(
            &source.query,
            source.file_type,
            source.page.rows.len(),
            &ranking,
            meets_bar,
        );
        record.rule = Some(format!("title ladder {step}"));
        self.rule_steps.push(record);
    }

    /// Step `r`, run when nothing found so far meets the bar: ask the LLM to read the names of
    /// the best-ranked bare rows, apply what it read to those rows' scoring, and report. Skipped
    /// silently when no ranked row is bare; reported as skipped when the LLM cannot answer.
    /// Returns whether a row now meets the bar. The rows kept and dropped are the filters' as
    /// before: the answer only changes the kept rows' fields.
    async fn rescue(&mut self, llm: &dyn LlmClient) -> bool {
        let before = self.rank();
        let cap = self.case.behaviour.max_choices.saturating_mul(2);
        let bare: Vec<&Candidate> = before
            .ranking
            .candidates
            .iter()
            .map(|s| &s.candidate)
            .filter(|c| c.archive.is_none() && c.parsed.bare)
            .take(cap)
            .collect();
        if bare.is_empty() {
            return false;
        }
        let answers = match rescue_names(Some(llm), &bare).await {
            Ok(answers) => answers,
            Err(_) => {
                self.skip("r", LLM_OFFLINE);
                return false;
            }
        };
        let read = bare.len();
        let hashes: Vec<String> = bare.iter().map(|c| c.row.hash.clone()).collect();
        let order = |ranked: &Ranked| -> Vec<String> {
            ranked
                .ranking
                .candidates
                .iter()
                .map(|s| s.candidate.row.hash.clone())
                .collect()
        };
        let was = order(&before);
        for (hash, answer) in hashes.into_iter().zip(answers) {
            if let Some(answer) = answer {
                self.pool.rescued.insert(hash, answer);
            }
        }
        let after = self.rank();
        let changed = order(&after)
            .iter()
            .zip(&was)
            .filter(|(now, then)| now != then)
            .count();
        let runtime = self.runtime();
        let met = after
            .ranking
            .candidates
            .iter()
            .filter(|s| {
                !after.unchecked.contains(&s.candidate.row.hash)
                    && grade(&s.candidate, self.case.prefs, runtime).meets(self.case.bar)
            })
            .count();
        self.rule_steps.push(crate::agent::StepRecord {
            rule: Some("read bare release names".into()),
            found: read,
            kept: read,
            best: after.ranking.candidates.first().map(crate::agent::brief),
            meets_bar: met > 0,
            reason: format!("{changed} ranking positions changed"),
            ..Default::default()
        });
        self.report(StepReport {
            step: "r".to_owned(),
            query: None,
            new_rows: 0,
            met,
            skipped: None,
            rescue: Some(RescueCounts { read, changed }),
        });
        met > 0
    }

    /// Step 3: search for RAR sets with the step-1 text and with each query of steps 2a and 2b
    /// that returned a row, in step order. A set has no runtime, so one found only by LLM
    /// phrases is graded but never counted as meeting the bar.
    async fn archives(&mut self, first: &str) -> Result<()> {
        let mut queries = vec![(first.to_owned(), false)];
        for (text, how, raw) in &self.ran {
            if *raw > 0 && !matches!(how, Provenance::Title(_)) {
                queries.push((text.clone(), matches!(how, Provenance::LlmPhrase(_))));
            }
        }
        for (text, phrase) in queries {
            self.archive_query(&text, phrase).await?;
        }
        Ok(())
    }

    /// Search `text` for archive volumes and report the sets it adds to the ranking.
    async fn archive_query(&mut self, text: &str, from_phrase: bool) -> Result<()> {
        let page = Arc::new(
            search_all(
                self.search,
                &SearchQuery::new(text, FileType::Archive),
                ARCHIVE_PAGES,
            )
            .await?,
        );
        let source = RowSource {
            scene_episode: false,
            query: text.to_owned(),
            file_type: FileType::Archive,
            page: page.clone(),
        };
        self.pool
            .add_archive_page(&source, from_phrase, &mut self.archive_sources);
        let ranked = self.rank();
        let runtime = self.runtime();
        let now: HashSet<(String, String)> = ranked
            .ranking
            .candidates
            .iter()
            .filter_map(|s| s.candidate.archive.as_ref().map(set_key))
            .collect();
        let added: Vec<_> = ranked
            .ranking
            .candidates
            .iter()
            .filter(|s| {
                s.candidate
                    .archive
                    .as_ref()
                    .is_some_and(|a| !self.ranked_sets.contains(&set_key(a)))
            })
            .collect();
        let met = added
            .iter()
            .filter(|s| {
                !ranked.unchecked.contains(&s.candidate.row.hash)
                    && grade(&s.candidate, self.case.prefs, runtime).meets(self.case.bar)
            })
            .count();
        let new_rows = added.len();
        self.ranked_sets = now;
        self.record_query("3", &source, &ranked);
        self.report(StepReport {
            step: "3".to_owned(),
            query: Some(text.to_owned()),
            new_rows,
            met,
            skipped: None,
            rescue: None,
        });
        Ok(())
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
        let ranked = self.rank();
        let mut provenance = self.pool.provenance.clone();
        let mut sources = self.sources.clone();
        // Every volume of a set keeps the search that returned it: a set's volumes can come
        // from different archive queries.
        sources.extend(self.archive_sources.clone());
        for (hash, how) in ranked.sets {
            provenance.insert(hash, how);
        }
        Climb {
            ranking: ranked.ranking,
            steps: self.steps,
            rule_steps: self.rule_steps,
            provenance,
            unchecked: ranked.unchecked,
            sources,
            bar: self.case.bar,
            page: self.page,
            first: self.first,
            pool: self.pool,
        }
    }
}

/// What names a set across archive queries: its name and its poster.
fn set_key(set: &ArchiveSet) -> (String, String) {
    (set.name.clone(), set.poster.clone())
}

/// The title words of a query and the year at its end: `transformers 2 2009` is the alias
/// `transformers 2` of 2009. A query that is nothing but a year keeps it as words.
pub(crate) fn alias_of(query: &str) -> TitleAlias {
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

impl Climb {
    pub(crate) fn absorb_agent(
        &mut self,
        dug: &crate::agent::Dug,
        request: &Request,
        runtime: Option<u32>,
        prefs: &VideoPrefs,
        behaviour: &BehaviourConfig,
    ) {
        for source in &dug.archive_pages {
            self.pool.add_archive_page(source, false, &mut self.sources);
        }
        for source in &dug.film_pages {
            let alias = alias_of(&source.query);
            for row in &source.page.rows {
                if let std::collections::hash_map::Entry::Vacant(slot) =
                    self.sources.entry(row.hash.clone())
                {
                    slot.insert(source.clone());
                    self.pool.rows.push(row.clone());
                    self.pool.aliases.insert(row.hash.clone(), alias.clone());
                }
            }
        }
        let ranked = self.pool.rank(request, runtime, prefs, behaviour);
        self.ranking = ranked.ranking;
        self.unchecked = ranked.unchecked;
        for (hash, origin) in &dug.provenance {
            self.provenance
                .entry(hash.clone())
                .or_insert_with(|| origin.clone());
            self.pool
                .provenance
                .entry(hash.clone())
                .or_insert_with(|| origin.clone());
        }
        for (hash, origin) in ranked.sets {
            use std::collections::hash_map::Entry;
            match self.provenance.entry(hash) {
                Entry::Occupied(mut slot) if matches!(slot.get(), Provenance::Archive { .. }) => {
                    slot.insert(origin);
                }
                Entry::Vacant(slot) => {
                    slot.insert(origin);
                }
                Entry::Occupied(_) => {}
            }
        }
    }

    pub(crate) fn remember_posters(&self, facts: &mut crate::agent::Facts) {
        facts.remember_posters(self.pool.rows.iter().chain(&self.pool.archive_rows));
    }
}

pub(crate) fn rank_agent_archives(
    facts: &mut crate::agent::Facts,
    dug: &mut crate::agent::Dug,
    request: &Request,
    runtime: Option<u32>,
    behaviour: &BehaviourConfig,
    step: &mut crate::agent::StepRecord,
    drops: &mut std::collections::BTreeMap<String, usize>,
) {
    let mut pool = facts.archive_pool.take().unwrap_or_default();
    let mut sources = HashMap::new();
    // The pool already carries rule volumes. Record the new routes for alias matching and
    // keep the first source for each new volume.
    for source in &dug.archive_pages {
        pool.add_archive_page(source, false, &mut sources);
    }
    for (hash, source) in sources {
        if !facts.seen_hashes.contains(&hash) {
            dug.remember_source(&hash, &source, step.n);
        }
    }
    pool.rows.extend(
        dug.film_pages
            .iter()
            .flat_map(|source| &source.page.rows)
            .cloned(),
    );
    let offered: HashSet<_> = dug
        .archive_pages
        .iter()
        .flat_map(|source| &source.page.rows)
        .map(|row| {
            (
                row.name.as_str(),
                row.extension.as_str(),
                row.poster.as_str(),
            )
        })
        .collect();
    let ranked = pool.rank(request, runtime, &facts.prefs, behaviour);
    let touched = |set: &ArchiveSet| {
        set.volumes.iter().any(|row| {
            offered.contains(&(
                row.name.as_str(),
                row.extension.as_str(),
                row.poster.as_str(),
            ))
        })
    };
    for row in ranked.ranking.dropped {
        if row.candidate.archive.as_ref().is_some_and(touched) {
            for reason in row.reasons {
                *drops.entry(reason).or_insert(0) += 1;
            }
        }
    }
    for row in ranked.ranking.candidates {
        if !row.candidate.archive.as_ref().is_some_and(touched) {
            continue;
        }
        let hash = &row.candidate.row.hash;
        if step.best.is_none() {
            step.best = Some(crate::agent::brief(&row));
        }
        step.kept += 1;
        step.meets_bar |= !ranked.unchecked.contains(hash)
            && grade(&row.candidate, &facts.prefs, runtime).meets(facts.bar);
        facts.remember_names(std::slice::from_ref(&row));
        dug.rows.push(row);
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
            (
                Provenance::Archive {
                    queries: vec![("a".to_owned(), false)],
                },
                "archive",
            ),
        ];
        for (how, kind) in all {
            assert_eq!(how.query(), "a");
            assert_eq!(how.kind(), kind);
        }
    }
}
