//! The `get` use case: search, rank, choose, download.
//!
//! [`Usenaut::start_get`] parses the request, searches and ranks, and hands back a [`Session`]
//! holding the shortlist. [`Usenaut::act`] applies what the user chooses. Nothing downloads
//! until a `Pick`, unless the caller pre-authorised it and the user's preference says "auto"
//! (see [`Authorisation`]). Adapters render the session and read the choice; nothing here
//! prints or prompts.

mod archive;
mod choice;
mod desperate;
pub(crate) mod movie;
mod naming;
pub use desperate::{DesperateApproval, DesperatePlan, DesperateSeason, Floor, floor_counts};
mod season;
mod series;
pub use series::{SeasonRow, SeriesSession};
mod sisters;
mod tv;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use crate::config::{BehaviourConfig, Config};
use crate::download::{
    CancelHandle, DOWNLOAD_CHUNK_BYTES, FetchRequest, FetchedFile, ProgressEvent, ProgressSink,
    SegmentOptions, SegmentedTransport, Transport,
};
use crate::easynews::{
    Clock, FileType, HttpsSearch, Row, SearchBackend, SearchPage, SearchQuery, SystemClock,
    download_url, search_all,
};
use crate::error::{Error, Result};
use crate::history::{
    self, ChoiceRecord, DownloadRecord, History, MediaKind, PickedBy, PreviousDownload, ShownRow,
};
use crate::ladder::{self, Case, Climb, LLM_OFFLINE, Provenance, RowSource, Step, StepReport};
use crate::learn;
use crate::llm::{Advice, AdviceSource, LlmClient, RulesOnlyReason, Tripping, advise};
use crate::metadata::tmdb::{Tmdb, TmdbSetup};
use crate::metadata::tvmaze::Tvmaze;
use crate::metadata::{
    FilmFacts, METADATA_UNAVAILABLE_BANNER, MetadataProvider, Providers, SystemCalendar,
    normalise_title,
};
use crate::paths::expand_tilde;
use crate::prefs::{Bar, VideoPrefs, Weights};
use crate::rank::{
    BarReport, Grade, Ranking, Scored, apply_advice, bar_report, effective_bar, grade, near_ties,
    rank_archive_rows,
};
use crate::request::{
    ParsedRequest, Request, RequestKind, parse_request_llm, refine_overrides, search_text,
};
use crate::secrets::{EasynewsCredentials, Secret, Secrets};

pub use choice::{Action, State};
pub(crate) use season::already_have;
pub use season::{
    EpisodeOutcome, PlanAdvice, PlannedEpisode, SeasonPlan, SeasonReport, SeasonSession,
    advised_plans, close_plans, plan_season, plan_season_with,
};
pub use sisters::{SisterKey, sister_key, sister_key_with};

/// What `start_get` found: one movie or episode to choose among, or a season to plan.
pub enum Started {
    Stopped,
    /// Boxed, both: either is far larger than a pointer.
    Single(Box<Session>),
    Season(Box<SeasonSession>),
    Series(Box<SeriesSession>),
}

impl Started {
    /// The session of a movie or an episode; a season is `Error::Unsupported`.
    pub fn into_session(self) -> Result<Session> {
        match self {
            Started::Stopped => Err(Error::Unsupported {
                what: "stopped: nothing searched".into(),
            }),
            Started::Single(session) => Ok(*session),
            Started::Series(_) => Err(Error::Unsupported {
                what: "expected a movie or an episode, found a series".to_owned(),
            }),
            Started::Season(_) => Err(Error::Unsupported {
                what: "expected a movie or an episode, found a season".to_owned(),
            }),
        }
    }

    /// The session of a season; anything else is `Error::Unsupported`.
    pub fn into_season(self) -> Result<SeasonSession> {
        match self {
            Started::Stopped => Err(Error::Unsupported {
                what: "stopped: nothing searched".into(),
            }),
            Started::Season(session) => Ok(*session),
            Started::Series(_) => Err(Error::Unsupported {
                what: "expected a season, found a series".to_owned(),
            }),
            Started::Single(_) => Err(Error::Unsupported {
                what: "expected a season, found a movie or an episode".to_owned(),
            }),
        }
    }
}

/// What the note starts with when `--yes` is not taken.
const YES_IGNORED: &str = "--yes ignored";

/// TMDB named the film but its details could not be read: the climb's variants then come from
/// the film's own title alone, without its alternative titles.
pub const FILM_FACTS_UNAVAILABLE_BANNER: &str = "metadata unavailable: TMDB's alternative titles could not be read, variants use the film's title only";

/// Told when a set moves to a new stage (`volume 2 of 5`, `unpacking`).
pub type AgentSink = Arc<dyn Fn(crate::agent::Event) + Send + Sync>;
pub type NoteSink = Arc<dyn Fn(String) + Send + Sync>;

/// Result pages a search reads at most.
const SEARCH_PAGES: u32 = 3;

/// What the use case talks to; tests pass fakes.
pub struct Deps {
    pub search: Arc<dyn SearchBackend>,
    pub transport: Arc<dyn Transport>,
    /// Times the progress rate (and, for the real search, its throttle).
    pub clock: Arc<dyn Clock>,
    /// What a leading `~` in a downloads directory means.
    pub home: PathBuf,
    /// The LLM adviser; `None` means it is off (`--no-llm`), and nothing is said about it.
    pub llm: Option<Arc<dyn LlmClient>>,
    /// Show names and episode lists.
    pub metadata: Arc<dyn MetadataProvider>,
}

/// What one run may change about how downloads happen.
#[derive(Clone, Default)]
pub struct DownloadOverrides {
    /// Replaces `downloads.bandwidth_limit` when set.
    pub bytes_per_sec: Option<u64>,
    pub cancel: CancelHandle,
}

impl Deps {
    /// The real thing: HTTPS search and download against `config.easynews.base_url`.
    pub fn production(
        config: &Config,
        credentials: &EasynewsCredentials,
        tmdb_api_key: Option<Secret>,
        home: PathBuf,
        overrides: DownloadOverrides,
        llm: Option<Arc<dyn LlmClient>>,
    ) -> Result<Deps> {
        let clock = Arc::new(SystemClock::new());
        // Without a key there is no TMDB: a movie then keeps the request's own words, under a
        // `metadata unavailable` banner. Only a bad base URL is an error.
        let tmdb = match Tmdb::new(
            &config.metadata.tmdb_base_url,
            tmdb_api_key,
            Arc::new(crate::metadata::SystemCalendar),
        ) {
            Ok(tmdb) => Some(tmdb),
            Err(TmdbSetup::NotConfigured) => None,
            Err(TmdbSetup::Client(e)) => return Err(e),
        };
        let options = SegmentOptions {
            segments: config.downloads.segments,
            chunk_bytes: DOWNLOAD_CHUNK_BYTES,
            bytes_per_sec: match overrides.bytes_per_sec {
                Some(rate) => Some(rate),
                None => config.downloads.bandwidth_limit_bytes_per_sec()?,
            },
            cancel: overrides.cancel,
        };
        Ok(Deps {
            search: Arc::new(HttpsSearch::with_clock(
                &config.easynews.base_url,
                credentials,
                clock.clone(),
            )?),
            transport: Arc::new(SegmentedTransport::for_base_url(
                &config.easynews.base_url,
                options,
                clock.clone(),
            )?),
            clock,
            home,
            llm,
            metadata: Arc::new(Providers::new(
                Tvmaze::new(&config.metadata.tvmaze_base_url, Arc::new(SystemCalendar))?,
                tmdb,
            )),
        })
    }
}

/// Who said "go". There is no default: every caller must choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authorisation {
    /// Nothing downloads until the user picks.
    Asked,
    /// The user has already said go (`--yes`); the "auto" preference may then act on it.
    PreAuthorised,
}

/// The whole ranking for a movie or episode.
pub struct Listing<'a> {
    pub ranking: &'a Ranking,
    /// One grade for each candidate in the full ranking, in the same order.
    pub grades: &'a [Grade],
    pub page: (u32, u32),
    pub climb: Option<&'a Climb>,
    pub film_runtime: Option<u32>,
    agent_provenance: &'a std::collections::HashMap<String, Provenance>,
    /// Banners raised while reading the request.
    pub lead: &'a [String],
    /// Request notes and lookup notices, printed before the step lines.
    pub before_steps: &'a [String],
    /// The first LLM failure after parsing, if there was one.
    pub after_steps: Option<&'a str>,
    /// Every search came back empty.
    pub nothing_found: bool,
}

impl<'a> Listing<'a> {
    /// The first search that found a release in the listing.
    pub fn provenance(&self, hash: &str) -> Option<&'a Provenance> {
        self.agent_provenance
            .get(hash)
            .or_else(|| self.climb?.provenance.get(hash))
    }
}

/// One `get` in progress.
pub struct Session {
    pub agent_steps: Vec<crate::agent::StepRecord>,
    pub agent_banner: Option<String>,
    /// The page on show, at most `behaviour.max_choices` long.
    pub shortlist: Vec<Scored>,
    /// `Some(0)` when the first page's #1 is a clear winner.
    pub preselected: Option<usize>,
    /// Notices to show before the shortlist.
    pub banners: Vec<String>,
    reading_reason: Option<String>,
    lead: Vec<String>,
    listing_before_steps: Vec<String>,
    listing_after_steps: Option<String>,
    /// What the LLM advised about the near-ties, when there were near-ties to advise on.
    pub advice: Option<Advice>,
    /// The clause of the request the rules could not read and left out of the search; the
    /// words that made the LLM necessary when there was no clause.
    pub ignored_clause: Option<String>,
    pub state: State,
    /// The last `Explain`: a breakdown, then the nearest dropped rows.
    pub explanation: Option<Vec<String>>,
    /// An earlier download of the same movie, from history.
    pub previous: Option<PreviousDownload>,
    /// Why history could not be read or written, when it could not.
    pub history_warning: Option<String>,
    /// The user said yes to fetching again what history says was already downloaded.
    confirmed: bool,
    /// The session's LLM, behind its own `Tripping`: one failure ends its use for the session.
    llm: Option<Arc<dyn LlmClient>>,
    /// Has the one banner about a failed LLM call been added?
    llm_failure_noted: bool,
    /// An LLM suggestion stands in for the title the user typed.
    title_swapped: bool,
    search: Found,
}

/// What the search found, kept to page through and to download from.
struct Found {
    agent_sources: std::collections::HashMap<String, crate::ladder::RowSource>,
    agent_provenance: std::collections::HashMap<String, Provenance>,
    request: Request,
    /// What the user typed; history keeps it.
    text: String,
    /// What Easynews is sent, now and when a sig has gone stale.
    query: String,
    /// The hash of the row `Explain` last described.
    explained: Option<String>,
    /// What the files are saved and recorded under: the title-cased request for a movie, the
    /// show's own name for an episode.
    title: String,
    year: Option<u16>,
    /// The episode asked for, when this is a TV get.
    tv: Option<tv::TvEpisode>,
    /// The first search's page, which a row with no source of its own is fetched from.
    page: Arc<SearchPage>,
    result_page: (u32, u32),
    direct_rows: Vec<Row>,
    /// What the title ladder found, for a movie `get`; every row is fetched from the search that
    /// found it.
    climb: Option<Climb>,
    ranking: Ranking,
    nothing_found: bool,
    offset: usize,
    /// Who said "go" for this get; history records it. `Asked` after a title swap, whatever
    /// the caller said.
    auth: Authorisation,
    /// The film TMDB resolved a movie request to; its runtime is checked on every ranking.
    movie: Option<movie::MovieFound>,
    /// The grade of every ranked candidate, parallel to `ranking.candidates`.
    grades: Vec<Grade>,
    /// What the whole ranking says about the quality bar.
    report: BarReport,
}

impl Found {
    /// The search `hash`'s row came from: its own when the ladder ran, else the only one.
    fn source_of(&self, hash: &str, file_type: FileType) -> RowSource {
        self.agent_sources
            .get(hash)
            .cloned()
            .or_else(|| {
                self.climb
                    .as_ref()
                    .and_then(|c| c.sources.get(hash).cloned())
            })
            .unwrap_or_else(|| RowSource {
                scene_episode: false,
                query: self.query.clone(),
                file_type,
                page: self.page.clone(),
            })
    }

    /// Does the best pick meet the bar the whole ranking is reported against?
    fn top_meets_bar(&self) -> bool {
        self.grades
            .first()
            .is_some_and(|g| g.meets(self.report.bar))
    }

    /// What kind of thing this is in history: its kind, season and episode.
    fn media(&self) -> (MediaKind, Option<u32>, Option<u32>) {
        match &self.tv {
            Some(tv) => (MediaKind::Tv, Some(tv.season), Some(tv.episode)),
            None => (MediaKind::Movie, None, None),
        }
    }
}

impl Session {
    pub fn reading_reason(&self) -> Option<&str> {
        self.reading_reason.as_deref()
    }

    /// The full ranking, its source and the notices in listing order.
    pub fn listing(&self) -> Listing<'_> {
        Listing {
            ranking: &self.search.ranking,
            grades: &self.search.grades,
            page: self.search.result_page,
            agent_provenance: &self.search.agent_provenance,
            climb: self.search.climb.as_ref(),
            film_runtime: self.search.movie.as_ref().and_then(|m| m.runtime_mins),
            lead: &self.lead,
            before_steps: &self.listing_before_steps,
            after_steps: self.listing_after_steps.as_deref(),
            nothing_found: self.search.nothing_found,
        }
    }

    /// Did the title change because TMDB did not know the typed one? Then nothing downloads
    /// without a pick, whatever `--yes` and the user's preference say.
    pub fn title_swapped(&self) -> bool {
        self.title_swapped
    }

    /// The grades of the page on show, parallel to `shortlist`.
    pub fn grades(&self) -> Vec<Grade> {
        let found = &self.search;
        found
            .grades
            .iter()
            .skip(found.offset)
            .take(self.shortlist.len())
            .copied()
            .collect()
    }

    /// Does a banner say why `--yes` was not taken (a changed title, a pick below the bar)?
    pub fn yes_explained(&self) -> bool {
        self.title_swapped || self.banners.iter().any(|b| b.starts_with(YES_IGNORED))
    }

    /// What each step of the title ladder found, in the order the steps ran.
    pub fn steps(&self) -> &[StepReport] {
        self.search.climb.as_ref().map_or(&[], |c| &c.steps)
    }

    /// Was row `index` of the page on show found only by an LLM phrase, with no runtime of
    /// its own to check the film's against?
    pub fn unchecked(&self, index: usize) -> bool {
        self.shortlist
            .get(index)
            .zip(self.search.climb.as_ref())
            .is_some_and(|(s, c)| c.unchecked.contains(&s.candidate.row.hash))
    }

    /// What found row `index` of the page on show, when the ladder ran.
    pub fn provenance(&self, index: usize) -> Option<&Provenance> {
        let hash = &self.shortlist.get(index)?.candidate.row.hash;
        self.listing().provenance(hash)
    }

    /// Every row the hard filter dropped from the whole ranking, in the ranking's order.
    pub fn dropped(&self) -> &[crate::rank::Dropped] {
        &self.search.ranking.dropped
    }

    /// Each reason a row was dropped for, with how many dropped rows carry it, most common
    /// first and alphabetical among equals. A row with two reasons counts under both.
    pub fn dropped_reasons(&self) -> Vec<(String, usize)> {
        let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
        for reason in self.dropped().iter().flat_map(|d| &d.reasons) {
            *counts.entry(reason.as_str()).or_default() += 1;
        }
        let mut counts: Vec<(String, usize)> = counts
            .into_iter()
            .map(|(reason, n)| (reason.to_owned(), n))
            .collect();
        // BTreeMap order is by reason, and the sort is stable: equal counts stay alphabetical.
        counts.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
        counts
    }

    /// What the whole ranking says about the bar.
    pub fn bar_report(&self) -> &BarReport {
        &self.search.report
    }

    /// The request as parsed, with every `Refine` merged in.
    pub fn request(&self) -> &Request {
        &self.search.request
    }

    /// The LLM's one-line reason for row `index` of the page on show, when it advised that row.
    pub fn reason(&self, index: usize) -> Option<&str> {
        let rank = self.search.offset.checked_add(index)?;
        self.advice.as_ref()?.reason_for(rank)
    }

    /// The LLM's reason for suspecting row `index` of the page on show, when it did.
    pub fn suspicious(&self, index: usize) -> Option<&str> {
        let rank = self.search.offset.checked_add(index)?;
        self.advice.as_ref()?.suspicious_for(rank)
    }

    /// Say once that the LLM failed, worded by that first failure, ahead of the other
    /// banners. `Disabled` is the user's choice and says nothing.
    fn note_llm_failure(&mut self, reason: RulesOnlyReason, ignored: Option<&str>) {
        if self.llm_failure_noted || self.agent_banner.as_deref() == Some(crate::agent::UNAVAILABLE)
        {
            return;
        }
        if let Some(line) = reason.banner(ignored) {
            self.llm_failure_noted = true;
            self.listing_after_steps = Some(line.clone());
            self.banners.insert(0, line);
        }
    }

    /// Add `line` to the banners unless it is already there.
    fn note(&mut self, line: String) {
        if !self.banners.contains(&line) {
            self.banners.push(line);
        }
    }

    /// Note a failed piece of advice, if it was one.
    fn note_advice(&mut self) {
        if let Some(Advice {
            source: AdviceSource::RulesOnly(reason),
            ..
        }) = self.advice
        {
            self.note_llm_failure(reason, None);
        }
    }

    /// Put the page starting at `offset` on show.
    fn show(&mut self, offset: usize, size: usize) {
        let all = &self.search.ranking.candidates;
        self.search.offset = offset;
        self.shortlist = all.iter().skip(offset).take(size).cloned().collect();
    }
}

/// The use case.
pub struct Usenaut {
    questions: Arc<dyn crate::agent::Questions>,
    agent_sink: Option<AgentSink>,
    config: Config,
    secrets: Secrets,
    prefs: VideoPrefs,
    deps: Deps,
    history: Option<History>,
    series_history_dir: Option<PathBuf>,
    /// `--bar`: wins over the request's own words and the prefs.
    bar: Option<Bar>,
    /// What is searched for and fetched: video files, or RAR sets to unpack.
    file_type: FileType,
    /// Told the stages of a set being fetched.
    notes: Option<NoteSink>,
    /// Told each step of the title ladder as it is reported, worded as `StepReport::line`.
    step_notes: Option<NoteSink>,
    /// The furthest step of the ladder a movie `get` climbs.
    max_step: Step,
    pages: u32,
}

/// Ask the LLM to order the near-ties of `ranking` (at most a page of them), and apply what it
/// says. Fewer than two near-ties is no question and no advice. The LLM never adds, removes or
/// re-scores a row. Both `get` and `search` rank through here.
pub async fn advised(
    llm: Option<&dyn LlmClient>,
    ranking: Ranking,
    behaviour: &BehaviourConfig,
    weights: &Weights,
) -> (Ranking, Option<Advice>) {
    let near = near_ties(
        &ranking,
        behaviour.clear_winner_margin,
        behaviour.max_choices.max(1),
    );
    if near.len() < 2 {
        return (ranking, None);
    }
    let advice = advise(llm, &near).await;
    let (ranking, advice) = apply_advice(ranking, &advice, weights.suspicious);
    (ranking, Some(advice))
}

impl Usenaut {
    /// Result pages a film or single-episode search reads at most.
    pub fn with_agent_events(mut self, sink: AgentSink) -> Self {
        self.agent_sink = Some(sink);
        self
    }

    async fn dig_searches(
        &self,
        llm: Option<&dyn LlmClient>,
        facts: crate::agent::Facts,
        rules: crate::agent::RulesOutcome,
        auth: Authorisation,
    ) -> Option<crate::agent::Dug> {
        use crate::agent::{DigDeps, DigEnd, Event};
        let cap = self.config.behaviour.max_agent_steps;
        if cap == 0 || self.max_step == Step::Title || rules.has_met == Some(true) {
            return None;
        }
        let sink = self.agent_sink.as_deref();
        let header = facts.typed.clone();
        if llm.is_some()
            && let Some(send) = sink
        {
            send(Event::Begin {
                header,
                rules: rules
                    .steps
                    .iter()
                    .map(crate::agent::StepRecord::rule_line)
                    .collect(),
                cap,
            });
        }
        let deps = DigDeps {
            search: &*self.deps.search,
            llm,
            metadata: &*self.deps.metadata,
            history: self.history.as_ref(),
            prefs: &self.prefs,
            behaviour: &self.config.behaviour,
        };
        let dug = crate::agent::dig(
            &deps,
            facts,
            rules,
            cap,
            self.questions_for(auth),
            &mut |step| {
                if let Some(send) = sink {
                    send(Event::Step(Box::new(step.clone())));
                }
            },
        )
        .await;
        if llm.is_some()
            && let Some(send) = sink
        {
            send(Event::End);
        }
        (dug.end != DigEnd::MetBar || !dug.steps.is_empty()).then_some(dug)
    }

    fn questions_for(&self, auth: Authorisation) -> &dyn crate::agent::Questions {
        match auth {
            Authorisation::Asked => self.questions.as_ref(),
            Authorisation::PreAuthorised => &crate::agent::Nobody,
        }
    }

    pub fn with_questions(mut self, questions: Arc<dyn crate::agent::Questions>) -> Self {
        self.questions = questions;
        self
    }

    pub fn with_pages(self, pages: u32) -> Usenaut {
        Usenaut {
            pages: pages.max(1),
            ..self
        }
    }

    pub fn new(config: Config, secrets: Secrets, prefs: VideoPrefs, deps: Deps) -> Usenaut {
        Usenaut {
            agent_sink: None,
            questions: Arc::new(crate::agent::Nobody),
            config,
            secrets,
            prefs,
            deps,
            history: None,
            series_history_dir: None,
            bar: None,
            file_type: FileType::Video,
            notes: None,
            step_notes: None,
            max_step: Step::Archives,
            pages: SEARCH_PAGES,
        }
    }

    /// Attach a history store: gets then warn before fetching something already downloaded,
    /// and record every finished pick. Without one, nothing is looked up or recorded.
    pub fn with_history(self, history: History) -> Usenaut {
        Usenaut {
            history: Some(history),
            ..self
        }
    }

    /// Allow series listings to read an existing history database.
    pub fn with_series_history_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.series_history_dir = dir;
        self
    }

    /// Search for and fetch this kind of file; `Video` (the default) is a movie or episode as
    /// a video file, `Archive` a movie as a RAR set that is downloaded and unpacked.
    pub fn with_file_type(self, file_type: FileType) -> Usenaut {
        Usenaut { file_type, ..self }
    }

    /// Tell `notes` the stages of a RAR set being fetched.
    pub fn with_notes(self, notes: NoteSink) -> Usenaut {
        Usenaut {
            notes: Some(notes),
            ..self
        }
    }

    /// Climb the title ladder no further than `step`; the default is the whole ladder.
    pub fn with_max_step(self, step: Step) -> Usenaut {
        Usenaut {
            max_step: step,
            ..self
        }
    }

    /// Tell `notes` each step of the title ladder as it is reported, as its line reads.
    pub fn with_step_notes(self, notes: NoteSink) -> Usenaut {
        Usenaut {
            step_notes: Some(notes),
            ..self
        }
    }

    /// Report against `bar` instead of the request's own or the prefs' default.
    pub fn with_bar(self, bar: Option<Bar>) -> Usenaut {
        Usenaut { bar, ..self }
    }

    /// The grade of every ranked candidate, and the report against the effective bar. A movie
    /// is measured against TMDB's runtime and an episode against its own, for a row that
    /// carries none.
    fn assess(
        &self,
        ranking: &Ranking,
        request: &Request,
        tv: Option<&tv::TvEpisode>,
        movie: Option<&movie::MovieFound>,
    ) -> (Vec<Grade>, BarReport) {
        let runtime = match tv {
            Some(episode) => episode.runtime_mins,
            None => movie.and_then(|m| m.runtime_mins),
        };
        let grades = ranking
            .candidates
            .iter()
            .map(|s| grade(&s.candidate, &self.prefs, runtime))
            .collect();
        let bar = effective_bar(self.bar, request, &self.prefs);
        (grades, bar_report(ranking, bar, &self.prefs, runtime))
    }

    /// Search for `text` and rank what comes back. A movie or one TV episode gives a
    /// [`Session`]; a season gives a [`SeasonSession`] of plans, which is never fetched at
    /// once whoever pre-authorised it (see [`SeasonSession::pick`]). A range of episodes is
    /// `Error::Unsupported`, before any request.
    ///
    /// An episode is checked against metadata first, and nothing is searched when it fails:
    /// `NoSuchSeason`, `NoSuchEpisode` or `NotAiredYet`. When metadata cannot answer, the
    /// request's own title is used, the checks are skipped, and a banner says so.
    ///
    /// With `auth == PreAuthorised`, `on_clear_winner = "auto"` and a clear #1, the winner is
    /// fetched at once (and a failure of that fetch is the error). In every other case the
    /// session waits in `Choosing`. So does a session whose movie history says was already
    /// downloaded: `Session::previous` is set, and no pick fetches until
    /// [`Action::ConfirmRedownload`].
    pub async fn start_get(
        &self,
        text: &str,
        auth: Authorisation,
        progress: ProgressSink,
    ) -> Result<Started> {
        let llm = self.session_llm();
        let parsed = parse_request_llm(text, llm.as_deref()).await;
        let (classified, mut movies) =
            crate::resolve::with_lookup(&parsed.request, &*self.deps.metadata).await;
        let crate::resolve::Settled::Read(classified) = crate::resolve::settle_title(
            text,
            classified,
            &*self.deps.metadata,
            self.questions_for(auth),
        )
        .await
        else {
            return Ok(Started::Stopped);
        };
        let film_hits = movies
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .cloned()
            .unwrap_or_default();
        use crate::resolve::Reading;
        let selected_show = match classified.reading.clone() {
            Reading::Show { show } => Some(show),
            Reading::Film { film } | Reading::Ambiguous { film, .. } => {
                movies = Ok(Some(vec![film]));
                None
            }
            Reading::AsTyped { .. } | Reading::Typed => None,
        };
        let request = &parsed.request;
        if self.file_type == FileType::Archive
            && (request.kind != RequestKind::Movie || selected_show.is_some())
        {
            return Err(Error::Unsupported {
                what: "--type archive is for movies only".to_owned(),
            });
        }
        if let Some(show) = selected_show {
            return self
                .series_with_request(show, classified.reason, text.to_owned(), parsed, llm)
                .await
                .map(|series| Started::Series(Box::new(series)));
        }
        match (request.kind, request.season, request.episodes.as_slice()) {
            (RequestKind::Season, Some(_), []) => {
                self.start_season(text, auth, parsed, llm, None, classified)
                    .await
            }
            (RequestKind::Movie, ..) | (RequestKind::Episode, Some(_), [_]) => {
                self.start_single(
                    text,
                    auth,
                    progress,
                    llm,
                    parsed,
                    (movies, film_hits, classified),
                )
                .await
            }
            _ => Err(Error::Unsupported {
                what: "TV episode ranges are not supported yet".to_owned(),
            }),
        }
    }

    async fn start_single(
        &self,
        text: &str,
        auth: Authorisation,
        progress: ProgressSink,
        llm: Option<Arc<dyn LlmClient>>,
        parsed: ParsedRequest,
        movie_lookup: (
            crate::resolve::Movies,
            Vec<crate::metadata::MovieMatch>,
            crate::resolve::Resolved,
        ),
    ) -> Result<Started> {
        let (movies, film_hits, reading) = movie_lookup;
        let request = parsed.request.clone();
        let episode = match (request.kind, request.season, request.episodes.as_slice()) {
            (RequestKind::Episode, Some(season), [number]) => Some((season, *number)),
            _ => None,
        };
        // The show is resolved, and the episode checked, before anything is searched.
        let resolved = match episode {
            Some((season, number)) => {
                Some(tv::resolve(&*self.deps.metadata, &request, season, number).await?)
            }
            None => None,
        };
        // A movie is named by TMDB before anything is searched.
        let looked_up = match request.kind {
            RequestKind::Movie => {
                movie::resolve_with_lookup(
                    &*self.deps.metadata,
                    llm.as_deref(),
                    &request,
                    text,
                    movies,
                )
                .await
            }
            _ => movie::Resolution::default(),
        };
        // A swapped title is never fetched without a pick: it is as if nobody said "go".
        let swapped = looked_up.swapped;
        let asked_for = auth;
        let auth = if swapped { Authorisation::Asked } else { auth };
        let ladder = request.kind == RequestKind::Movie && self.file_type == FileType::Video;
        let mut looked_up = looked_up;
        // A movie climbs the title ladder; anything else is searched once. Easynews is sent the
        // title words, never a clause of limits: TMDB's spelling of them when it named the film.
        let query = looked_up
            .found
            .as_ref()
            .map(|f| normalise_title(&f.title, false))
            .filter(|q| !q.is_empty())
            .unwrap_or_else(|| search_text(&request));
        let tv = resolved.as_ref().map(|r| r.episode.clone());
        let mut facts_failed = false;
        let mut film_facts = None;
        let mut tv_pages = Vec::new();
        let (page, mut climb, mut ranking) = if ladder {
            let (facts, failed) = self.film_facts(looked_up.found.as_mut()).await;
            facts_failed = failed;
            let canonical = canonical_request(&request, looked_up.found.as_ref());
            let climb = self
                .climb(&canonical, facts.as_ref(), llm.as_deref())
                .await?;
            let first = climb
                .first
                .as_ref()
                .map(|f| f.page.clone())
                .ok_or_else(|| Error::Unsupported {
                    what: "the title ladder made no search".to_owned(),
                })?;
            let ranking = climb.ranking.clone();
            film_facts = facts;
            (first, Some(climb), ranking)
        } else {
            let search_query = SearchQuery::new(query.clone(), self.file_type);
            let page = if resolved
                .as_ref()
                .is_some_and(|resolved| resolved.show.is_some())
            {
                let (pages, _) =
                    crate::easynews::search_window(&*self.deps.search, &search_query, self.pages)
                        .await?;
                if let Some(season) = request.season {
                    let only = request.episodes.first().copied();
                    tv_pages = pages
                        .iter()
                        .map(|page| crate::agent::TvSearchPage {
                            season,
                            only,
                            source: RowSource {
                                scene_episode: search_query.scene_episode,
                                query: query.clone(),
                                file_type: self.file_type,
                                page: Arc::new(page.clone()),
                            },
                        })
                        .collect();
                }
                crate::easynews::merge_pages(pages)
            } else {
                search_all(&*self.deps.search, &search_query, self.pages).await?
            };
            let page = Arc::new(page);
            let ranking =
                self.rank_found(&page.rows, &request, tv.as_ref(), looked_up.found.as_ref());
            (page, None, ranking)
        };
        let (original_grades, report) =
            self.assess(&ranking, &request, tv.as_ref(), looked_up.found.as_ref());
        let has_met = original_grades.iter().any(|grade| grade.meets(report.bar));
        let mut agent_sources = std::collections::HashMap::new();
        let mut agent_provenance = std::collections::HashMap::new();
        let mut agent_steps = Vec::new();
        let mut agent_banner = None;
        let mut direct_rows = if climb.is_none() {
            page.rows.clone()
        } else {
            Vec::new()
        };
        let mut result_page = (page.page, page.num_pages);
        if !has_met
            && self.file_type == FileType::Video
            && self.max_step != Step::Title
            && self.config.behaviour.max_agent_steps != 0
        {
            let mut facts =
                crate::agent::Facts::new(text, reading.clone(), report.bar, self.prefs.clone());
            let canonical = canonical_request(&request, looked_up.found.as_ref());
            facts.request = Some(canonical.clone());
            facts.films = film_hits;
            facts.film = film_facts;
            facts.runtime_mins = tv
                .as_ref()
                .and_then(|t| t.runtime_mins)
                .or_else(|| looked_up.found.as_ref().and_then(|f| f.runtime_mins));
            facts.pages = self.pages;
            facts.show = resolved.as_ref().and_then(|r| r.show.clone());
            facts.tv_pages = tv_pages;
            facts.remember_names(&ranking.candidates);
            if let Some(result) = &climb {
                result.remember_posters(&mut facts);
                facts.archive_pool = Some(result.pool.clone());
            } else {
                facts.remember_posters(&page.rows);
            }
            if let Some(history) = &self.history {
                let (kind, title, year, season, episode) = match &resolved {
                    Some(r) => (
                        MediaKind::Tv,
                        r.title.as_str(),
                        r.year,
                        Some(r.episode.season),
                        Some(r.episode.episode),
                    ),
                    None => (
                        MediaKind::Movie,
                        canonical.title.as_str(),
                        canonical.year.or_else(|| {
                            naming::common_year(
                                climb
                                    .as_ref()
                                    .map_or(page.rows.as_slice(), |c| c.video_rows()),
                                &canonical.title,
                            )
                        }),
                        None,
                        None,
                    ),
                };
                if history
                    .previous_download(kind, title, year, season, episode)
                    .is_ok_and(|previous| previous.is_some())
                {
                    facts.had.push(episode.unwrap_or(1));
                }
            }
            facts.seen_hashes = if let Some(result) = &climb {
                result.sources.keys().cloned().collect()
            } else {
                page.rows.iter().map(|r| r.hash.clone()).collect()
            };
            let rule_steps = if let Some(result) = &climb {
                result.rule_steps.clone()
            } else {
                facts.searched.push(query.clone());
                vec![crate::agent::initial_step(
                    &query,
                    FileType::Video,
                    page.rows.len(),
                    &ranking,
                    has_met,
                )]
            };
            let rules = crate::agent::RulesOutcome {
                rows: ranking.candidates.clone(),
                steps: rule_steps,
                has_met: Some(false),
            };
            let show = facts.show.clone();
            if let Some(dug) = self.dig_searches(llm.as_deref(), facts, rules, auth).await {
                if let crate::agent::DigEnd::Opened(outcome) = dug.end.clone()
                    && let Some(show) = show
                {
                    return self
                        .open_agent_outcome(outcome, dug, show, parsed, (text, reading.reason), llm)
                        .await;
                }
                agent_steps = dug.steps.clone();
                let prior_failure = looked_up.llm_failure.is_some()
                    || parsed
                        .degraded
                        .is_some_and(|r| r.banner(parsed.ignored_clause.as_deref()).is_some())
                    || climb.as_ref().is_some_and(|c| {
                        c.steps
                            .iter()
                            .any(|s| s.skipped.as_deref() == Some(LLM_OFFLINE))
                    });
                if dug.end != crate::agent::DigEnd::NoLlm || !prior_failure {
                    agent_banner = dug.end.banner(agent_steps.len());
                }
                agent_provenance = dug.provenance.clone();
                agent_sources = dug.sources.clone();
                if let Some(result) = &mut climb {
                    result.absorb_agent(
                        &dug,
                        &canonical,
                        looked_up.found.as_ref().and_then(|f| f.runtime_mins),
                        &self.prefs,
                        &self.config.behaviour,
                    );
                    ranking = result.ranking.clone();
                } else {
                    // The season view may retain a copy of a row also found by
                    // the episode's rules. Keep the rules' signing page here.
                    for row in &page.rows {
                        agent_sources.remove(&row.hash);
                        agent_provenance.remove(&row.hash);
                    }
                    for source in &dug.episode_pages {
                        if result_page == (0, 0) && source.page.page > 0 {
                            result_page = (source.page.page, source.page.num_pages);
                        }
                    }
                    direct_rows.extend(dug.episode_rows);
                    ranking = self.rank_found(
                        &direct_rows,
                        &request,
                        tv.as_ref(),
                        looked_up.found.as_ref(),
                    );
                }
            }
        }
        let (ranking, advice) = self.advise_ranking(llm.as_deref(), ranking).await;
        let (grades, report) =
            self.assess(&ranking, &request, tv.as_ref(), looked_up.found.as_ref());

        let nothing_found = match &climb {
            Some(c) => c.provenance.is_empty(),
            None => direct_rows.is_empty(),
        };
        let state = if nothing_found {
            State::Failed("no results".to_owned())
        } else if ranking.candidates.is_empty() {
            State::Failed("no candidates passed the filter".to_owned())
        } else {
            State::Choosing
        };
        let preselected = (ranking.clear_winner && !ranking.candidates.is_empty()).then_some(0);
        // `--yes` and "auto" take a clear winner, of any single pick, only when it meets the bar.
        let meets = grades.first().is_some_and(|g| g.meets(report.bar));
        let would_fetch = state == State::Choosing
            && choice::fetches_at_once(
                auth,
                self.config.behaviour.on_clear_winner,
                ranking.clear_winner,
            );
        let below_bar = would_fetch && !meets;
        let fetch_now = would_fetch && !below_bar;
        let rows_found: Vec<Row> = match &climb {
            Some(c) => c.video_rows().to_vec(),
            None => page.rows.clone(),
        };
        let lead: Vec<_> = parsed
            .degraded
            .and_then(|reason| reason.banner(parsed.ignored_clause.as_deref()))
            .into_iter()
            .collect();
        let llm_failure_noted = !lead.is_empty();
        if llm_failure_noted && agent_banner.as_deref() == Some(crate::agent::UNAVAILABLE) {
            agent_banner = None;
        }
        let mut listing_before_steps = parsed.notes.clone();
        if let Some(error) = looked_up.metadata_error {
            // A listing stays quiet when TMDB was never configured.
            if self.secrets.tmdb_api_key.is_some() {
                listing_before_steps.push(format!("metadata unavailable: {error}"));
            }
        } else {
            listing_before_steps.extend(looked_up.banners.iter().cloned());
        }
        if facts_failed {
            listing_before_steps.push(FILM_FACTS_UNAVAILABLE_BANNER.to_owned());
        }
        let mut session = Session {
            reading_reason: Some(reading.reason.clone()),
            agent_steps,
            agent_banner,
            shortlist: Vec::new(),
            preselected,
            banners: Vec::new(),
            lead,
            listing_before_steps,
            listing_after_steps: None,
            advice,
            ignored_clause: parsed.ignored_clause.clone(),
            state,
            explanation: None,
            previous: None,
            history_warning: None,
            confirmed: false,
            llm,
            llm_failure_noted,
            title_swapped: swapped,
            search: Found {
                agent_sources,
                agent_provenance,
                request: request.clone(),
                text: text.to_owned(),
                query,
                explained: None,
                title: match (&resolved, &looked_up.found) {
                    (Some(r), _) => r.title.clone(),
                    (None, Some(film)) => film.title.clone(),
                    (None, None) => naming::title_case(&request.title),
                },
                year: match (&resolved, &looked_up.found) {
                    (Some(r), _) => r.year,
                    (None, Some(film)) if film.year.is_some() => film.year,
                    // TMDB gave no date: the rows agree on one, read under the film's title,
                    // which after a swap is not the one typed.
                    (None, found) => request.year.or_else(|| {
                        let title = found.as_ref().map_or(&request.title, |f| &f.title);
                        naming::common_year(&rows_found, title)
                    }),
                },
                tv,
                page,
                result_page,
                direct_rows,
                climb,
                ranking,
                nothing_found,
                offset: 0,
                auth,
                movie: looked_up.found,
                grades,
                report,
            },
        };
        session.show(0, self.page_size());
        if let Some(reason) = looked_up.llm_failure {
            session.note_llm_failure(reason, None);
        }
        session.note_advice();
        for note in parsed.notes {
            session.note(note);
        }
        for line in looked_up.banners {
            session.note(line);
        }
        if facts_failed {
            session.note(FILM_FACTS_UNAVAILABLE_BANNER.to_owned());
        }
        if session
            .steps()
            .iter()
            .any(|s| s.skipped.as_deref() == Some(LLM_OFFLINE))
        {
            session.note_llm_failure(RulesOnlyReason::Unreachable, None);
        }
        if swapped && asked_for == Authorisation::PreAuthorised {
            session.note(format!(
                "{YES_IGNORED}: the title was changed, confirm the pick"
            ));
        }

        if let Some(r) = resolved.filter(|r| r.degraded) {
            session.note(METADATA_UNAVAILABLE_BANNER.to_owned());
            session
                .listing_before_steps
                .push(METADATA_UNAVAILABLE_BANNER.to_owned());
            if let Some(why) = r.reason {
                let line = format!("TVmaze: {why}");
                session.note(line.clone());
                session.listing_before_steps.push(line);
            }
        }
        if session.state == State::Choosing {
            self.look_up_previous(&mut session);
        }
        // Whether or not an earlier download also asks first, a pick below the bar says so.
        if below_bar {
            session.note(format!(
                "{YES_IGNORED}: the best pick is below your {} bar",
                session.search.report.bar
            ));
        }
        // An earlier download always asks first, whoever pre-authorised this one.
        if fetch_now && session.previous.is_none() {
            self.pick(&mut session, 0, PickedBy::Auto, progress).await?;
        }
        Ok(Started::Single(Box::new(session)))
    }

    /// Apply `action` to a session that is still `Choosing`; on any other state it does
    /// nothing. A fetch that fails leaves the session `Failed` and returns the error.
    pub async fn act(
        &self,
        session: &mut Session,
        action: Action,
        progress: ProgressSink,
    ) -> Result<()> {
        if session.state != State::Choosing {
            return Ok(());
        }
        match action {
            Action::Skip => session.state = State::Skipped,
            Action::More => {
                let found = &session.search;
                if let Some(next) = choice::next_offset(
                    found.offset,
                    self.page_size(),
                    found.ranking.candidates.len(),
                ) {
                    session.show(next, self.page_size());
                    session.preselected = None;
                }
            }
            Action::Explain(i) => {
                let scored = session
                    .shortlist
                    .get(i)
                    .ok_or(Error::NoSuchChoice { number: i + 1 })?;
                session.explanation =
                    Some(choice::explain(scored, &session.search.ranking.dropped));
                session.search.explained = Some(scored.candidate.row.hash.clone());
            }
            Action::Pick(i) => self.pick(session, i, PickedBy::Typed, progress).await?,
            Action::PickVia(i, by) => self.pick(session, i, by, progress).await?,
            Action::ConfirmRedownload => session.confirmed = true,
            Action::Refine(text) => self.refine(session, &text).await,
        }
        Ok(())
    }

    /// The session's LLM: the one in the deps behind a fresh `Tripping`, so a down LLM costs
    /// one failure for the whole session.
    fn session_llm(&self) -> Option<Arc<dyn LlmClient>> {
        let inner = self.deps.llm.clone()?;
        Some(Arc::new(Tripping::new(inner)))
    }

    /// Rank what a search found: video rows one by one, or archive rows as sets.
    fn rank_found(
        &self,
        rows: &[Row],
        request: &Request,
        tv: Option<&tv::TvEpisode>,
        movie: Option<&movie::MovieFound>,
    ) -> Ranking {
        if self.file_type != FileType::Archive {
            return tv::rank_rows(
                rows,
                request,
                tv,
                movie,
                &self.prefs,
                &self.config.behaviour,
            );
        }
        let request = canonical_request(request, movie);
        // No video rows are passed: the unpacked-by-Easynews check is not made here.
        rank_archive_rows(rows, &[], &request, &self.prefs, &self.config.behaviour)
    }

    /// What TMDB knows of the film `found` names, one question; the film's runtime then stands
    /// for the one the search said. When TMDB cannot say (or says nothing), the facts the search
    /// gave are all there is, and the flag says the lookup failed.
    async fn film_facts(&self, found: Option<&mut movie::MovieFound>) -> (Option<FilmFacts>, bool) {
        let Some(found) = found else {
            return (None, false);
        };
        let (asked, failed) = match self.deps.metadata.film_facts(found.tmdb_id).await {
            Ok(facts) => (facts, false),
            Err(_) => (None, true),
        };
        let facts = asked.unwrap_or_else(|| FilmFacts {
            tmdb_id: found.tmdb_id,
            title: found.title.clone(),
            year: found.year,
            runtime_mins: found.runtime_mins,
            imdb_id: None,
            original_title: found.title.clone(),
            original_language: String::new(),
            alternative_titles: Vec::new(),
            collection: Vec::new(),
        });
        found.runtime_mins = facts.runtime_mins.or(found.runtime_mins);
        (Some(facts), failed)
    }

    /// Climb the title ladder for `request`, telling the step sink each step as it is reported.
    async fn climb(
        &self,
        request: &Request,
        facts: Option<&FilmFacts>,
        llm: Option<&dyn LlmClient>,
    ) -> Result<Climb> {
        let case = Case {
            request,
            facts,
            prefs: &self.prefs,
            behaviour: &self.config.behaviour,
            bar: effective_bar(self.bar, request, &self.prefs),
            max_step: self.max_step,
        };
        let bar = case.bar;
        let mut progress = |report: &StepReport| {
            if let Some(sink) = &self.step_notes {
                sink(report.line(bar));
            }
        };
        ladder::climb_with(
            &*self.deps.search,
            llm,
            &case,
            self.pages,
            None,
            &mut progress,
        )
        .await
    }

    async fn advise_ranking(
        &self,
        llm: Option<&dyn LlmClient>,
        ranking: Ranking,
    ) -> (Ranking, Option<Advice>) {
        advised(llm, ranking, &self.config.behaviour, &self.prefs.weights).await
    }

    /// Re-rank the rows already found with `text`'s limits added, then re-advise.
    async fn refine(&self, session: &mut Session, text: &str) {
        let llm = session.llm.clone();
        let refinement = refine_overrides(text, llm.as_deref()).await;
        if let Some(reason) = refinement.degraded {
            session.note_llm_failure(reason, None);
        }
        for note in refinement.notes {
            session.note(note);
        }
        let found = &mut session.search;
        let before = found.request.overrides.clone();
        found.request.overrides = before.clone().merge(&refinement.overrides);
        let ranking = match &found.climb {
            Some(climb) => climb.rerank(
                &canonical_request(&found.request, found.movie.as_ref()),
                found.movie.as_ref().and_then(|m| m.runtime_mins),
                &self.prefs,
                &self.config.behaviour,
            ),
            None => self.rank_found(
                &found.direct_rows,
                &found.request,
                found.tv.as_ref(),
                found.movie.as_ref(),
            ),
        };
        if ranking.candidates.is_empty() {
            // A limit that leaves nothing is not applied: the list stays as it was.
            found.request.overrides = before;
            session.note(nothing_matched_note(text));
            return;
        }
        let (ranking, advice) = self.advise_ranking(llm.as_deref(), ranking).await;
        let found = &session.search;
        let (grades, report) = self.assess(
            &ranking,
            &found.request,
            found.tv.as_ref(),
            found.movie.as_ref(),
        );
        session.search.grades = grades;
        session.search.report = report;
        session.advice = advice;
        session.note_advice();
        session.preselected = ranking.clear_winner.then_some(0);
        session.search.ranking = ranking;
        session.show(0, self.page_size());
        // An explanation is made again from the new ranking, if its row is still on show.
        session.explanation = None;
        if let Some(hash) = session.search.explained.take()
            && let Some(at) = session
                .shortlist
                .iter()
                .position(|s| s.candidate.row.hash == hash)
        {
            session.explanation = Some(choice::explain(
                &session.shortlist[at],
                &session.search.ranking.dropped,
            ));
            session.search.explained = Some(hash);
        }
    }

    /// Would this session's first pick be fetched at once, were it not for an earlier download
    /// that needs confirming? The same rule `start_get` applies, for an adapter that makes
    /// the pick itself once the user has confirmed.
    pub fn would_fetch_at_once(&self, session: &Session) -> bool {
        let found = &session.search;
        choice::fetches_at_once(
            found.auth,
            self.config.behaviour.on_clear_winner,
            found.ranking.clear_winner,
        ) && found.top_meets_bar()
    }

    /// Look the movie or episode up in history, and note what was found (or why it could not be).
    fn look_up_previous(&self, session: &mut Session) {
        let Some(history) = &self.history else {
            return;
        };
        let found = &session.search;
        let (kind, season, episode) = found.media();
        match history.previous_download(kind, &found.title, found.year, season, episode) {
            Ok(previous) => session.previous = previous,
            Err(e) => session.history_warning = Some(e.to_string()),
        }
    }

    /// Fetch row `index` of the page on show and record it. While history says the movie was
    /// already downloaded and the user has not confirmed, nothing happens.
    async fn pick(
        &self,
        session: &mut Session,
        index: usize,
        by: PickedBy,
        progress: ProgressSink,
    ) -> Result<()> {
        if session.previous.is_some() && !session.confirmed {
            return Ok(());
        }
        let scored = session
            .shortlist
            .get(index)
            .ok_or(Error::NoSuchChoice { number: index + 1 })?
            .clone();
        match self.fetch(&session.search, &scored, progress).await {
            Ok(file) => {
                session.state = State::Done(file.path.clone());
                self.record(session, index, by, &scored, &file);
                Ok(())
            }
            Err(e) => {
                session.state = State::Failed(e.to_string());
                Err(e)
            }
        }
    }

    /// Write one choice and the download it led to. Only a finished file gets here. A
    /// failure is kept in `history_warning` (the latest one wins) and never fails the get.
    fn record(
        &self,
        session: &mut Session,
        index: usize,
        by: PickedBy,
        picked: &Scored,
        file: &FetchedFile,
    ) {
        let Some(history) = &self.history else {
            return;
        };
        let found = &session.search;
        let at = history::now_utc();
        let candidates = &found.ranking.candidates;
        // What the user has seen: every page up to and including the one on show.
        let seen = (found.offset + session.shortlist.len()).min(candidates.len());
        let shown: Vec<ShownRow> = candidates[..seen].iter().map(shown_row).collect();
        let picked_rank = found.offset + index;
        let choice = ChoiceRecord {
            at: at.clone(),
            request: found.text.clone(),
            shown,
            picked_rank,
            overrode: picked_rank != 0,
            top: candidates
                .first()
                .map_or_else(|| shown_row(picked), shown_row),
            margin: match candidates.as_slice() {
                [first, second, ..] => Some(first.score - second.score),
                _ => None,
            },
            clear_winner: found.ranking.clear_winner,
            on_clear_winner: self.config.behaviour.on_clear_winner,
            authorisation: found.auth,
            picked_by: by,
        };
        let choice_id = match history.record_choice(&choice) {
            Ok(id) => {
                if choice.overrode {
                    self.nudge(history);
                }
                Some(id)
            }
            Err(e) => {
                session.history_warning = Some(e.to_string());
                None
            }
        };
        let row = &picked.candidate.row;
        let (kind, season, episode) = found.media();
        let download = DownloadRecord {
            at,
            choice: choice_id,
            kind,
            title: found.title.clone(),
            year: found.year,
            season,
            episode,
            path: file.path.clone(),
            size: file.bytes,
            release: match &picked.candidate.archive {
                Some(set) => set.name.clone(),
                None => format!("{}{}", row.name, row.extension),
            },
            group: picked.candidate.parsed.group.clone(),
            score: picked.score,
            breakdown: choice::breakdown(picked),
        };
        if let Err(e) = history.record_download(&download) {
            session.history_warning = Some(e.to_string());
        }
    }

    /// After an override is recorded: one note when it completes a pattern the user has not
    /// answered. Reading history can fail; that sends no note and never fails the get.
    pub(crate) fn nudge(&self, history: &History) {
        if let (Some(sink), Some(note)) = (&self.notes, learn::nudge(history, &self.prefs)) {
            sink(note);
        }
    }

    /// The folder row `index` of the page on show ends up in, or `None` when there is no such
    /// row. For a RAR set it is the folder the set is unpacked into, not where its volumes land.
    /// The file inside is not known before the set is fetched, so a set's folder is worked out
    /// with the fallback extension (`mkv`); that matters only to a template with `{ext}` in
    /// its folder.
    ///
    /// Read-only, and worked out by the code the fetch itself uses.
    pub fn destination(&self, session: &Session, index: usize) -> Option<PathBuf> {
        let pick = session.shortlist.get(index)?;
        let found = &session.search;
        let target = if pick.candidate.archive.is_some() {
            self.movie_target(&found.title, found.year, archive::FALLBACK_EXTENSION)
        } else {
            self.pick_target(found, &pick.candidate.row.extension)
        };
        Some(target.dir)
    }

    /// Where a movie lands under the download root, by the configured template.
    fn movie_target(&self, title: &str, year: Option<u16>, extension: &str) -> naming::Target {
        let downloads = &self.config.downloads;
        naming::movie_target(
            &downloads.templates.movie,
            &expand_tilde(&downloads.movies, &self.deps.home),
            title,
            year,
            extension,
        )
    }

    /// Where an episode lands under the download root, by the configured template.
    fn tv_target(
        &self,
        show: &str,
        year: Option<u16>,
        episode: (u32, u32),
        extension: &str,
    ) -> naming::Target {
        let downloads = &self.config.downloads;
        naming::tv_target(
            &downloads.templates.tv,
            &expand_tilde(&downloads.tv, &self.deps.home),
            show,
            year,
            episode,
            extension,
        )
    }

    /// Where the file `found` is about is saved: an episode's place for a TV get, a movie's
    /// otherwise.
    fn pick_target(&self, found: &Found, extension: &str) -> naming::Target {
        match &found.tv {
            Some(tv) => {
                self.tv_target(&found.title, found.year, (tv.season, tv.episode), extension)
            }
            None => self.movie_target(&found.title, found.year, extension),
        }
    }

    fn page_size(&self) -> usize {
        self.config.behaviour.max_choices.max(1)
    }

    /// Fetch `pick` to its Plex path.
    async fn fetch(
        &self,
        found: &Found,
        pick: &Scored,
        progress: ProgressSink,
    ) -> Result<FetchedFile> {
        let row = &pick.candidate.row;
        let source = found.source_of(&row.hash, self.file_type);
        if let Some(set) = &pick.candidate.archive {
            return self.fetch_archive(found, set, &source, progress).await;
        }
        let mut target = self.pick_target(found, &row.extension);
        target.file = naming::unused_name(&target.dir, &target.file);
        self.fetch_from(&target, &source, row, self.timed(progress))
            .await
    }

    /// Fetch `row` from the retained season page and repeat its exact query on expiry.
    async fn fetch_row(
        &self,
        target: &naming::Target,
        query: &SearchQuery,
        page: &SearchPage,
        row: &Row,
        progress: ProgressSink,
    ) -> Result<FetchedFile> {
        self.fetch_by(target, query, page, row, progress).await
    }

    /// Fetch `row` from `source`, the search that found it.
    async fn fetch_from(
        &self,
        target: &naming::Target,
        source: &RowSource,
        row: &Row,
        progress: ProgressSink,
    ) -> Result<FetchedFile> {
        let query = if source.scene_episode {
            SearchQuery::scene_episode(source.query.clone(), source.file_type)
        } else {
            SearchQuery::new(source.query.clone(), source.file_type)
        };
        self.fetch_by(target, &query, &source.page, row, progress)
            .await
    }

    /// Fetch `row`, found by `query` for `file_type` on `page`, into `target`. A refusal
    /// re-runs that search once for a fresh sig and retries once; a second refusal is
    /// `AuthExpired`.
    async fn fetch_by(
        &self,
        target: &naming::Target,
        query: &SearchQuery,
        page: &SearchPage,
        row: &Row,
        progress: ProgressSink,
    ) -> Result<FetchedFile> {
        let request = |page: &SearchPage, row: &Row| FetchRequest {
            url: download_url(row, page),
            credentials: self.secrets.easynews.clone(),
            expected_size: row.raw_size,
            dest_dir: target.dir.clone(),
            file_name: target.file.clone(),
            hash: row.hash.clone(),
        };

        match self
            .deps
            .transport
            .fetch(request(page, row), progress.clone())
            .await
        {
            Err(Error::AuthOrStaleSig) => {}
            done => return done,
        }
        let fresh = search_all(&*self.deps.search, query, SEARCH_PAGES).await?;
        let Some(fresh_row) = fresh.rows.iter().find(|r| r.hash == row.hash) else {
            return Err(Error::ReleaseGone);
        };
        match self
            .deps
            .transport
            .fetch(request(&fresh, fresh_row), progress)
            .await
        {
            Err(Error::AuthOrStaleSig) => Err(Error::AuthExpired),
            done => done,
        }
    }

    /// `inner` with the rate recomputed from the injected clock: bytes done over the time
    /// since the fetch began.
    ///
    /// A first event part way in means the fetch resumed with that much already on disk,
    /// which was not fetched in this time and is left out of the rate.
    fn timed(&self, inner: ProgressSink) -> ProgressSink {
        let clock = self.deps.clock.clone();
        let began = clock.now();
        let already_on_disk = OnceLock::new();
        Arc::new(move |event: ProgressEvent| {
            let secs = clock.now().saturating_sub(began).as_secs_f64();
            let resumed = *already_on_disk.get_or_init(|| {
                if event.bytes_done < event.total {
                    event.bytes_done
                } else {
                    0
                }
            });
            let fetched = event.bytes_done.saturating_sub(resumed);
            inner(ProgressEvent {
                bytes_per_sec: if secs > 0.0 {
                    fetched as f64 / secs
                } else {
                    0.0
                },
                ..event
            });
        })
    }
}

/// `request` with TMDB's title and year when it named the film: what rows are matched against.
fn canonical_request(request: &Request, movie: Option<&movie::MovieFound>) -> Request {
    let mut request = request.clone();
    if let Some(film) = movie {
        request.title = film.title.clone();
        request.year = film.year.or(request.year);
    }
    request
}

/// A row of the shortlist as history keeps it.
fn shown_row(scored: &Scored) -> ShownRow {
    ShownRow {
        name: scored.candidate.name().to_owned(),
        score: scored.score,
    }
}

/// The note a refine leaves when nothing matched `text` and the list was kept.
pub fn nothing_matched_note(text: &str) -> String {
    format!("nothing matched \"{text}\"; kept the list")
}

pub(crate) fn redact_release_names(
    posters: &std::collections::HashSet<String>,
    names: &[String],
) -> Vec<String> {
    let Ok(matchers) = sisters::poster_matchers(posters.iter().map(String::as_str)) else {
        return Vec::new();
    };
    names
        .iter()
        .filter_map(|name| {
            let mut safe = String::new();
            let mut previous = 0;
            for hit in sisters::poster_ranges(&matchers, name) {
                safe.push_str(&name[previous..hit.start]);
                safe.push_str("[uploader]");
                previous = hit.end;
            }
            safe.push_str(&name[previous..]);
            (!safe.contains('@')).then(|| safe.chars().take(200).collect())
        })
        .collect()
}
