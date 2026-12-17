//! Whole seasons: the plan (which release supplies which episode), the choice among plans,
//! the download of the confirmed one and the report of what happened.
//!
//! A season is never fetched at once: planning downloads nothing, and only
//! [`SeasonSession::pick`] starts a fetch. Release names, groups and show names in here are
//! untrusted text from outside; an adapter shows them through its own sanitiser.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;

use super::sisters::{
    PlanRelease, SisterKey, poster_matchers, poster_ranges, sister_key_with, uncertain_posters,
};
use super::{Authorisation, SEARCH_PAGES, Usenaut, choice, naming, tv};
use crate::download::{CancelHandle, FetchedFile, FileProgress, ProgressEvent, ProgressSink};
use crate::easynews::{FileType, SearchPage, SearchQuery};
use crate::error::{Error, Result};
use crate::history::{self, ChoiceRecord, DownloadRecord, MediaKind, PickedBy, ShownRow};
use crate::llm::{
    AdviceSource, LlmClient,
    jobs::{order_plans, throwaway_posters},
};
use crate::metadata::METADATA_UNAVAILABLE_BANNER;
use crate::prefs::TvPrefs;
use crate::rank::{Candidate, Dropped, Scored, rank_for_episode};
use crate::request::{ParsedRequest, Request};

/// One episode of a plan and the file that fills it.
#[derive(Debug, Clone)]
pub struct PlannedEpisode {
    pub episode: u32,
    pub candidate: Candidate,
    /// Does it come from the plan's own release, or was it filled from the ranking?
    pub from_primary: bool,
}

/// One way to assemble the season.
#[derive(Debug, Clone)]
pub struct SeasonPlan {
    pub tier: u8,
    pub score_sum: i64,
    pub scored_rows: usize,
    pub primary_key: SisterKey,
    /// `22/22 from mmi DVD h264`, or `18/22 from novafilm_tv + 4 filled`.
    pub summary: String,
    /// The episodes some release can supply, in order.
    pub episodes: Vec<PlannedEpisode>,
    /// Aired episodes no search found.
    pub missing: Vec<u32>,
    /// Aired episodes history says were already downloaded. Planning leaves them in
    /// `episodes`; a pick without `redownload` skips them.
    pub already_have: Vec<u32>,
}

impl SeasonPlan {
    pub fn mean_score(&self) -> f64 {
        if self.scored_rows == 0 {
            0.0
        } else {
            self.score_sum as f64 / self.scored_rows as f64
        }
    }
    /// The model receives a sample and release traits with uploader identifiers removed.
    pub(crate) fn release_for_advice(&self) -> (PlanRelease<'_>, Option<String>) {
        let posters = self
            .episodes
            .iter()
            .map(|episode| episode.candidate.row.poster.as_str());
        let Ok(matchers) = poster_matchers(posters) else {
            return (self.primary_key.for_advice(|_| false), None);
        };
        let release = self
            .primary_key
            .for_advice(|group| !group.contains('@') && poster_ranges(&matchers, group).is_empty());
        let sample = self
            .episodes
            .iter()
            .find(|episode| episode.from_primary)
            .and_then(|episode| {
                let row = &episode.candidate.row;
                let name = format!("{}{}", row.name, row.extension);
                let mut safe = String::new();
                let mut previous = 0;
                for hit in poster_ranges(&matchers, &name) {
                    safe.push_str(&name[previous..hit.start]);
                    safe.push_str("[uploader]");
                    previous = hit.end;
                }
                safe.push_str(&name[previous..]);
                // An address that does not match known metadata still stays out of the prompt.
                (!safe.contains('@')).then_some(safe)
            });
        (release, sample)
    }

    /// The planned episodes a pick fetches: all of them, less those history has unless
    /// `redownload`. The one rule for the queue and for any count of it.
    fn fetching(&self, redownload: bool) -> impl Iterator<Item = &PlannedEpisode> {
        self.episodes
            .iter()
            .filter(move |p| redownload || !self.already_have.contains(&p.episode))
    }
}

/// How a release key did over the season.
struct Candidacy<'a> {
    key: SisterKey,
    /// Its best row for each episode it covers.
    rows: BTreeMap<u32, &'a Scored>,
    score_sum: i64,
    total_size: u64,
}

/// The best row of `rows` (the first of equals), if any.
fn best(rows: &[Scored]) -> Option<&Scored> {
    rows.iter()
        .reduce(|a, b| if b.score > a.score { b } else { a })
}

/// The best plans for a season, best first, at most `max_plans`.
///
/// Each release key (see [`super::sister_key`]) is scored by how many of the `aired` episodes it
/// covers, then by its mean row score. A key covering at least `prefs.min_primary_coverage` of
/// the aired episodes counts as covering all of them, so among those the better mean score
/// wins. Next come the keys not full but covering at least `1 - prefs.coverage_tolerance` of
/// the best such key's episodes, also by mean score; the rest are ordered by coverage first.
/// Ties go to the larger total size,
/// then the key's name, so the order never depends on the input order. A plan takes its key's
/// row for each episode the key covers, fills the others with that episode's own top row, and
/// lists as missing the episodes with no row at all. Rows of episodes not in `aired` are
/// ignored.
pub fn plan_season(
    rows_by_episode: &BTreeMap<u32, Vec<Scored>>,
    aired: &[u32],
    prefs: &TvPrefs,
    max_plans: usize,
) -> Vec<SeasonPlan> {
    plan_season_with(rows_by_episode, aired, prefs, max_plans, &BTreeSet::new())
}

/// As [`plan_season`], with the posters of `also_throwaway` (shown texts, compared exactly)
/// keyed as throwaway too, as [`sister_key_with`] does.
pub fn plan_season_with(
    rows_by_episode: &BTreeMap<u32, Vec<Scored>>,
    aired: &[u32],
    prefs: &TvPrefs,
    max_plans: usize,
    also_throwaway: &BTreeSet<String>,
) -> Vec<SeasonPlan> {
    let aired: BTreeSet<u32> = aired.iter().copied().collect();
    if aired.is_empty() || max_plans == 0 {
        return Vec::new();
    }
    let mut by_key: BTreeMap<SisterKey, BTreeMap<u32, &Scored>> = BTreeMap::new();
    for episode in &aired {
        for scored in rows_by_episode.get(episode).into_iter().flatten() {
            let slot = by_key
                .entry(sister_key_with(&scored.candidate, also_throwaway))
                .or_default();
            match slot.get(episode) {
                Some(have) if have.score >= scored.score => {}
                _ => {
                    slot.insert(*episode, scored);
                }
            }
        }
    }
    let mut keys: Vec<Candidacy> = by_key
        .into_iter()
        .map(|(key, rows)| Candidacy {
            score_sum: rows.values().map(|s| i64::from(s.score)).sum(),
            total_size: rows.values().map(|s| s.candidate.row.raw_size).sum(),
            key,
            rows,
        })
        .collect();
    let all = aired.len();
    let full = |k: &Candidacy| k.rows.len() as f64 / all as f64 >= prefs.min_primary_coverage;
    // The best coverage among the releases that are not full, taken once, before sorting.
    let best_short = keys.iter().filter(|k| !full(k)).map(|k| k.rows.len()).max();
    let near = |k: &Candidacy| {
        best_short.is_some_and(|best| {
            k.rows.len() as f64 + 1e-9 >= (1.0 - prefs.coverage_tolerance) * best as f64
        })
    };
    // 0: full; 1: not full but near the best that is not; 2: the rest.
    let tier = |k: &Candidacy| match (full(k), near(k)) {
        (true, _) => 0,
        (false, true) => 1,
        (false, false) => 2,
    };
    keys.sort_by(|a, b| {
        let (ta, tb) = (tier(a), tier(b));
        // Full first, then near the best; the rest, more episodes first.
        ta.cmp(&tb)
            .then_with(|| {
                if ta < 2 {
                    std::cmp::Ordering::Equal
                } else {
                    b.rows.len().cmp(&a.rows.len())
                }
            })
            // The mean score, compared without dividing: sum_a / n_a against sum_b / n_b.
            .then_with(|| {
                (b.score_sum * a.rows.len() as i64).cmp(&(a.score_sum * b.rows.len() as i64))
            })
            .then_with(|| b.total_size.cmp(&a.total_size))
            .then_with(|| a.key.name().cmp(b.key.name()))
            .then_with(|| a.key.cmp(&b.key))
    });
    let mut plans: Vec<SeasonPlan> = keys
        .iter()
        .take(max_plans)
        .map(|k| plan_for(k, &aired, rows_by_episode, tier(k), false))
        .collect();
    // Two plans must never read the same: where they would, say more about their releases.
    // Compare the release's own text, not the counts after it.
    let shown: Vec<String> = keys
        .iter()
        .take(max_plans)
        .map(|k| k.key.describe())
        .collect();
    let same: Vec<bool> = shown
        .iter()
        .map(|d| shown.iter().filter(|e| *e == d).count() > 1)
        .collect();
    for (at, key) in keys.iter().take(max_plans).enumerate() {
        if same[at] {
            plans[at] = plan_for(key, &aired, rows_by_episode, tier(key), true);
        }
    }
    plans
}

fn plan_for(
    primary: &Candidacy<'_>,
    aired: &BTreeSet<u32>,
    rows_by_episode: &BTreeMap<u32, Vec<Scored>>,
    tier: u8,
    in_full: bool,
) -> SeasonPlan {
    let mut episodes = Vec::new();
    let mut missing = Vec::new();
    for &episode in aired {
        let (scored, from_primary) = match primary.rows.get(&episode) {
            Some(scored) => (Some(*scored), true),
            None => (rows_by_episode.get(&episode).and_then(|r| best(r)), false),
        };
        match scored {
            Some(scored) => episodes.push(PlannedEpisode {
                episode,
                candidate: scored.candidate.clone(),
                from_primary,
            }),
            None => missing.push(episode),
        }
    }
    let filled = episodes.len() - primary.rows.len();
    let mut summary = format!(
        "{}/{} from {}",
        primary.rows.len(),
        aired.len(),
        if in_full {
            primary.key.describe_in_full()
        } else {
            primary.key.describe()
        }
    );
    if filled > 0 {
        summary.push_str(&format!(" + {filled} filled"));
    }
    SeasonPlan {
        primary_key: primary.key.clone(),
        tier,
        score_sum: primary.score_sum,
        scored_rows: primary.rows.len(),
        summary,
        episodes,
        missing,
        already_have: Vec::new(),
    }
}

/// What became of one episode.
#[derive(Debug, Clone, PartialEq)]
pub enum EpisodeOutcome {
    Saved(PathBuf),
    /// Saved from another release than the plan's, the one of `group`.
    Diverged {
        path: PathBuf,
        group: String,
    },
    AlreadyHave,
    Missing,
    NotStarted,
    Failed(String),
}

/// What a confirmed plan came to.
#[derive(Debug, Clone, PartialEq)]
pub struct SeasonReport {
    /// Every episode of the plan, in order.
    pub episodes: Vec<(u32, EpisodeOutcome)>,
    /// Ctrl-C stopped it before every episode was started or finished.
    pub interrupted: bool,
    /// Why history could not be written, when it could not (the latest reason).
    pub history_warning: Option<String>,
}

impl SeasonReport {
    /// How many episodes failed.
    pub fn failed(&self) -> usize {
        self.count(|o| matches!(o, EpisodeOutcome::Failed(_)))
    }

    fn count(&self, which: impl Fn(&EpisodeOutcome) -> bool) -> usize {
        self.episodes.iter().filter(|(_, o)| which(o)).count()
    }

    /// One line per episode, then the count line. Paths, groups and reasons are untrusted text.
    pub fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .episodes
            .iter()
            .map(|(n, outcome)| match outcome {
                EpisodeOutcome::Saved(path) => format!("E{n:02} saved {}", path.display()),
                EpisodeOutcome::Diverged { path, group } => {
                    format!("E{n:02} diverged (from {group}) {}", path.display())
                }
                EpisodeOutcome::AlreadyHave => format!("E{n:02} already have"),
                EpisodeOutcome::Missing => format!("E{n:02} missing"),
                EpisodeOutcome::NotStarted => format!("E{n:02} not started"),
                EpisodeOutcome::Failed(why) => format!("E{n:02} failed: {why}"),
            })
            .collect();
        let mut counts = format!(
            "{} saved, {} diverged, {} missing, {} failed",
            self.count(|o| matches!(o, EpisodeOutcome::Saved(_))),
            self.count(|o| matches!(o, EpisodeOutcome::Diverged { .. })),
            self.count(|o| matches!(o, EpisodeOutcome::Missing)),
            self.failed(),
        );
        let had = self.count(|o| matches!(o, EpisodeOutcome::AlreadyHave));
        if had > 0 {
            counts.push_str(&format!(", {had} already had"));
        }
        lines.push(counts);
        lines
    }
}

impl fmt::Display for SeasonReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.lines().join("\n"))
    }
}

/// A page of results and the query that found it, kept to sign downloads from and to search
/// again when a signature has gone stale.
#[derive(Clone)]
struct FoundPage {
    scene_episode: bool,
    query: String,
    page: SearchPage,
    only: Option<u32>,
}

/// A season request that found plans and is waiting for a pick.
#[derive(Clone)]
pub struct SeasonSession {
    pub agent_steps: Vec<crate::agent::StepRecord>,
    pub agent_rules: Vec<crate::agent::StepRecord>,
    pub agent_banner: Option<String>,
    pub agent_provenance: HashMap<String, crate::ladder::Provenance>,
    pub agent_other_seasons: BTreeMap<u32, Vec<Scored>>,
    pub agent_other_sources: HashMap<String, crate::ladder::RowSource>,
    pub(super) reading_reason: Option<String>,
    pub plan_advice: Option<PlanAdvice>,
    rules_margin: Option<i32>,
    pub bar: super::Bar,
    pub plans: Vec<SeasonPlan>,
    /// Easynews queries made: the season query, then one per aired episode it did not cover.
    pub searches: usize,
    /// Notices to show before the plans.
    pub banners: Vec<String>,
    /// The clause of the request the rules could not read and left out of the search.
    pub ignored_clause: Option<String>,
    /// Why history could not be read, when it could not.
    pub history_warning: Option<String>,
    /// Why there are no plans, when there are none.
    pub failure: Option<String>,
    /// What the user typed; history keeps it.
    text: String,
    /// What the files are saved and recorded under.
    pub(super) title: String,
    pub(super) year: Option<u16>,
    pub(super) season: u32,
    aired: Vec<u32>,
    show: Option<crate::metadata::ShowMatch>,
    rows_by_episode: BTreeMap<u32, Vec<Scored>>,
    pub(super) incomplete: bool,
    auth: Authorisation,
    pages: Vec<FoundPage>,
    /// Which of `pages` each row came from, by hash.
    page_of: HashMap<String, usize>,
    /// Each row's score and where it came from, by hash, for history.
    details: HashMap<String, (i32, Vec<String>)>,
    /// Poster names the LLM judged throwaway for this season, on top of G-22's rule.
    also_throwaway: BTreeSet<String>,
}

/// The source of a file, for a person: its group, else its uploader, else what the key says.
/// `also_throwaway` is the season's set, so the name agrees with the plan's key.
fn source_name(c: &Candidate, also_throwaway: &BTreeSet<String>) -> String {
    let key = sister_key_with(c, also_throwaway);
    if key.name().is_empty() {
        key.describe()
    } else {
        key.name().to_owned()
    }
}

impl SeasonSession {
    pub fn aired(&self) -> &[u32] {
        &self.aired
    }
    pub fn rows_by_episode(&self) -> &BTreeMap<u32, Vec<Scored>> {
        &self.rows_by_episode
    }
    pub fn show(&self) -> Option<&crate::metadata::ShowMatch> {
        self.show.as_ref()
    }

    pub(super) fn bulk_key(&self, candidate: &Candidate) -> SisterKey {
        sister_key_with(candidate, &self.also_throwaway)
    }

    pub(super) fn bulk_have(&self, history: &history::History) -> Result<Vec<u32>> {
        already_have(history, &self.title, self.year, self.season, &self.aired).map_err(|warning| {
            Error::Unsupported {
                what: format!("history unavailable: {warning}"),
            }
        })
    }

    pub(super) fn verify_bulk_history(&self, history: &history::History) -> Result<()> {
        let have = self.bulk_have(history)?;
        if self
            .plans
            .first()
            .is_some_and(|plan| plan.episodes.iter().any(|ep| have.contains(&ep.episode)))
        {
            return Err(Error::Unsupported {
                what: "bulk download history changed; review the plan again".into(),
            });
        }
        Ok(())
    }

    pub fn reading_reason(&self) -> Option<&str> {
        self.reading_reason.as_deref()
    }

    /// How many episodes picking plan `plan` (0-based) fetches; 0 when there is no such plan.
    pub fn fetch_count(&self, plan: usize, redownload: bool) -> usize {
        self.plans
            .get(plan)
            .map_or(0, |p| p.fetching(redownload).count())
    }

    /// One line per episode of plan `i` and its source; empty when there is no such plan.
    pub fn explain(&self, i: usize) -> Vec<String> {
        let Some(plan) = self.plans.get(i) else {
            return Vec::new();
        };
        let mut lines: BTreeMap<u32, String> = BTreeMap::new();
        for planned in &plan.episodes {
            let row = &planned.candidate.row;
            let how = if planned.from_primary {
                "from"
            } else {
                "filled from"
            };
            lines.insert(
                planned.episode,
                format!(
                    "E{:02} {how} {}: {}{}",
                    planned.episode,
                    source_name(&planned.candidate, &self.also_throwaway),
                    row.name,
                    row.extension
                ),
            );
        }
        for &n in &plan.missing {
            lines.insert(n, format!("E{n:02} missing"));
        }
        for &n in &plan.already_have {
            match lines.get_mut(&n) {
                Some(line) => line.push_str(" (already have)"),
                None => {
                    lines.insert(n, format!("E{n:02} already have"));
                }
            }
        }
        lines.into_values().collect()
    }

    /// Download plan `i`, `concurrent_files` files at a time, and say how each episode went.
    ///
    /// Episodes history says were already downloaded are left out unless `redownload`. A
    /// failed episode does not stop the rest. When `cancel` is cancelled no new episode
    /// starts, the ones in flight stop and keep their resume state, and the report is
    /// `interrupted`. Every episode that finished is saved and recorded.
    pub async fn pick(
        self,
        i: usize,
        by: PickedBy,
        redownload: bool,
        app: &Usenaut,
        progress: ProgressSink,
        cancel: &CancelHandle,
    ) -> Result<SeasonReport> {
        let plan = self
            .plans
            .get(i)
            .ok_or(Error::NoSuchChoice { number: i + 1 })?;
        let mut outcomes: BTreeMap<u32, EpisodeOutcome> = BTreeMap::new();
        let mut queue: VecDeque<&PlannedEpisode> = VecDeque::new();
        for &n in &plan.missing {
            outcomes.insert(n, EpisodeOutcome::Missing);
        }
        for planned in &plan.episodes {
            outcomes.insert(planned.episode, EpisodeOutcome::NotStarted);
        }
        queue.extend(plan.fetching(redownload));
        if !redownload {
            for &n in &plan.already_have {
                outcomes.insert(n, EpisodeOutcome::AlreadyHave);
            }
        }
        let total: u64 = queue.iter().map(|p| p.candidate.row.raw_size).sum();
        let workers = (app.config.downloads.concurrent_files as usize).clamp(1, queue.len().max(1));
        let run = Run {
            app,
            session: &self,
            plan,
            i,
            by,
            cancel,
            queue: Mutex::new(queue),
            outcomes: Mutex::new(outcomes),
            choice: Mutex::new(None),
            warning: Mutex::new(None),
            interrupted: AtomicBool::new(false),
            progress: Arc::new(Aggregate {
                total,
                sink: progress,
                files: Mutex::new(HashMap::new()),
            }),
        };
        let futures: Vec<Pin<Box<dyn Future<Output = ()> + Send + '_>>> =
            (0..workers).map(|_| Box::pin(run.worker()) as _).collect();
        join_all(futures).await;
        let left = locked(&run.queue).len();
        let interrupted = left > 0 || run.interrupted.load(Ordering::SeqCst);
        let episodes = locked(&run.outcomes).clone().into_iter().collect();
        let history_warning = locked(&run.warning).clone();
        Ok(SeasonReport {
            episodes,
            interrupted,
            history_warning,
        })
    }
}

/// Lock `m`, whatever a panicking holder left behind.
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Poll every future until all are done: one task, many fetches.
async fn join_all<'a>(mut futures: Vec<Pin<Box<dyn Future<Output = ()> + Send + 'a>>>) {
    std::future::poll_fn(|cx| {
        futures.retain_mut(|f| f.as_mut().poll(cx).is_pending());
        if futures.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

/// Progress over the whole pick: the bytes of every file so far over the bytes of all of
/// them.
struct Aggregate {
    total: u64,
    sink: ProgressSink,
    /// Every episode started so far.
    files: Mutex<HashMap<u32, Started>>,
}

/// One episode of the pick, once it has started.
struct Started {
    /// `E<nn> <release name>`: the release as `record()` stores it, not the name it is saved as.
    name: String,
    total: u64,
    bytes_done: u64,
    bytes_per_sec: f64,
    /// Finished, failed or interrupted: it counts in the sums but is no longer in flight.
    finished: bool,
}

impl Aggregate {
    /// `episode` is about to be fetched: `name` is shown for it until it ends.
    fn start(&self, episode: u32, name: String, total: u64) {
        locked(&self.files).insert(
            episode,
            Started {
                name,
                total,
                bytes_done: 0,
                bytes_per_sec: 0.0,
                finished: false,
            },
        );
    }

    fn set(&self, episode: u32, bytes_done: u64, bytes_per_sec: f64) {
        self.report(episode, Some((bytes_done, bytes_per_sec)), false);
    }

    /// `episode` is over. `bytes_done`, when given, is what it ended with: the whole file for a
    /// success. A file that failed or was interrupted keeps the bytes it had.
    fn finish(&self, episode: u32, bytes_done: Option<u64>) {
        self.report(episode, bytes_done.map(|d| (d, 0.0)), true);
    }

    fn report(&self, episode: u32, now: Option<(u64, f64)>, finished: bool) {
        let mut files = locked(&self.files);
        if let Some(entry) = files.get_mut(&episode) {
            if let Some((bytes_done, bytes_per_sec)) = now {
                entry.bytes_done = bytes_done;
                entry.bytes_per_sec = bytes_per_sec;
            }
            if finished {
                entry.bytes_per_sec = 0.0;
                entry.finished = true;
            }
        }
        let (done, rate) = files.values().fold((0_u64, 0.0), |(d, r), f| {
            (d.saturating_add(f.bytes_done), r + f.bytes_per_sec)
        });
        let mut flying: Vec<(&u32, &Started)> = files.iter().filter(|(_, f)| !f.finished).collect();
        flying.sort_by_key(|(episode, _)| **episode);
        let in_flight = flying
            .into_iter()
            .map(|(_, f)| FileProgress {
                name: f.name.clone(),
                bytes_done: f.bytes_done,
                total: f.total,
            })
            .collect();
        (self.sink)(ProgressEvent {
            bytes_done: done.min(self.total),
            total: self.total,
            bytes_per_sec: rate,
            files: in_flight,
        });
    }
}

/// One confirmed plan being downloaded.
struct Run<'a> {
    app: &'a Usenaut,
    session: &'a SeasonSession,
    plan: &'a SeasonPlan,
    /// The plan's place in the shortlist, and how it was picked.
    i: usize,
    by: PickedBy,
    cancel: &'a CancelHandle,
    queue: Mutex<VecDeque<&'a PlannedEpisode>>,
    outcomes: Mutex<BTreeMap<u32, EpisodeOutcome>>,
    /// The id of the choice record, once it has been written (`Some(None)`: it failed).
    choice: Mutex<Option<Option<i64>>>,
    warning: Mutex<Option<String>>,
    interrupted: AtomicBool,
    progress: Arc<Aggregate>,
}

impl Run<'_> {
    /// Take episodes off the queue until it is empty or the user has said stop.
    async fn worker(&self) {
        loop {
            if self.cancel.is_cancelled() {
                return;
            }
            let Some(planned) = locked(&self.queue).pop_front() else {
                return;
            };
            let outcome = self.episode(planned).await;
            locked(&self.outcomes).insert(planned.episode, outcome);
        }
    }

    async fn episode(&self, planned: &PlannedEpisode) -> EpisodeOutcome {
        let row = &planned.candidate.row;
        let Some(found) = self
            .session
            .page_of
            .get(&row.hash)
            .and_then(|&at| self.session.pages.get(at))
        else {
            return EpisodeOutcome::Failed(Error::ReleaseGone.to_string());
        };
        let app = self.app;
        let mut target = app.tv_target(
            &self.session.title,
            self.session.year,
            (self.session.season, planned.episode),
            &row.extension,
        );
        target.file = naming::unused_name(&target.dir, &target.file);
        let progress = Arc::clone(&self.progress);
        let episode = planned.episode;
        progress.start(
            episode,
            format!("E{episode:02} {}{}", row.name, row.extension),
            row.raw_size,
        );
        let sink: ProgressSink =
            Arc::new(move |e| progress.set(episode, e.bytes_done, e.bytes_per_sec));
        let mut query = if found.scene_episode {
            SearchQuery::scene_episode(found.query.clone(), FileType::Video)
        } else {
            SearchQuery::new(found.query.clone(), FileType::Video)
        };

        query.page = found.page.page.max(1);
        let fetched = app
            .fetch_row(&target, &query, &found.page, row, app.timed(sink))
            .await;
        match fetched {
            Ok(file) => {
                self.progress.finish(episode, Some(row.raw_size));
                self.record(planned, &file);
                if planned.from_primary {
                    EpisodeOutcome::Saved(file.path)
                } else {
                    EpisodeOutcome::Diverged {
                        path: file.path,
                        group: source_name(&planned.candidate, &self.session.also_throwaway),
                    }
                }
            }
            Err(Error::Interrupted { bytes_done, total }) => {
                self.interrupted.store(true, Ordering::SeqCst);
                self.progress.finish(episode, None);
                let percent = bytes_done
                    .saturating_mul(100)
                    .checked_div(total)
                    .unwrap_or(100);
                EpisodeOutcome::Failed(format!("interrupted at {percent}%"))
            }
            Err(e) => {
                self.progress.finish(episode, None);
                EpisodeOutcome::Failed(e.to_string())
            }
        }
    }

    /// Write the pick (once, with its first finished file) and this episode's download. A
    /// failure is kept in a warning and never fails the get.
    fn record(&self, planned: &PlannedEpisode, file: &FetchedFile) {
        let Some(history) = &self.app.history else {
            return;
        };
        let session = self.session;
        let at = history::now_utc();
        let choice = *locked(&self.choice).get_or_insert_with(|| {
            let record = self.choice_record(&at);
            match history.record_choice(&record) {
                Ok(id) => {
                    if record.overrode {
                        self.app.nudge(history);
                    }
                    Some(id)
                }
                Err(e) => {
                    *locked(&self.warning) = Some(e.to_string());
                    None
                }
            }
        });
        let row = &planned.candidate.row;
        let (score, breakdown) = session.details.get(&row.hash).cloned().unwrap_or_default();
        let download = DownloadRecord {
            at,
            choice,
            kind: MediaKind::Tv,
            title: session.title.clone(),
            year: session.year,
            season: Some(session.season),
            episode: Some(planned.episode),
            path: file.path.clone(),
            size: file.bytes,
            release: format!("{}{}", row.name, row.extension),
            group: planned.candidate.parsed.group.clone(),
            score,
            breakdown,
        };
        if let Err(e) = history.record_download(&download) {
            *locked(&self.warning) = Some(e.to_string());
        }
    }

    /// The pick: the plans were the shortlist, each shown with the mean score of its release.
    fn choice_record(&self, at: &str) -> ChoiceRecord {
        let session = self.session;
        let shown: Vec<ShownRow> = session
            .plans
            .iter()
            .map(|p| ShownRow {
                name: p.summary.clone(),
                score: p.mean_score() as i32,
            })
            .collect();
        ChoiceRecord {
            at: at.to_owned(),
            request: session.text.clone(),
            top: shown.first().cloned().unwrap_or(ShownRow {
                name: self.plan.summary.clone(),
                score: 0,
            }),
            shown,
            picked_rank: self.i,
            overrode: self.i != 0,
            margin: session.rules_margin,
            // A season is never fetched on a clear winner: there is always a pick.
            clear_winner: false,
            on_clear_winner: self.app.config.behaviour.on_clear_winner,
            authorisation: session.auth,
            picked_by: self.by,
        }
    }
}

struct SeasonPlanInput<'a> {
    text: &'a str,
    auth: Authorisation,
    parsed: ParsedRequest,
    search: Searching<'a>,
    resolved: tv::Resolved,
    aired: Vec<u32>,
    reading_reason: String,
    from_series: bool,
    dug: Option<crate::agent::Dug>,
}

impl Usenaut {
    /// The folder of plan `plan`'s first planned episode (0-based), or `None` when there is no
    /// such plan or it plans no episodes.
    pub fn season_destination(&self, season: &SeasonSession, plan: usize) -> Option<PathBuf> {
        let first = season.plans.get(plan)?.episodes.first()?;
        let target = self.tv_target(
            &season.title,
            season.year,
            (season.season, first.episode),
            &first.candidate.row.extension,
        );
        Some(target.dir)
    }

    /// Search and plan a whole season, from `parsed`, a request of kind `Season`.
    ///
    /// The show and the season's aired episodes come from metadata first, and nothing is
    /// searched when that fails (`NoSuchSeason`, `NotAiredYet`). One season query is run
    /// (up to `SEARCH_PAGES` pages), its rows are mapped to episodes, and a query per episode
    /// follows only for the aired episodes it did not cover. When metadata cannot answer, the
    /// request's own title is used and the season query's rows decide which episodes exist.
    /// Planning downloads nothing. The LLM is asked once about the posters the rules cannot
    /// judge (see [`uncertain_posters`]); its answer only decides which groupless posters
    /// count as throwaway, never which release is chosen, and a failure keeps the rules' plans
    /// and adds the usual banner.
    pub(super) async fn start_season(
        &self,
        text: &str,
        auth: Authorisation,
        parsed: ParsedRequest,
        llm: Option<Arc<dyn LlmClient>>,
        selected_show: Option<(crate::metadata::ShowMatch, Vec<u32>)>,
        reading: crate::resolve::Resolved,
    ) -> Result<super::Started> {
        let request = parsed.request.clone();
        let season = request.season.ok_or_else(|| Error::Unsupported {
            what: "a season request needs a season".to_owned(),
        })?;
        let from_series = selected_show.is_some();
        let resolved =
            tv::resolve_season(&*self.deps.metadata, &request, season, selected_show).await?;
        let name = resolved
            .episode
            .canonical
            .clone()
            .unwrap_or_else(|| request.title.clone());
        // The request is a season's already; the rows are matched against the show's own name.
        let mut ranking_request = Request {
            title: name.clone(),
            ..request
        };
        ranking_request.episodes.clear();
        let runtime = resolved.episode.runtime_mins;

        let mut search = Searching::new(self, ranking_request, runtime, season);
        search.run(&format!("{name} s{season:02}"), None).await?;
        let degraded = resolved.degraded;
        let aired: Vec<u32> = if degraded {
            search.by_episode.keys().copied().collect()
        } else {
            resolved.aired.clone()
        };
        if !degraded {
            for &episode in &aired {
                if !search.by_episode.contains_key(&episode) {
                    let query = format!("{name} s{season:02}e{episode:02}");
                    // One failed gap query leaves that episode missing, not the season lost.
                    if let Err(e) = search.run(&query, Some(episode)).await {
                        search
                            .failed
                            .push(format!("search failed for E{episode:02}: {e}"));
                    }
                }
            }
        }
        let bar = crate::rank::effective_bar(self.bar, &parsed.request, &self.prefs);
        let has_met = search
            .by_episode
            .iter()
            .filter(|(n, _)| aired.contains(n))
            .flat_map(|(_, rows)| rows)
            .any(|row| crate::rank::grade(&row.candidate, &self.prefs, runtime).meets(bar));
        let mut facts = crate::agent::Facts::new(text, reading.clone(), bar, self.prefs.clone());
        facts.show = resolved.show.clone();
        if let Some(show) = &facts.show {
            facts.tv_pages = search
                .pages
                .iter()
                .map(|found| crate::agent::TvSearchPage {
                    season,
                    only: found.only,
                    source: crate::ladder::RowSource {
                        query: found.query.clone(),
                        scene_episode: found.scene_episode,
                        file_type: FileType::Video,
                        page: Arc::new(found.page.clone()),
                    },
                })
                .collect();
            if !degraded && !search.incomplete && search.failed.is_empty() {
                facts.rule_season = Some((
                    season,
                    crate::agent::SeasonEvidence {
                        episodes: show
                            .episodes
                            .iter()
                            .filter(|ep| ep.season == season)
                            .cloned()
                            .collect(),
                        whole_show_step: None,
                    },
                ));
            }
        }
        facts.seen_hashes = search
            .pages
            .iter()
            .flat_map(|page| page.page.rows.iter().map(|row| row.hash.clone()))
            .collect();
        facts.request = Some(search.request.clone());
        facts.attempted = search.attempted.clone();
        facts.runtime_mins = runtime;
        facts.had = self
            .history
            .as_ref()
            .and_then(|h| already_have(h, &resolved.title, resolved.year, season, &aired).ok())
            .unwrap_or_default();
        let ranked = search
            .by_episode
            .values()
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        facts.remember_names(&ranked);
        facts.remember_posters(search.pages.iter().flat_map(|page| &page.page.rows));
        let rules = crate::agent::RulesOutcome {
            rows: ranked,
            steps: search.rules.clone(),
            has_met: Some(has_met),
        };
        let mut dug = self.dig_searches(llm.as_deref(), facts, rules, auth).await;
        if let Some(result) = dug.as_ref()
            && let crate::agent::DigEnd::Opened(outcome) = &result.end
            && let Some(show) = resolved.show.clone()
            && outcome != &crate::agent::Outcome::Season(season)
        {
            let outcome = outcome.clone();
            if let Some(dug) = dug.take() {
                return self
                    .open_agent_outcome(outcome, dug, show, parsed, (text, reading.reason), llm)
                    .await;
            }
        }
        self.plan_search(
            SeasonPlanInput {
                text,
                auth,
                parsed,
                search,
                resolved,
                aired,
                reading_reason: reading.reason,
                from_series,
                dug,
            },
            llm.as_deref(),
        )
        .await
    }

    pub(super) async fn open_agent_outcome(
        &self,
        outcome: crate::agent::Outcome,
        mut dug: crate::agent::Dug,
        show: crate::agent::ShowFacts,
        mut parsed: ParsedRequest,
        reading: (&str, String),
        llm: Option<Arc<dyn LlmClient>>,
    ) -> Result<super::Started> {
        use crate::agent::Outcome;
        let (text, reading_reason) = reading;
        match outcome {
            Outcome::GoDesperate => self
                .bulk_series_from_agent(show, reading_reason, text.into(), parsed, llm, dug)
                .await
                .map(|session| super::Started::Series(Box::new(session))),
            Outcome::Series => {
                // Keep the original request's limits when scanning or opening a season.
                self.series_with_request(show.show, reading_reason, text.into(), parsed, llm)
                    .await
                    .map(|session| super::Started::Series(Box::new(session)))
            }
            Outcome::Season(season) => {
                parsed.request.title = show.show.name.clone();
                parsed.request.kind = crate::request::RequestKind::Season;
                parsed.request.season = Some(season);
                parsed.request.episodes.clear();
                let show_season = show.season;
                let resolved = tv::resolve_season(
                    &*self.deps.metadata,
                    &parsed.request,
                    season,
                    Some((show.show, show.seasons)),
                )
                .await?;
                let mut aired = resolved.aired.clone();
                let mut search = Searching::new(
                    self,
                    parsed.request.clone(),
                    resolved.episode.runtime_mins,
                    season,
                );
                search.incomplete = !dug.season_pages.contains_key(&season);
                let retained = if show_season == Some(season) {
                    std::mem::take(&mut dug.own_season_rows)
                } else {
                    dug.other_seasons.remove(&season).unwrap_or_default()
                };
                for row in retained {
                    let hash = &row.candidate.row.hash;
                    let Some(source) = dug.sources.get(hash) else {
                        continue;
                    };
                    let [episode] = row.candidate.parsed.episodes.as_slice() else {
                        continue;
                    };
                    if !resolved.degraded && !aired.contains(episode) {
                        continue;
                    }
                    if resolved.degraded {
                        aired.push(*episode);
                    }
                    search.add_agent_row(row, source);
                }
                aired.sort_unstable();
                aired.dedup();
                dug.rows.clear();
                self.plan_search(
                    SeasonPlanInput {
                        text,
                        auth: Authorisation::Asked,
                        parsed,
                        search,
                        resolved,
                        aired,
                        reading_reason,
                        from_series: false,
                        dug: Some(dug),
                    },
                    llm.as_deref(),
                )
                .await
            }
            Outcome::Film(_) | Outcome::Show(_) => Err(Error::Unsupported {
                what: "title choice must happen before searching".into(),
            }),
        }
    }

    async fn plan_search(
        &self,
        input: SeasonPlanInput<'_>,
        llm: Option<&dyn LlmClient>,
    ) -> Result<super::Started> {
        let SeasonPlanInput {
            text,
            auth,
            parsed,
            mut search,
            resolved,
            aired,
            reading_reason,
            from_series,
            dug,
        } = input;
        let season = search.season;
        let degraded = resolved.degraded;
        let mut agent_provenance = HashMap::new();
        let mut agent_steps = Vec::new();
        let mut agent_other_seasons = BTreeMap::new();
        let mut agent_other_sources = HashMap::new();
        let mut agent_banner = None;
        let mut agent_rules = Vec::new();
        if let Some(dug) = dug {
            agent_provenance = dug.provenance;
            agent_other_seasons = dug.other_seasons;
            for row in agent_other_seasons.values().flatten() {
                let hash = &row.candidate.row.hash;
                if let Some(source) = dug.sources.get(hash) {
                    agent_other_sources.insert(hash.clone(), source.clone());
                }
            }
            agent_banner = dug.end.banner(dug.steps.len());
            agent_steps = dug.steps;
            agent_rules = search.rules.clone();
            for row in dug.rows {
                let hash = &row.candidate.row.hash;
                let [episode] = row.candidate.parsed.episodes.as_slice() else {
                    continue;
                };
                if search.page_of.contains_key(hash) || !aired.contains(episode) {
                    continue;
                }
                let Some(source) = dug.sources.get(hash) else {
                    continue;
                };
                search.add_agent_row(row, source);
            }
            for rows in search.by_episode.values_mut() {
                rows.sort_by_key(|row| std::cmp::Reverse(row.score));
            }
        }
        let Searching {
            pages,
            page_of,
            rows,
            by_episode,
            failed,
            incomplete,
            ..
        } = search;

        let mut session = SeasonSession {
            reading_reason: Some(reading_reason),
            agent_rules,
            agent_steps,
            agent_banner,
            agent_provenance,
            agent_other_seasons,
            agent_other_sources,
            plans: Vec::new(),
            plan_advice: None,
            rules_margin: None,
            bar: crate::rank::effective_bar(self.bar, &parsed.request, &self.prefs),
            searches: pages.len() + failed.len(),
            banners: failed.clone(),
            ignored_clause: parsed.ignored_clause.clone(),
            history_warning: None,
            failure: None,
            text: text.to_owned(),
            title: resolved.title.clone(),
            year: resolved.year,
            season,
            aired: aired.clone(),
            show: resolved.show.as_ref().map(|facts| facts.show.clone()),
            rows_by_episode: by_episode.clone(),
            incomplete: degraded || incomplete || !failed.is_empty(),
            auth,
            page_of,
            details: by_episode
                .values()
                .flatten()
                .map(|s| {
                    (
                        s.candidate.row.hash.clone(),
                        (s.score, choice::breakdown(s)),
                    )
                })
                .collect(),
            pages,
            also_throwaway: BTreeSet::new(),
        };
        // The request's own LLM failure, if any, is already said; the posters' is not said twice.
        let mut llm_said = session.agent_banner.as_deref() == Some(crate::agent::UNAVAILABLE);
        if let Some(reason) = parsed.degraded
            && let Some(line) = reason.banner(parsed.ignored_clause.as_deref())
        {
            if !from_series {
                session.banners.push(line);
            }
            if session.agent_banner.as_deref() == Some(crate::agent::UNAVAILABLE) {
                session.agent_banner = None;
            }
            llm_said = true;
        }
        session.banners.extend(parsed.notes);
        if degraded {
            session.banners.push(METADATA_UNAVAILABLE_BANNER.to_owned());
            if let Some(why) = &resolved.reason {
                session.banners.push(format!("TVmaze: {why}"));
            }
        }
        // Nothing is asked without uncertain posters or without an LLM: `throwaway_posters`
        // answers those itself, and `Disabled` says nothing.
        let uncertain = uncertain_posters(&by_episode, &aired);
        match throwaway_posters(llm, &uncertain).await {
            Ok(names) => session.also_throwaway = names,
            Err(reason) => {
                if let Some(line) = reason.banner(None)
                    && !llm_said
                    && !session.banners.contains(&line)
                {
                    session.banners.push(line);
                }
            }
        }
        session.plans = plan_season_with(
            &by_episode,
            &aired,
            &self.prefs.tv,
            self.page_size(),
            &session.also_throwaway,
        );
        if let [first, second, ..] = session.plans.as_slice() {
            session.rules_margin = Some(first.mean_score() as i32 - second.mean_score() as i32);
        }
        (session.plans, session.plan_advice) = advised_plans(
            llm,
            session.plans,
            &self.config.behaviour,
            &self.prefs,
            session.bar,
        )
        .await;
        if let Some(advice) = &session.plan_advice {
            let banner = match advice.source {
                AdviceSource::Llm => {
                    Some(format!("inkling ordered {} close plans", advice.run_len))
                }
                AdviceSource::RulesOnly(reason) if parsed.degraded == Some(reason) || llm_said => {
                    None
                }
                AdviceSource::RulesOnly(reason) => reason.banner(None),
            };
            if let Some(line) = banner
                && !session.banners.contains(&line)
            {
                session.banners.push(line);
            }
        }
        if session.plans.is_empty() {
            session.failure = Some(if rows == 0 {
                "no results".to_owned()
            } else {
                "no candidates passed the filter".to_owned()
            });
        }
        let have = self.already_have(&mut session, &aired);
        for plan in &mut session.plans {
            plan.already_have = have.clone();
        }
        Ok(super::Started::Season(Box::new(session)))
    }

    /// The aired episodes history says were already downloaded.
    fn already_have(&self, session: &mut SeasonSession, aired: &[u32]) -> Vec<u32> {
        let Some(history) = &self.history else {
            return Vec::new();
        };
        match already_have(history, &session.title, session.year, session.season, aired) {
            Ok(have) => have,
            Err(message) => {
                session.history_warning = Some(message);
                Vec::new()
            }
        }
    }
}

pub(crate) fn already_have(
    history: &history::History,
    title: &str,
    year: Option<u16>,
    season: u32,
    aired: &[u32],
) -> std::result::Result<Vec<u32>, String> {
    let mut have = Vec::new();
    for &episode in aired {
        if history
            .previous_download(MediaKind::Tv, title, year, Some(season), Some(episode))
            .map_err(|error| error.to_string())?
            .is_some()
        {
            have.push(episode);
        }
    }
    Ok(have)
}

/// The searches of one season so far.
pub(super) struct Searching<'a> {
    attempted: Vec<crate::agent::Attempt>,
    rules: Vec<crate::agent::StepRecord>,
    app: &'a Usenaut,
    /// The season's request, titled with the show's own name.
    request: Request,
    runtime: Option<u32>,
    season: u32,
    pages: Vec<FoundPage>,
    page_of: HashMap<String, usize>,
    /// Rows of every page, before any filter.
    pub(super) rows: usize,
    pub(super) dropped: Vec<Dropped>,
    pub(super) unmapped_kept: usize,
    /// What passed the filter, by episode.
    pub(super) by_episode: BTreeMap<u32, Vec<Scored>>,
    /// A banner for each gap query that failed.
    failed: Vec<String>,
    pub(super) incomplete: bool,
}

impl<'a> Searching<'a> {
    pub(super) fn new(
        app: &'a Usenaut,
        request: Request,
        runtime: Option<u32>,
        season: u32,
    ) -> Self {
        Self {
            attempted: vec![],
            rules: vec![],
            app,
            request,
            runtime,
            season,
            pages: Vec::new(),
            page_of: HashMap::new(),
            rows: 0,
            dropped: Vec::new(),
            unmapped_kept: 0,
            by_episode: BTreeMap::new(),
            failed: Vec::new(),
            incomplete: false,
        }
    }

    fn add_agent_row(&mut self, row: Scored, source: &crate::ladder::RowSource) {
        let [episode] = row.candidate.parsed.episodes.as_slice() else {
            return;
        };
        let hash = row.candidate.row.hash.clone();
        let at = self
            .pages
            .iter()
            .position(|page| {
                page.query == source.query
                    && page.scene_episode == source.scene_episode
                    && page.page.page == source.page.page
            })
            .unwrap_or_else(|| {
                self.pages.push(FoundPage {
                    query: source.query.clone(),
                    scene_episode: source.scene_episode,
                    page: (*source.page).clone(),
                    only: None,
                });
                self.pages.len() - 1
            });
        self.rows += 1;
        self.page_of.insert(hash, at);
        self.by_episode.entry(*episode).or_default().push(row);
    }

    /// Run `query`, rank what it found, and add the rows of the season (or of the episode
    /// `only`) to `by_episode`.
    pub(super) async fn run(&mut self, query: &str, only: Option<u32>) -> Result<()> {
        self.attempted.push(crate::agent::Attempt {
            query: query.to_owned(),
            file_type: FileType::Video,
        });
        let pages = match self.fetch_pages(query).await {
            Ok(page) => page,
            Err(error) => {
                self.rules.push(crate::agent::StepRecord {
                    rule: Some("episode search".into()),
                    query: Some(query.to_owned()),
                    attempts: self.attempted.last().cloned().into_iter().collect(),
                    failed: true,
                    ..Default::default()
                });
                return Err(error);
            }
        };
        self.add_pages(query, false, only, pages, false);
        Ok(())
    }

    pub(super) fn reuse_page(&mut self, source: &crate::ladder::RowSource, only: Option<u32>) {
        self.add_pages(
            &source.query,
            source.scene_episode,
            only,
            vec![(*source.page).clone()],
            true,
        );
    }

    fn add_pages(
        &mut self,
        query: &str,
        scene_episode: bool,
        only: Option<u32>,
        pages: Vec<SearchPage>,
        retained: bool,
    ) {
        let app = self.app;
        let raw = pages
            .iter()
            .flat_map(|page| page.rows.iter().cloned())
            .collect::<Vec<_>>();
        self.rows += raw.len();
        let ranking = rank_for_episode(
            &raw,
            &self.request,
            &app.prefs,
            &app.config.behaviour,
            self.runtime,
        );
        if retained
            && !ranking.candidates.iter().any(|row| {
                row.candidate.parsed.season == Some(self.season)
                    && matches!(row.candidate.parsed.episodes.as_slice(), [_])
            })
        {
            self.dropped.extend(ranking.dropped);
            return;
        }
        let bar = crate::rank::effective_bar(app.bar, &self.request, &app.prefs);
        let meets_bar = ranking
            .candidates
            .iter()
            .any(|row| crate::rank::grade(&row.candidate, &app.prefs, self.runtime).meets(bar));
        self.rules.push(crate::agent::initial_step(
            query,
            FileType::Video,
            raw.len(),
            &ranking,
            meets_bar,
        ));
        let mut origins = HashMap::new();
        for page in pages {
            let at = self.pages.len();
            for row in &page.rows {
                origins.entry(row.hash.clone()).or_insert(at);
            }
            self.pages.push(FoundPage {
                scene_episode,
                query: query.to_owned(),
                page,
                only,
            });
        }
        self.dropped.extend(ranking.dropped);
        for scored in ranking.candidates {
            let parsed = &scored.candidate.parsed;
            let [episode] = parsed.episodes.as_slice() else {
                self.unmapped_kept += 1;
                continue;
            };
            if parsed.season == Some(self.season) && only.is_none_or(|n| n == *episode) {
                let hash = &scored.candidate.row.hash;
                if let Some(at) = origins.get(hash)
                    && let std::collections::hash_map::Entry::Vacant(entry) =
                        self.page_of.entry(hash.clone())
                {
                    entry.insert(*at);
                    self.by_episode.entry(*episode).or_default().push(scored);
                }
            }
        }
    }

    async fn fetch_pages(&mut self, query: &str) -> Result<Vec<SearchPage>> {
        let request = SearchQuery::new(query, FileType::Video);
        let (pages, complete) =
            crate::easynews::search_window(&*self.app.deps.search, &request, SEARCH_PAGES).await?;
        self.incomplete |= !complete;
        Ok(pages)
    }

    pub(super) fn snapshot(self, series: &super::SeriesSession, aired: Vec<u32>) -> SeasonSession {
        let details = self
            .by_episode
            .values()
            .flatten()
            .map(|row| {
                (
                    row.candidate.row.hash.clone(),
                    (row.score, choice::breakdown(row)),
                )
            })
            .collect();
        SeasonSession {
            agent_steps: Vec::new(),
            agent_rules: Vec::new(),
            agent_banner: None,
            agent_provenance: HashMap::new(),
            agent_other_seasons: BTreeMap::new(),
            agent_other_sources: HashMap::new(),
            plan_advice: None,
            rules_margin: None,
            bar: series.bar(),
            plans: Vec::new(),
            searches: self.attempted.len(),
            banners: Vec::new(),
            ignored_clause: None,
            history_warning: None,
            failure: None,
            reading_reason: Some(series.reason.clone()),
            text: series.text.clone(),
            title: series.show.name.clone(),
            year: series.show.premiered_year,
            season: self.season,
            aired,
            show: Some(series.show.clone()),
            rows_by_episode: self.by_episode,
            auth: Authorisation::Asked,
            pages: self.pages,
            page_of: self.page_of,
            details,
            also_throwaway: BTreeSet::new(),
            incomplete: self.incomplete,
        }
    }
}

/// Advice for the close run, indexed in the resulting display order.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanAdvice {
    pub reasons: Vec<(usize, String)>,
    pub source: AdviceSource,
    pub run_len: usize,
}

impl PlanAdvice {
    pub fn reason(&self, index: usize) -> Option<&str> {
        self.reasons
            .iter()
            .find_map(|(rank, reason)| (*rank == index).then_some(reason.as_str()))
    }
}

/// The initial run in the same tier and strictly within the leading plan's score margin.
pub fn close_plans(plans: &[SeasonPlan], margin: f64, max: usize) -> std::ops::Range<usize> {
    let Some(first) = plans.first() else {
        return 0..0;
    };
    let count = plans
        .iter()
        .take(max)
        .take_while(|p| {
            p.tier == first.tier && (p.mean_score() - first.mean_score()).abs() < margin
        })
        .count();
    0..count
}

/// Order only the close run. A partial answer leaves unnamed plans in their rules order.
pub async fn advised_plans(
    llm: Option<&dyn LlmClient>,
    mut plans: Vec<SeasonPlan>,
    behaviour: &crate::config::BehaviourConfig,
    prefs: &super::VideoPrefs,
    bar: super::Bar,
) -> (Vec<SeasonPlan>, Option<PlanAdvice>) {
    let run = close_plans(&plans, behaviour.clear_winner_margin, behaviour.max_choices);
    let run_len = run.len();
    let Some(llm) = llm.filter(|_| run_len >= 2) else {
        return (plans, None);
    };
    let advice = match order_plans(llm, &plans[run.clone()], prefs, bar).await {
        Ok(answer) => {
            let mut priority = vec![usize::MAX; run_len];
            let mut reasons = Vec::with_capacity(answer.len());
            for (rank, (original, reason)) in answer.into_iter().enumerate() {
                priority[original] = rank;
                reasons.push((rank, reason));
            }
            let mut ordered: Vec<_> = plans.drain(run).enumerate().collect();
            ordered.sort_by_key(|(original, _)| priority[*original]);
            plans.splice(0..0, ordered.into_iter().map(|(_, plan)| plan));
            PlanAdvice {
                reasons,
                source: AdviceSource::Llm,
                run_len,
            }
        }
        Err(reason) => PlanAdvice {
            reasons: Vec::new(),
            source: AdviceSource::RulesOnly(reason),
            run_len,
        },
    };
    (plans, Some(advice))
}

#[cfg(test)]
pub(super) mod fd10;
