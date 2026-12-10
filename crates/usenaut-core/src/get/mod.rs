//! The `get` use case: search, rank, choose, download.
//!
//! [`Usenaut::start_get`] parses the request, searches and ranks, and hands back a [`Session`]
//! holding the shortlist. [`Usenaut::act`] applies what the user chooses. Nothing downloads
//! until a `Pick`, unless the caller pre-authorised it and the user's preference says "auto"
//! (see [`Authorisation`]). Adapters render the session and read the choice; nothing here
//! prints or prompts.

mod choice;
mod naming;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use crate::config::Config;
use crate::download::{
    CancelHandle, FetchRequest, FetchedFile, ProgressEvent, ProgressSink, SegmentOptions,
    SegmentedTransport, Transport,
};
use crate::easynews::{
    Clock, FileType, HttpsSearch, SearchBackend, SearchPage, SearchQuery, SystemClock,
    download_url, search_all,
};
use crate::error::{Error, Result};
use crate::history::{
    self, ChoiceRecord, DownloadRecord, History, MediaKind, PickedBy, PreviousDownload, ShownRow,
};
use crate::paths::expand_tilde;
use crate::prefs::VideoPrefs;
use crate::rank::{Ranking, Scored, rank};
use crate::request::{RequestKind, parse_request};
use crate::secrets::{EasynewsCredentials, Secrets};

pub use choice::{Action, State};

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
        home: PathBuf,
        overrides: DownloadOverrides,
    ) -> Result<Deps> {
        let clock = Arc::new(SystemClock::new());
        let options = SegmentOptions {
            segments: config.downloads.segments,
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

/// One `get` in progress.
pub struct Session {
    /// The page on show, at most `behaviour.max_choices` long.
    pub shortlist: Vec<Scored>,
    /// `Some(0)` when the first page's #1 is a clear winner.
    pub preselected: Option<usize>,
    /// Notices to show before the shortlist; none yet.
    pub banners: Vec<String>,
    pub state: State,
    /// The last `Explain`: a breakdown, then the nearest dropped rows.
    pub explanation: Option<Vec<String>>,
    /// An earlier download of the same movie, from history.
    pub previous: Option<PreviousDownload>,
    /// Why history could not be read or written, when it could not.
    pub history_warning: Option<String>,
    /// The user said yes to fetching again what history says was already downloaded.
    confirmed: bool,
    search: Found,
}

/// What the search found, kept to page through and to download from.
struct Found {
    text: String,
    title: String,
    year: Option<u16>,
    page: SearchPage,
    ranking: Ranking,
    offset: usize,
    /// Who said "go" for this get; history records it.
    auth: Authorisation,
}

impl Session {
    /// Put the page starting at `offset` on show.
    fn show(&mut self, offset: usize, size: usize) {
        let all = &self.search.ranking.candidates;
        self.search.offset = offset;
        self.shortlist = all.iter().skip(offset).take(size).cloned().collect();
    }
}

/// The use case.
pub struct Usenaut {
    config: Config,
    secrets: Secrets,
    prefs: VideoPrefs,
    deps: Deps,
    history: Option<History>,
}

impl Usenaut {
    pub fn new(config: Config, secrets: Secrets, prefs: VideoPrefs, deps: Deps) -> Usenaut {
        Usenaut {
            config,
            secrets,
            prefs,
            deps,
            history: None,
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

    /// Search for `text` and rank what comes back. Movies only for now: an episode or a
    /// season is `Error::Unsupported`, before any request.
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
    ) -> Result<Session> {
        let request = parse_request(text);
        if request.kind != RequestKind::Movie {
            return Err(Error::Unsupported {
                what: "TV is not supported yet".to_owned(),
            });
        }
        // The text goes to Easynews unchanged; the parsed request only filters and scores.
        let query = SearchQuery::new(text, FileType::Video);
        let page = search_all(&*self.deps.search, &query, SEARCH_PAGES).await?;
        let ranking = rank(&page.rows, &request, &self.prefs, &self.config.behaviour);

        let state = if page.rows.is_empty() {
            State::Failed("no results".to_owned())
        } else if ranking.candidates.is_empty() {
            State::Failed("no candidates passed the filter".to_owned())
        } else {
            State::Choosing
        };
        let preselected = (ranking.clear_winner && !ranking.candidates.is_empty()).then_some(0);
        let fetch_now = state == State::Choosing
            && choice::fetches_at_once(
                auth,
                self.config.behaviour.on_clear_winner,
                ranking.clear_winner,
            );
        let mut session = Session {
            shortlist: Vec::new(),
            preselected,
            banners: Vec::new(),
            state,
            explanation: None,
            previous: None,
            history_warning: None,
            confirmed: false,
            search: Found {
                text: text.to_owned(),
                title: naming::title_case(&request.title),
                year: request
                    .year
                    .or_else(|| naming::common_year(&page.rows, &request.title)),
                page,
                ranking,
                offset: 0,
                auth,
            },
        };
        session.show(0, self.page_size());
        if session.state == State::Choosing {
            self.look_up_previous(&mut session);
        }
        // An earlier download always asks first, whoever pre-authorised this one.
        if fetch_now && session.previous.is_none() {
            self.pick(&mut session, 0, PickedBy::Auto, progress).await?;
        }
        Ok(session)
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
            }
            Action::Pick(i) => self.pick(session, i, PickedBy::Typed, progress).await?,
            Action::PickVia(i, by) => self.pick(session, i, by, progress).await?,
            Action::ConfirmRedownload => session.confirmed = true,
        }
        Ok(())
    }

    /// Would this session's first pick be fetched at once, were it not for an earlier download
    /// that needs confirming? The same rule `start_get` applies, for an adapter that makes
    /// the pick itself once the user has confirmed.
    pub fn would_fetch_at_once(&self, session: &Session) -> bool {
        choice::fetches_at_once(
            session.search.auth,
            self.config.behaviour.on_clear_winner,
            session.search.ranking.clear_winner,
        )
    }

    /// Look the movie up in history, and note what was found (or why it could not be).
    fn look_up_previous(&self, session: &mut Session) {
        let Some(history) = &self.history else {
            return;
        };
        let found = &session.search;
        match history.previous_download(MediaKind::Movie, &found.title, found.year, None, None) {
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
            Ok(id) => Some(id),
            Err(e) => {
                session.history_warning = Some(e.to_string());
                None
            }
        };
        let row = &picked.candidate.row;
        let download = DownloadRecord {
            at,
            choice: choice_id,
            kind: MediaKind::Movie,
            title: found.title.clone(),
            year: found.year,
            season: None,
            episode: None,
            path: file.path.clone(),
            size: file.bytes,
            release: format!("{}{}", row.name, row.extension),
            group: picked.candidate.parsed.group.clone(),
            score: picked.score,
            breakdown: choice::breakdown(picked),
        };
        if let Err(e) = history.record_download(&download) {
            session.history_warning = Some(e.to_string());
        }
    }

    fn page_size(&self) -> usize {
        self.config.behaviour.max_choices.max(1)
    }

    /// Fetch `pick` to its Plex path. A refusal re-runs the search once for a fresh sig and
    /// retries once; a second refusal is `AuthExpired`.
    async fn fetch(
        &self,
        found: &Found,
        pick: &Scored,
        progress: ProgressSink,
    ) -> Result<FetchedFile> {
        let row = &pick.candidate.row;
        let root = expand_tilde(&self.config.downloads.movies, &self.deps.home);
        let mut target = naming::movie_target(
            &self.config.downloads.templates.movie,
            &root,
            &found.title,
            found.year,
            &row.extension,
        );
        target.file = naming::unused_name(&target.dir, &target.file);
        let progress = self.timed(progress);
        let request = |page: &SearchPage, row: &crate::easynews::Row| FetchRequest {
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
            .fetch(request(&found.page, row), progress.clone())
            .await
        {
            Err(Error::AuthOrStaleSig) => {}
            done => return done,
        }
        let query = SearchQuery::new(found.text.clone(), FileType::Video);
        let fresh = search_all(&*self.deps.search, &query, SEARCH_PAGES).await?;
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

/// A row of the shortlist as history keeps it.
fn shown_row(scored: &Scored) -> ShownRow {
    ShownRow {
        name: scored.candidate.row.name.clone(),
        score: scored.score,
    }
}
