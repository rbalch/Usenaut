//! `usenaut get`: search, rank, show a numbered shortlist, ask, download.
//!
//! This only prints and reads: the choice model, the download and the naming live in
//! `usenaut-core`. Nothing downloads without a `--pick`, a typed choice, or a `--yes` that
//! the user's `on_clear_winner = "auto"` preference honours.

mod desperate;

use std::cell::Cell;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::{Args as ClapArgs, ValueEnum};
use tokio::sync::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use usenaut_core::config::{Config, OnClearWinner, parse_rate};
use usenaut_core::download::{CancelHandle, ProgressEvent, ProgressSink};
use usenaut_core::easynews::FileType;
use usenaut_core::error::Error;
use usenaut_core::get::{
    Action, Authorisation, Deps, DownloadOverrides, SeasonReport, SeasonSession, Session, Started,
    State, Usenaut,
};
use usenaut_core::history::{History, PickedBy, PreviousDownload};
use usenaut_core::ladder::{Provenance, Step};
use usenaut_core::llm::Activity;
use usenaut_core::paths::{self, EnvLookup};
use usenaut_core::prefs::{Bar, VideoPrefs};
use usenaut_core::release::parse;
use usenaut_core::secrets::Secrets;

use super::llm::{self, Ask};
use super::search::{candidate_row, printable};

const REFUSAL: &str = "refusing to choose without a terminal: pass --pick N";
const REFUSAL_REDOWNLOAD: &str =
    "refusing to choose without a terminal: pass --pick N --redownload";
/// The exit code of `--pick` on something already downloaded, without `--redownload`.
const ALREADY_DOWNLOADED: i32 = 3;
/// The progress line is redrawn at most this often (the last event always draws).
const REDRAW: Duration = Duration::from_millis(100);
/// The progress view reads keys and redraws a held-back event this often.
const TICK: Duration = Duration::from_millis(50);

/// What `get` searches for.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum Kind {
    /// Video files, as they are.
    Video,
    /// RAR sets: downloaded, unpacked, and the volumes removed. Movies only.
    Archive,
}

#[derive(Debug, ClapArgs)]
pub struct Args {
    /// What to get, for example `dune part two`.
    #[arg(required = true, num_args = 1..)]
    pub(super) text: Vec<String>,
    /// Download this row of the shortlist without asking.
    #[arg(long, value_name = "N")]
    pub(super) pick: Option<usize>,
    /// Download #1 without asking, when `on_clear_winner = "auto"` and it is a clear winner.
    #[arg(long)]
    pub(super) yes: bool,
    /// Cap the download rate for this run, for example `5MB/s`; replaces `bandwidth_limit`.
    #[arg(long, value_name = "RATE")]
    pub(super) limit_rate: Option<String>,
    /// Fetch again something history says was already downloaded.
    #[arg(long)]
    pub(super) redownload: bool,
    /// Do not ask the LLM: parse the request and rank by the rules alone.
    #[arg(long)]
    pub(super) no_llm: bool,
    /// The quality bar to report against: 2160p, 1080p or 720p. Beats "in 4k" in the request;
    /// a season is planned as before.
    #[arg(long, value_name = "BAR", value_parser = clap::value_parser!(Bar))]
    pub(super) bar: Option<Bar>,
    /// What to search for: `video` files (the default) or RAR sets (`archive`), which are
    /// downloaded and unpacked; movies only.
    #[arg(long = "type", value_enum, default_value_t = Kind::Video)]
    pub(super) kind: Kind,
    /// Search the film's own title only: do not try its other titles, the LLM's phrases or RAR
    /// sets when it is not found.
    #[arg(long)]
    pub(super) no_dig: bool,
    /// Always ask with the numbered prompt, even on a terminal that could show the full-screen
    /// table.
    #[arg(long)]
    pub(super) plain: bool,
}

/// Settings `drive` reads: what the user's config says, and how to draw progress.
use usenaut_core::agent::{Answer, Question, StepRecord};

struct QuestionCall {
    question: Question,
    step: Option<StepRecord>,
    reply: tokio::sync::oneshot::Sender<Answer>,
}

struct TerminalQuestions(tokio::sync::mpsc::UnboundedSender<QuestionCall>);

impl TerminalQuestions {
    async fn request(&self, question: &Question, step: Option<StepRecord>) -> Answer {
        let (reply, rx) = tokio::sync::oneshot::channel();
        if self
            .0
            .send(QuestionCall {
                question: question.clone(),
                step,
                reply,
            })
            .is_err()
        {
            return Answer::Stop;
        }
        rx.await.unwrap_or(Answer::Stop)
    }
}

#[async_trait::async_trait]
impl usenaut_core::agent::Questions for TerminalQuestions {
    fn can_answer(&self) -> bool {
        !self.0.is_closed()
    }

    async fn ask(&self, question: &Question) -> Answer {
        self.request(question, None).await
    }

    async fn ask_step(&self, question: &Question, step: &StepRecord) -> Answer {
        self.request(question, Some(step.clone())).await
    }
}

/// Settings `drive` reads for a request.
struct Ctx {
    questions: Mutex<UnboundedReceiver<QuestionCall>>,
    printed_agent: Cell<bool>,
    agent: Mutex<UnboundedReceiver<usenaut_core::agent::Event>>,
    on_clear_winner: OnClearWinner,
    live: bool,
    /// Shows which job Inkling is doing while it waits.
    ask: Ask,
    /// Has the "history unavailable" line been printed? It is, at most once per run.
    history_noted: Cell<bool>,
    /// A search ran before the next visible choice. Its queued keys cannot pick.
    hidden_input: Cell<bool>,
    /// Input is a terminal: a prompt can be answered.
    input_is_tty: bool,
    /// Usenaut may take over the terminal for a full-screen choice.
    screen: bool,
    /// Ctrl-C asks a season not to start more episodes.
    cancel: CancelHandle,
    /// The stages of a RAR set (`volume 2 of 5`, `unpacking`), as the core reports them.
    notes: Mutex<UnboundedReceiver<String>>,
    /// The lines of the title ladder's steps, as the core reports them while it climbs.
    steps: Mutex<UnboundedReceiver<String>>,
    /// What the user typed after `get`, for the dock screen's header.
    typed: String,
    /// `[downloads] segments`, for the dock screen.
    segments: u32,
    /// The rate limit that applies, for the dock screen.
    rate_cap: Option<String>,
    /// The home directory, shown as `~` where a folder is under it.
    home: PathBuf,
}

impl Ctx {
    /// Print `usenaut: history unavailable: <reason>` unless a line already went out.
    fn note_history(&self, reason: &str, err: &mut dyn Write) {
        if !self.history_noted.replace(true) {
            // Ignored on purpose: a broken stderr leaves nowhere to say so.
            let _ = writeln!(err, "usenaut: history unavailable: {reason}");
        }
    }

    /// Print what went wrong with history in `session`, if anything has.
    fn note_session(&self, session: &Session, err: &mut dyn Write) {
        if let Some(reason) = &session.history_warning {
            self.note_history(reason, err);
        }
    }
}

/// Which of the standard streams are terminals.
#[derive(Debug, Clone, Copy)]
pub struct Terminals {
    /// Input is a terminal: a prompt can be answered.
    pub input: bool,
    /// Output is a terminal: the progress line can be redrawn in place.
    pub output: bool,
    /// Standard error is a terminal: Inkling activity can be redrawn in place.
    pub error: bool,
    /// The current column count of the terminal on standard error, when known.
    pub error_columns: fn() -> Option<u16>,
    /// Usenaut may take over this terminal: only `main` sets it, when both are terminals.
    pub screen: bool,
}

impl Terminals {
    pub(crate) fn error_width(self) -> Option<fn() -> Option<u16>> {
        self.error.then_some(self.error_columns)
    }
}

/// What ends the command early: the exit code, and the line for stderr.
struct Stop {
    code: i32,
    line: String,
}

impl Stop {
    /// An error from the app or the setup: `usenaut: <message>`, exit 1.
    fn failed(message: impl std::fmt::Display) -> Self {
        Stop {
            code: 1,
            // Names inside a message come from outside (a set's, a show's): printable.
            line: format!("usenaut: {}", printable(&message.to_string())),
        }
    }

    /// A usage error: exit 2.
    fn usage(line: impl Into<String>) -> Self {
        Stop {
            code: 2,
            line: line.into(),
        }
    }

    /// An error from the core. A download stopped by Ctrl-C is not a failure: it says how far
    /// it got and how to go on, and exits as a process killed by SIGINT does.
    fn from_error(e: Error) -> Self {
        match e {
            Error::Interrupted { bytes_done, total } => Stop {
                code: INTERRUPTED,
                line: format!(
                    "interrupted at {}% — run the same command again to resume",
                    percent(bytes_done, total)
                ),
            },
            // A show's name comes from outside: control and format (Cf) characters are replaced.
            other => Stop::failed(printable(&other.to_string())),
        }
    }
}

/// What the dock screen shows besides the progress itself.
#[derive(Debug, Clone, PartialEq)]
pub struct DockHeader {
    /// The command as typed: `get "<text>"`, through `printable`.
    pub command: String,
    pub facts: Option<String>,
    pub segments: u32,
    pub rate_cap: Option<String>,
    /// The folder the files land in, `~` for the home directory, no trailing `/`.
    pub landing: Option<String>,
}

/// `get "<text>"`, the command as the dock's header shows it.
fn dock_command(text: &str) -> String {
    format!("get \"{}\"", printable(text))
}

/// The limit that applies: `--limit-rate` when given, else `bandwidth_limit`.
fn rate_cap(flag: Option<&str>, configured: Option<&str>) -> Option<String> {
    flag.or(configured).map(str::to_owned)
}

/// `dir` with `home` shown as `~`, through `printable`, with no trailing `/`.
fn landing_text(dir: &std::path::Path, home: &std::path::Path) -> String {
    let under_home = if home.as_os_str().is_empty() {
        None
    } else {
        dir.strip_prefix(home).ok()
    };
    let shown = match under_home {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => dir.display().to_string(),
    };
    let trimmed = shown.trim_end_matches('/');
    printable(if trimmed.is_empty() { &shown } else { trimmed })
}

/// `<n> episodes · <plan summary>`, through `printable`.
fn season_facts(count: usize, summary: &str) -> String {
    let noun = if count == 1 { "episode" } else { "episodes" };
    format!("{count} {noun} · {}", printable(summary))
}

/// `★ <score> · <res> · <codec> · <source> · <size>` for row `index` of the page on show, with
/// the tokens the shortlist's rows show.
pub fn dock_facts(session: &Session, index: usize) -> Option<String> {
    let scored = session.shortlist.get(index)?;
    let cells = row_cells(&scored.candidate);
    Some(format!(
        "★ {} · {} · {} · {} · {}",
        scored.score,
        cells.resolution,
        cells.codec,
        cells.source,
        size_text(&scored.candidate)
    ))
}

/// The exit code of a download stopped by Ctrl-C: 128 + SIGINT.
const INTERRUPTED: i32 = 130;

/// `done` of `total` as a whole percent; 100 when there is nothing to fetch.
pub(crate) fn percent(done: u64, total: u64) -> u64 {
    done.saturating_mul(100).checked_div(total).unwrap_or(100)
}

pub fn run(
    args: &Args,
    env: EnvLookup<'_>,
    input: &mut dyn BufRead,
    terminals: Terminals,
    cancel: CancelHandle,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    match execute(args, env, input, terminals, cancel, out, err) {
        Ok(()) => 0,
        Err(stop) => {
            // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
            let _ = writeln!(err, "{}", stop.line);
            stop.code
        }
    }
}

fn execute(
    args: &Args,
    env: EnvLookup<'_>,
    input: &mut dyn BufRead,
    terminals: Terminals,
    cancel: CancelHandle,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Stop> {
    let bytes_per_sec = match &args.limit_rate {
        Some(text) => Some(parse_rate(text).ok_or_else(|| {
            Stop::usage(format!(
                "usenaut: --limit-rate {text:?} is not a rate such as 20MB/s"
            ))
        })?),
        None => None,
    };
    let dir = paths::config_dir(env).map_err(Stop::failed)?;
    let config = Config::load(&dir).map_err(Stop::failed)?;
    let prefs = VideoPrefs::load(&dir).map_err(Stop::failed)?;
    let secrets = Secrets::load(&dir, env).map_err(Stop::failed)?;
    // HOME matters only where a directory this command may use starts with `~`. Either one:
    // the LLM may read the request as the other kind than the rules would.
    let needs_home =
        config.downloads.movies.starts_with('~') || config.downloads.tv.starts_with('~');
    let home = match env("HOME").filter(|h| !h.is_empty()) {
        Some(h) => PathBuf::from(h),
        None if needs_home => {
            return Err(Stop::failed(
                "cannot find your home directory: HOME is not set",
            ));
        }
        None => PathBuf::new(),
    };
    let on_clear_winner = config.behaviour.on_clear_winner;
    let segments = config.downloads.segments;
    let cap = rate_cap(
        args.limit_rate.as_deref(),
        config.downloads.bandwidth_limit.as_deref(),
    );
    let shown_home = home.clone();
    let (llm, ask) = llm::client(&config.llm, args.no_llm, terminals.error_width());
    let deps = Deps::production(
        &config,
        &secrets.easynews,
        secrets.tmdb_api_key.clone(),
        home,
        DownloadOverrides {
            bytes_per_sec,
            cancel: cancel.clone(),
        },
        llm,
    )
    .map_err(Stop::failed)?;
    let (notes_tx, notes_rx) = unbounded_channel::<String>();
    let (steps_tx, steps_rx) = unbounded_channel::<String>();
    let (agent_tx, agent_rx) = unbounded_channel();
    let (question_tx, question_rx) = unbounded_channel();
    let file_type = match args.kind {
        Kind::Video => FileType::Video,
        Kind::Archive => FileType::Archive,
    };
    let app = Usenaut::new(config, secrets, prefs, deps)
        .with_bar(args.bar)
        .with_file_type(file_type)
        .with_max_step(if args.no_dig {
            Step::Title
        } else {
            Step::Archives
        })
        .with_notes(Arc::new(move |line| {
            // Ignored on purpose: the receiver only goes away when the command is over.
            let _ = notes_tx.send(line);
        }))
        .with_agent_events(Arc::new(move |event| {
            let _ = agent_tx.send(event);
        }))
        .with_step_notes(Arc::new(move |line| {
            // Ignored on purpose: the receiver only goes away when the command is over.
            let _ = steps_tx.send(printable(&line));
        }));
    let app = if terminals.input && !args.yes && args.pick.is_none() {
        app.with_questions(Arc::new(TerminalQuestions(question_tx)))
    } else {
        app
    };
    let ctx = Ctx {
        questions: Mutex::new(question_rx),
        printed_agent: Cell::new(false),
        agent: Mutex::new(agent_rx),
        on_clear_winner,
        // The in-place progress line is for a person watching a terminal.
        live: terminals.output,
        ask,
        history_noted: Cell::new(false),
        hidden_input: Cell::new(false),
        input_is_tty: terminals.input,
        screen: terminals.screen,
        cancel,
        notes: Mutex::new(notes_rx),
        steps: Mutex::new(steps_rx),
        typed: args.text.join(" "),
        segments,
        rate_cap: cap,
        home: shown_home,
    };
    // History is a convenience: without it `get` carries on, saying so once.
    let opened = paths::data_dir(env).and_then(|dir| History::open_in(&dir));
    let app = match opened {
        Ok(history) => app.with_history(history),
        Err(e) => {
            ctx.note_history(&e.to_string(), err);
            app
        }
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| Stop::failed(format!("cannot start the async runtime: {e}")))?;
    runtime.block_on(drive(&app, args, &ctx, input, out, err))
}

fn accepts_search_questions(input_is_tty: bool, pick: Option<usize>, yes: bool) -> bool {
    input_is_tty && pick.is_none() && !yes
}

async fn drive(
    app: &Usenaut,
    args: &Args,
    ctx: &Ctx,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Stop> {
    let input_is_tty = ctx.input_is_tty;
    let text = args.text.join(" ");
    // `--pick` is the explicit choice: it wins over `--yes`.
    let auth = if args.yes && args.pick.is_none() {
        Authorisation::PreAuthorised
    } else {
        Authorisation::Asked
    };
    let started = if accepts_search_questions(ctx.input_is_tty, args.pick, args.yes) {
        let plain = (!ctx.screen || args.plain).then_some((&mut *input, &mut *out));
        watch_search(
            ctx,
            err,
            plain,
            app.start_get(&text, auth, Arc::new(|_| {})),
        )
        .await?
    } else {
        ctx.ask
            .during_with(
                err,
                Some(&ctx.steps),
                with_progress_notes(out, ctx.live, Some(&ctx.notes), |sink| {
                    app.start_get(&text, auth, sink)
                }),
            )
            .await
    };
    let mut session = match started.map_err(Stop::from_error)? {
        Started::Stopped => {
            let _ = writeln!(out, "stopped: nothing searched");
            return Ok(());
        }
        Started::Single(session) => *session,
        Started::Series(series) => {
            return drive_series(app, args, ctx, &series, input, out, err).await;
        }
        Started::Season(season) => {
            let why = season.failure.clone();
            return match drive_season(app, args, ctx, *season, input, out, err).await? {
                SeasonEnd::Picked(report) => season_exit(&report),
                SeasonEnd::Skipped | SeasonEnd::BulkPicked => Ok(()),
                SeasonEnd::NoPlans => Err(Stop::failed(why.as_deref().unwrap_or("no results"))),
            };
        }
    };
    ctx.note_session(&session, err);
    if ctx.screen
        && !args.plain
        && args.pick.is_none()
        && !session.shortlist.is_empty()
        && let Some(banner) = &session.agent_banner
    {
        session.banners.push(banner.clone());
    }
    if args.no_llm
        && let Some(clause) = &session.ignored_clause
    {
        // Ignored on purpose: a broken stderr leaves nowhere to say so.
        let _ = writeln!(err, "ignored: {}", printable(clause));
    }

    if session.state != State::Choosing {
        // Fetched at once, or nothing to choose from.
        write_banners(&session, out);
        write_steps(&session, ctx, out);
        return finish(&session, out);
    }
    // What history says was fetched before. It always needs a "yes" of its own: `--yes`
    // never stands in for it, only `--redownload` or a typed `y` does.
    let earlier = session.previous.as_ref().map(earlier_line);
    if let Some(line) = &earlier {
        if args.pick.is_some() && !args.redownload {
            return Err(Stop {
                code: ALREADY_DOWNLOADED,
                line: format!("{line}; pass --redownload to fetch again"),
            });
        }
        // Ignored on purpose: a broken stderr leaves nowhere to say so.
        let _ = writeln!(err, "{line}");
    }
    if args.redownload {
        act(app, &mut session, Action::ConfirmRedownload).await?;
    }
    if args.yes && args.pick.is_none() {
        if earlier.is_some() && args.redownload && app.would_fetch_at_once(&session) {
            // `start_get` never fetches at once on a hit, so this is the pick it would have made.
            write_banners(&session, out);
            write_steps(&session, ctx, out);
            pick(app, &mut session, 0, PickedBy::Auto, ctx, out).await?;
            ctx.note_session(&session, err);
            return finish(&session, out);
        }
        let why = if earlier.is_some() && !args.redownload {
            "already downloaded (pass --redownload)"
        } else {
            match ctx.on_clear_winner {
                OnClearWinner::Ask => "on_clear_winner is \"ask\"",
                OnClearWinner::Auto => "there is no clear winner",
            }
        };
        // A swapped title or a pick below the bar says its own reason, as a banner, and that is
        // the only generic one; an earlier download is still said, since `--redownload` is
        // what the user must then pass.
        if !session.yes_explained() || (earlier.is_some() && !args.redownload) {
            let _ = writeln!(err, "usenaut: --yes ignored: {why}");
        }
    }
    let on_screen = ctx.screen && !args.plain && args.pick.is_none();
    write_banners(&session, out);
    write_steps(&session, ctx, out);
    if !on_screen {
        write_shortlist(&session, out);
    }

    if let Some(n) = args.pick {
        let shown = session.shortlist.len();
        if !(1..=shown).contains(&n) {
            return Err(Stop::usage(format!(
                "usenaut: --pick must be between 1 and {shown}"
            )));
        }
        pick(app, &mut session, n - 1, PickedBy::PickFlag, ctx, out).await?;
        ctx.note_session(&session, err);
        return finish(&session, out);
    }
    let asks_again = earlier.is_some() && !args.redownload;
    if !input_is_tty {
        return Err(Stop::usage(if asks_again {
            REFUSAL_REDOWNLOAD
        } else {
            REFUSAL
        }));
    }
    if asks_again {
        let again = if on_screen && let Some(line) = &earlier {
            let yes = confirm_on_screen(line)?;
            settle_again(app, &mut session, yes).await?;
            yes
        } else {
            confirmed_again(app, &mut session, input, out).await?
        };
        if !again {
            return finish(&session, out);
        }
    }
    if on_screen {
        screen_loop(app, &mut session, ctx, &text, out, err).await?;
    } else {
        prompt_loop(app, &mut session, input, ctx, out, err).await?;
    }
    finish(&session, out)
}

/// A season: show the plans, take a pick (never `--yes`: a season is not fetched at once),
/// download that plan and report each episode.
enum SeasonEnd {
    BulkPicked,
    Picked(SeasonReport),
    Skipped,
    NoPlans,
}

pub(super) fn write_series(
    series: &usenaut_core::get::SeriesSession,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    writeln!(out, "{}", printable(&series.reason))?;
    for banner in &series.banners {
        writeln!(out, "{}", printable(banner))?;
    }
    for row in &series.rows {
        let best = row
            .best
            .map_or_else(|| "—".to_owned(), |best| format!("{best}p"));
        let coverage = format!("{}/{}", row.found, row.aired);
        writeln!(
            out,
            "s{:02}  {:>3}  {coverage:>5}  {best:<5}  {}",
            row.season,
            row.aired,
            printable(&row.note)
        )?;
    }
    if let Some(line) = series.searched_line() {
        writeln!(out, "{}", printable(&line))?;
    }
    Ok(())
}

async fn drive_series(
    app: &Usenaut,
    args: &Args,
    ctx: &Ctx,
    series: &usenaut_core::get::SeriesSession,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Stop> {
    if args.pick.is_some() || args.yes {
        return Err(Stop::usage(format!(
            "pick a season first: usenaut \"{} sNN\"",
            printable(&series.show.name)
        )));
    }
    if args.no_llm
        && let Some(clause) = series.ignored_clause()
    {
        let _ = writeln!(err, "ignored: {}", printable(clause));
    }
    let on_screen = ctx.screen && !args.plain;
    if !on_screen {
        write_series(series, out).map_err(|e| Stop::failed(format!("cannot write output: {e}")))?;
        if !ctx.input_is_tty {
            return Err(Stop::usage(REFUSAL));
        }
    }
    let mut request_bulk = series.bulk_requested;
    let mut current = None;
    let mut model = crate::tui::series::SeriesModel::from_series(series, &ctx.typed);
    let mut selected = model.opening();
    let mut banner = None;
    loop {
        let series = current.as_deref().unwrap_or(series);
        let choice = if request_bulk {
            request_bulk = false;
            Some(SeriesChoice::Desperate)
        } else if on_screen {
            choose_series_on_screen(&model, &mut selected, banner.as_deref(), ctx)?
        } else {
            choose_series_plain(series, input, out, err)?
        };
        let n = match choice {
            None => return Ok(()),
            Some(SeriesChoice::Open(n)) => n,
            Some(SeriesChoice::Desperate) => {
                match desperate::choose(app, series, ctx, on_screen, input, out, err).await? {
                    desperate::BulkResult::Downloaded => return Ok(()),
                    desperate::BulkResult::Blocked(message) if on_screen => banner = Some(message),
                    desperate::BulkResult::Blocked(message) => {
                        let _ = writeln!(err, "{message}");
                    }
                    desperate::BulkResult::Back => {}
                }
                continue;
            }
        };
        let plain = (!on_screen).then_some((&mut *input, &mut *out));
        let next = watch_search(ctx, err, plain, app.open_series_result(series, n))
            .await?
            .map_err(Stop::from_error)?;
        let season = match next {
            Started::Season(season) => *season,
            Started::Series(new) => {
                model = crate::tui::series::SeriesModel::from_series(&new, &ctx.typed);
                selected = model.opening();
                banner = None;
                if !on_screen {
                    write_series(&new, out)
                        .map_err(|e| Stop::failed(format!("cannot write output: {e}")))?;
                }
                request_bulk = new.bulk_requested;
                current = Some(new);
                continue;
            }
            Started::Stopped | Started::Single(_) => return Ok(()),
        };
        match drive_season(app, args, ctx, season, input, out, err).await? {
            SeasonEnd::NoPlans => {
                let message = format!("s{n:02}: nothing to plan");
                if !on_screen {
                    let _ = writeln!(out, "{message}");
                }
                banner = Some(message);
            }
            SeasonEnd::Skipped => banner = None,
            SeasonEnd::BulkPicked => return Ok(()),
            SeasonEnd::Picked(report) => return season_exit(&report),
        }
    }
}

enum SeriesChoice {
    Open(u32),
    Desperate,
}

fn choose_series_plain(
    series: &usenaut_core::get::SeriesSession,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Option<SeriesChoice>, Stop> {
    loop {
        let _ = write!(out, "season? (number, D for desperate, or q) ");
        let _ = out.flush();
        let mut line = String::new();
        let read = input
            .read_line(&mut line)
            .map_err(|e| Stop::failed(format!("cannot read the answer: {e}")))?;
        if read == 0 || line.trim() == "q" {
            return Ok(None);
        }
        if line.trim() == "D" {
            return Ok(Some(SeriesChoice::Desperate));
        }
        if let Ok(n) = line.trim().parse::<u32>()
            && series.rows.iter().any(|row| row.season == n)
        {
            return Ok(Some(SeriesChoice::Open(n)));
        }
        let _ = writeln!(
            err,
            "usenaut: {} is not a season choice",
            printable(line.trim())
        );
    }
}

fn choose_series_on_screen(
    model: &crate::tui::series::SeriesModel,
    selected: &mut usize,
    banner: Option<&str>,
    ctx: &Ctx,
) -> Result<Option<SeriesChoice>, Stop> {
    use crate::tui::series::{SeriesOutcome, on_series_key, render_series};
    use ratatui::crossterm::event::{self, Event, KeyEventKind};

    let (mut terminal, _screen) = enter_screen()?;
    loop {
        terminal
            .draw(|frame| render_series(frame, model, *selected, banner))
            .map_err(on_terminal)?;
        finish_search_handoff(&ctx.hidden_input, read_pending_key)?;
        if let Event::Key(key) = event::read().map_err(on_terminal)?
            && key.kind != KeyEventKind::Release
        {
            match on_series_key(model, *selected, key) {
                SeriesOutcome::Move(to) => *selected = to,
                SeriesOutcome::Open(n) => return Ok(Some(SeriesChoice::Open(n))),
                SeriesOutcome::Desperate => return Ok(Some(SeriesChoice::Desperate)),
                SeriesOutcome::Quit => return Ok(None),
                SeriesOutcome::Ignored => {}
            }
        }
    }
}

async fn drive_season(
    app: &Usenaut,
    args: &Args,
    ctx: &Ctx,
    mut season: SeasonSession,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<SeasonEnd, Stop> {
    // The same gate as the shortlist's: the plans and banners then live on the screen only.
    let on_screen = ctx.screen && !args.plain && args.pick.is_none();
    if let Some(reason) = &season.history_warning {
        ctx.note_history(reason, err);
    }
    if args.no_llm
        && let Some(clause) = &season.ignored_clause
    {
        // Ignored on purpose: a broken stderr leaves nowhere to say so.
        let _ = writeln!(err, "ignored: {}", printable(clause));
    }
    if season.plans.is_empty() || !on_screen {
        for banner in season
            .reading_reason()
            .into_iter()
            .chain(season.banners.iter().map(String::as_str))
        {
            let _ = writeln!(out, "{}", printable(banner));
        }
    }
    if season.plans.is_empty() || !on_screen {
        let _ = write_agent(
            &season.agent_rules,
            if ctx.printed_agent.get() {
                &[]
            } else {
                &season.agent_steps
            },
            season.agent_banner.as_deref(),
            out,
        );
    }
    if on_screen && let Some(banner) = &season.agent_banner {
        season.banners.push(banner.clone());
    }
    if season.plans.is_empty() {
        return Ok(SeasonEnd::NoPlans);
    }
    if !on_screen {
        let _ = write_plans(&season, false, out);
    }
    if args.yes && args.pick.is_none() {
        let _ = writeln!(
            err,
            "usenaut: --yes ignored: a season is never fetched without a pick"
        );
    }

    let shown = season.plans.len();
    let mut held = None;
    let mut selection = 0;
    let (index, by) = loop {
        let choice = match args.pick {
            Some(n) if (1..=shown).contains(&n) => break (n - 1, PickedBy::PickFlag),
            Some(_) => {
                return Err(Stop::usage(format!(
                    "usenaut: --pick must be between 1 and {shown}"
                )));
            }
            None if on_screen => choose_plan_on_screen(&season, ctx, &mut selection)?,
            None if !ctx.input_is_tty => return Err(Stop::usage(REFUSAL)),
            None => season_prompt(&season, input, out, err)?,
        };
        match choice {
            None => {
                let _ = writeln!(out, "skipped");
                return Ok(SeasonEnd::Skipped);
            }
            Some(SeasonChoice::Pick(plan, screen)) => {
                held = screen;
                break (plan, PickedBy::Typed);
            }
            Some(SeasonChoice::Desperate) => {
                if on_screen {
                    ctx.hidden_input.set(true);
                }
                let result = if args.yes || args.pick.is_some() {
                    desperate::BulkResult::Blocked(
                        "bulk downloads need an interactive request without --yes or --pick".into(),
                    )
                } else {
                    match usenaut_core::get::SeriesSession::from_season(&season) {
                        Ok(series) => {
                            desperate::choose(app, &series, ctx, on_screen, input, out, err).await?
                        }
                        Err(error) => desperate::BulkResult::Blocked(printable(&error.to_string())),
                    }
                };
                match result {
                    desperate::BulkResult::Downloaded => return Ok(SeasonEnd::BulkPicked),
                    desperate::BulkResult::Blocked(message) if on_screen => {
                        if !season.banners.contains(&message) {
                            season.banners.push(message);
                        }
                    }
                    desperate::BulkResult::Blocked(message) => {
                        let _ = writeln!(err, "{message}");
                    }
                    desperate::BulkResult::Back => {}
                }
            }
        }
    };
    let report = match held {
        Some(held) => {
            let plan = &season.plans[index];
            let title = format!("{} — {}", args.text.join(" "), plan.summary);
            let fetching = season.fetch_count(index, args.redownload);
            let dock = DockHeader {
                command: dock_command(&ctx.typed),
                facts: Some(season_facts(fetching, &plan.summary)),
                segments: ctx.segments,
                rate_cap: ctx.rate_cap.clone(),
                landing: app
                    .season_destination(&season, index)
                    .map(|dir| landing_text(&dir, &ctx.home)),
            };
            with_progress_screen(
                held,
                title,
                dock,
                ctx,
                out,
                Waiting {
                    bytes: &[],
                    err: &mut std::io::sink(),
                },
                |sink| season.pick(index, by, args.redownload, app, sink, &ctx.cancel),
            )
            .await
        }
        None => {
            with_progress(out, ctx.live, |sink| {
                season.pick(index, by, args.redownload, app, sink, &ctx.cancel)
            })
            .await
        }
    }
    .map_err(Stop::from_error)?;
    if let Some(reason) = &report.history_warning {
        ctx.note_history(reason, err);
    }
    for line in report.lines() {
        let _ = writeln!(out, "{}", printable(&line));
    }
    Ok(SeasonEnd::Picked(report))
}

/// Show the season's plans full-screen and return the plan picked with the screen still up for
/// its progress, or `None` for a skip. Only an explicit pick (Enter or a digit) returns a plan:
/// moving, scrolling and `x` download nothing. Nothing is written to stderr while the screen is
/// up.
enum SeasonChoice {
    Pick(usize, Option<Held>),
    Desperate,
}

fn choose_plan_on_screen(
    season: &SeasonSession,
    ctx: &Ctx,
    selected: &mut usize,
) -> Result<Option<SeasonChoice>, Stop> {
    use crate::tui::season::{
        SeasonModel, SeasonOutcome, on_season_key, render_season, season_scroll_limit,
    };
    use ratatui::crossterm::event::{self, Event, KeyEventKind};

    let (mut terminal, _screen) = enter_screen()?;
    let mut model = SeasonModel::from_season(season);
    let mut scroll = 0;
    loop {
        // The drawn frame's size: what the scroll limit must be worked out from.
        let drawn = terminal
            .draw(|frame| render_season(frame, &model, *selected, scroll))
            .map_err(on_terminal)?
            .area;
        finish_search_handoff(&ctx.hidden_input, read_pending_key)?;
        let Event::Key(key) = event::read().map_err(on_terminal)? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match on_season_key(&model, *selected, scroll, key) {
            SeasonOutcome::Move(plan) => {
                *selected = plan;
                model.explanation = None;
                scroll = 0;
            }
            SeasonOutcome::Pick(plan) => {
                return Ok(Some(SeasonChoice::Pick(
                    plan,
                    Some(Held { terminal, _screen }),
                )));
            }
            SeasonOutcome::Explain(plan) => {
                model.explanation = match model.explanation {
                    Some(_) => None,
                    None => Some(season.explain(plan)),
                };
                scroll = 0;
            }
            SeasonOutcome::Scroll(to) => {
                // Not past what the pane, as drawn, can show: PgUp then moves what PgDn moved.
                scroll = to.min(season_scroll_limit(
                    &model,
                    *selected,
                    drawn.width,
                    drawn.height,
                ));
            }
            SeasonOutcome::Desperate => return Ok(Some(SeasonChoice::Desperate)),
            SeasonOutcome::Skip => return Ok(None),
            SeasonOutcome::Ignored => {}
        }
    }
}

/// How a season's report ends the command: Ctrl-C exits as a process killed by SIGINT does,
/// any failed episode exits 1, and anything else is a success.
fn season_exit(report: &SeasonReport) -> Result<(), Stop> {
    if report.interrupted {
        return Err(Stop {
            code: INTERRUPTED,
            line: "interrupted — run the same command again to resume".to_owned(),
        });
    }
    match report.failed() {
        0 => Ok(()),
        n => Err(Stop::failed(format!(
            "{n} episode{} failed",
            if n == 1 { "" } else { "s" }
        ))),
    }
}

/// The plans, numbered, as the rows of a shortlist are.
pub(super) fn write_agent(
    rules: &[usenaut_core::agent::StepRecord],
    steps: &[usenaut_core::agent::StepRecord],
    banner: Option<&str>,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    for step in rules {
        writeln!(out, "rules {}", printable(&step.rule_line()))?;
    }
    for step in steps {
        write_agent_step(step, out)?;
    }
    if let Some(banner) = banner {
        writeln!(out, "{}", printable(banner))?;
    }
    Ok(())
}

fn write_agent_step(
    step: &usenaut_core::agent::StepRecord,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    writeln!(out, "{}", printable(&step.line()))?;
    if step.mv.as_ref().is_some_and(|mv| {
        !matches!(
            mv,
            usenaut_core::agent::Move::Stop | usenaut_core::agent::Move::Ask
        )
    }) {
        writeln!(out, "  why: {}", printable(&step.reason))?;
    }
    if let Some(choice) = step.choice_line() {
        writeln!(out, "{}", printable(&choice))?;
    }
    Ok(())
}

fn read_pending_key() -> Result<Option<ratatui::crossterm::event::Event>, Stop> {
    use ratatui::crossterm::event;
    if event::poll(Duration::ZERO).map_err(on_terminal)? {
        event::read().map(Some).map_err(on_terminal)
    } else {
        Ok(None)
    }
}

/// Ignore keys pressed before the first choice frame is visible, except Ctrl-C.
fn drain_search_keys(
    mut next: impl FnMut() -> Result<Option<ratatui::crossterm::event::Event>, Stop>,
) -> Result<(), Stop> {
    use ratatui::crossterm::event::{Event, KeyEventKind};

    while let Some(event) = next()? {
        if let Event::Key(key) = event
            && key.kind != KeyEventKind::Release
            && crate::tui::progress::is_ctrl_c(&key)
        {
            return Err(Stop {
                code: INTERRUPTED,
                line: "search interrupted".into(),
            });
        }
    }
    Ok(())
}

fn finish_search_handoff(
    hidden_input: &Cell<bool>,
    next: impl FnMut() -> Result<Option<ratatui::crossterm::event::Event>, Stop>,
) -> Result<(), Stop> {
    if hidden_input.replace(false) {
        drain_search_keys(next)?;
    }
    Ok(())
}

fn update_search_model(
    model: &mut Option<crate::tui::inkling::InklingModel>,
    event: usenaut_core::agent::Event,
) -> bool {
    use crate::tui::inkling::InklingModel;
    use usenaut_core::agent::Event;

    match event {
        Event::Begin { header, rules, cap } => {
            *model = Some(InklingModel {
                header,
                rules,
                cap,
                steps: vec![],
                thinking: None,
            });
            return true;
        }
        Event::Step(step) => {
            if let Some(current) = model.as_mut() {
                if let Some(last) = current.steps.last_mut().filter(|last| last.n == step.n) {
                    *last = *step;
                } else {
                    current.steps.push(*step);
                }
            }
        }
        Event::End => {
            // The request can still ask for ranking advice. Keep the completed moves
            // and the protected screen until that work and the choice handoff finish.
            if let Some(current) = model.as_mut() {
                current.thinking = None;
            }
        }
    }
    false
}

fn update_search_activity(
    model: &mut crate::tui::inkling::InklingModel,
    activity: Option<&Activity>,
) {
    use crate::tui::{inkling::sonar_fact, thinking::Thinking};

    match activity {
        Some(Activity::Started(label)) => {
            model.thinking = Some(Thinking {
                label: label.clone(),
                started: Instant::now(),
                facts: model.steps.iter().rev().take(4).map(sonar_fact).collect(),
            })
        }
        Some(Activity::Finished) => model.thinking = None,
        None => {}
    }
}

#[cfg(test)]
#[test]
fn completed_search_shows_the_next_job_and_keeps_the_final_move()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::tui::inkling::render_inkling;
    use ratatui::{Terminal, backend::TestBackend};
    use usenaut_core::agent::{Event, Move, StepRecord};

    let mut model = None;
    assert!(update_search_model(
        &mut model,
        Event::Begin {
            header: "the test request".into(),
            rules: vec![],
            cap: 3,
        }
    ));
    assert!(!update_search_model(
        &mut model,
        Event::Step(Box::new(StepRecord {
            n: 2,
            mv: Some(Move::Stop),
            reason: "last move".into(),
            ..Default::default()
        }))
    ));
    assert!(!update_search_model(&mut model, Event::End));
    let model = model
        .as_mut()
        .ok_or("search screen disappeared before the next job")?;
    let job = Activity::Started("ranking 2 close releases".into());
    update_search_activity(model, Some(&job));
    let began = model
        .thinking
        .as_ref()
        .ok_or("missing thinking state")?
        .started;
    let mut terminal = Terminal::new(TestBackend::new(120, 18))?;
    terminal.draw(|frame| render_inkling(frame, model, began + Duration::from_secs(2)))?;
    let screen = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(screen.contains("last move"));
    assert!(screen.contains("ranking 2 close releases · 2 s"));
    Ok(())
}

fn plain_question(
    question: &usenaut_core::agent::Question,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    has_step: bool,
) -> std::io::Result<usenaut_core::agent::Answer> {
    use usenaut_core::agent::Answer;
    if !has_step {
        writeln!(out, "{}", printable(&question.text))?;
    }
    for (i, entry) in question.options.iter().enumerate() {
        let label = printable(&entry.text);
        if entry.backed_by.is_empty() {
            writeln!(out, "{}  {label}", i + 1)?;
        } else {
            writeln!(out, "{}  {label}  {}", i + 1, printable(&entry.backed_by))?;
        }
    }
    let mut line = Vec::new();
    loop {
        write!(out, "answer (1-{})? ", question.options.len())?;
        out.flush()?;
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(Answer::Stop);
        }
        let Ok(line) = std::str::from_utf8(&line) else {
            continue;
        };
        if line.trim().eq_ignore_ascii_case("q") {
            return Ok(Answer::Stop);
        }
        if let Some(i) = line
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            && let Some(entry) = question.options.get(i)
        {
            if entry.id == "stop" {
                return Ok(Answer::Stop);
            }
            if !has_step {
                writeln!(out, "you chose: {}", printable(&entry.text))?;
            }
            return Ok(Answer::Chose(i));
        }
    }
}

fn screen_question(
    terminal: &mut ratatui::DefaultTerminal,
    question: &usenaut_core::agent::Question,
    model: Option<&crate::tui::inkling::InklingModel>,
) -> Result<usenaut_core::agent::Answer, Stop> {
    use crate::tui::{
        ask::{AskOutcome, draw_ask, on_drawn_key},
        inkling::render_inkling,
    };
    use ratatui::crossterm::event::{self, Event};
    use usenaut_core::agent::Answer;
    drain_search_keys(read_pending_key)?;
    let mut selected = 0;
    loop {
        let mut visible = 0..0;
        let drawn_area = terminal
            .draw(|frame| {
                if let Some(model) = model {
                    render_inkling(frame, model, Instant::now());
                }
                visible = draw_ask(frame, question, selected);
            })
            .map_err(on_terminal)?
            .area;
        let Event::Key(key) = event::read().map_err(on_terminal)? else {
            continue;
        };
        if crate::tui::progress::is_ctrl_c(&key) {
            return Err(Stop {
                code: INTERRUPTED,
                line: "search interrupted".into(),
            });
        }
        let size = terminal.size().map_err(on_terminal)?;
        if question_frame_resized(size, drawn_area) {
            continue;
        }
        match on_drawn_key(question, selected, key, visible) {
            AskOutcome::Move(next) => selected = next,
            AskOutcome::Answer(i) => return Ok(Answer::Chose(i)),
            AskOutcome::Stop => return Ok(Answer::Stop),
            AskOutcome::Ignored => {}
        }
    }
}

fn question_frame_resized(size: ratatui::layout::Size, drawn: ratatui::layout::Rect) -> bool {
    size.width != drawn.width || size.height != drawn.height
}

async fn watch_search<T>(
    ctx: &Ctx,
    err: &mut dyn Write,
    mut plain: Option<(&mut (dyn BufRead + '_), &mut (dyn Write + '_))>,
    work: impl std::future::Future<Output = T>,
) -> Result<T, Stop> {
    use crate::tui::inkling::{InklingModel, render_inkling};
    use usenaut_core::agent::{Answer, Event};
    let mut events = ctx.agent.lock().await;
    let mut questions = ctx.questions.lock().await;
    let mut model: Option<InklingModel> = None;
    let mut screen = None;
    let interrupted = tokio::sync::Notify::new();
    let mut stop = None;
    ctx.printed_agent.set(false);
    let work = ctx
        .ask
        .during_search(err, Some(&ctx.steps), work, |activity| {
            while let Ok(event) = events.try_recv() {
                if ctx.printed_agent.get()
                    && let Some((_, out)) = plain.as_mut()
                    && let Event::Step(step) = &event
                {
                    let same = model
                        .as_ref()
                        .and_then(|model| model.steps.last())
                        .is_some_and(|last| last.n == step.n);
                    if same {
                        if let Some(line) = step.choice_line() {
                            let _ = writeln!(out, "{}", printable(&line));
                        }
                    } else {
                        let _ = write_agent_step(step, *out);
                    }
                }
                if update_search_model(&mut model, event) && plain.is_none() {
                    screen = enter_screen().ok();
                    if screen.is_some() {
                        ctx.hidden_input.set(true);
                    }
                }
            }
            if let Ok(QuestionCall {
                question,
                step,
                reply,
            }) = questions.try_recv()
            {
                let has_step = step.is_some();
                if let Some(step) = step
                    && let Some(model) = &mut model
                {
                    model.thinking = None;
                    model.steps.push(step.clone());
                    if ctx.printed_agent.get()
                        && let Some((_, out)) = plain.as_mut()
                    {
                        let _ = write_agent_step(&step, *out);
                    }
                }
                let result = if let Some((input, out)) = plain.as_mut() {
                    if has_step
                        && !ctx.printed_agent.replace(true)
                        && let Some(model) = &model
                    {
                        for step in &model.steps {
                            let _ = write_agent_step(step, *out);
                        }
                    }
                    plain_question(&question, *input, *out, has_step).map_err(on_terminal)
                } else {
                    if screen.is_none() {
                        screen = enter_screen().ok();
                        if screen.is_some() {
                            ctx.hidden_input.set(true);
                        }
                    }
                    screen.as_mut().map_or(Ok(Answer::Stop), |(terminal, _)| {
                        screen_question(terminal, &question, model.as_ref())
                    })
                };
                match result {
                    Ok(answer) => {
                        let _ = reply.send(answer);
                    }
                    Err(error) => {
                        stop = Some(error);
                        interrupted.notify_one();
                    }
                }
            }
            if screen.is_some()
                && stop.is_none()
                && let Err(error) = drain_search_keys(read_pending_key)
            {
                stop = Some(error);
                interrupted.notify_one();
            }
            if let Some((terminal, _)) = &mut screen {
                if let Some(model) = &mut model {
                    update_search_activity(model, activity);
                    let _ = terminal.draw(|frame| render_inkling(frame, model, Instant::now()));
                } else {
                    screen = None;
                }
            }
            screen.is_some()
        });
    let result = tokio::select! {
        done = work => Some(done),
        _ = interrupted.notified() => None,
    };
    if let Some(stop) = stop {
        return Err(stop);
    }
    if screen.is_some() {
        drain_search_keys(read_pending_key)?;
    }
    result.ok_or_else(|| Stop {
        code: INTERRUPTED,
        line: "search interrupted".into(),
    })
}

pub(super) fn write_plans(
    season: &SeasonSession,
    explain: bool,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    for (i, plan) in season.plans.iter().enumerate() {
        let notes = plan_notes(plan.already_have.len(), plan.missing.len());
        writeln!(out, "{:>3}  {}{notes}", i + 1, printable(&plan.summary))?;
        if let Some(reason) = season
            .plan_advice
            .as_ref()
            .and_then(|advice| advice.reason(i))
        {
            writeln!(out, "  inkling: {}", printable(reason))?;
        }
        if explain {
            for episode in &plan.episodes {
                if let Some(how) = season.agent_provenance.get(&episode.candidate.row.hash) {
                    writeln!(
                        out,
                        "      E{:02} found by: \"{}\" ({})",
                        episode.episode,
                        printable(how.query()),
                        how.kind()
                    )?;
                }
            }
            for line in season.explain(i) {
                writeln!(out, "      {}", printable(&line))?;
            }
        }
    }
    Ok(())
}

/// What a plan line says besides its summary: `  [3 already have, 1 missing]`, or nothing.
fn plan_notes(already_have: usize, missing: usize) -> String {
    let mut notes = Vec::new();
    if already_have > 0 {
        notes.push(format!("{already_have} already have"));
    }
    if missing > 0 {
        notes.push(format!("{missing} missing"));
    }
    if notes.is_empty() {
        String::new()
    } else {
        format!("  [{}]", notes.join(", "))
    }
}

/// Ask until the user picks a plan or skips (or the input ends, which skips). `x N` explains
/// plan N.
fn season_prompt(
    season: &SeasonSession,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Option<SeasonChoice>, Stop> {
    let shown = season.plans.len();
    let valid = |n: usize| (1..=shown).contains(&n);
    loop {
        let _ = write!(
            out,
            "Pick 1-{shown}, x N to explain, D for desperate, s to skip: "
        );
        let _ = out.flush();
        let mut line = String::new();
        let read = input
            .read_line(&mut line)
            .map_err(|e| Stop::failed(format!("cannot read the answer: {e}")))?;
        let answer = line.trim();
        if read == 0 || answer == "s" {
            return Ok(None);
        }
        if answer == "D" {
            return Ok(Some(SeasonChoice::Desperate));
        }
        if let Some(n) = answer.strip_prefix('x').and_then(|n| n.trim().parse().ok())
            && valid(n)
        {
            for line in season.explain(n - 1) {
                let _ = writeln!(out, "  {}", printable(&line));
            }
        } else if let Some(n) = answer.parse().ok().filter(|n| valid(*n)) {
            return Ok(Some(SeasonChoice::Pick(n - 1, None)));
        } else {
            let _ = writeln!(err, "usenaut: {answer:?} is not a choice");
        }
    }
}

/// `already downloaded on <date>: <path> (<release>)`, for the earlier download.
fn earlier_line(previous: &PreviousDownload) -> String {
    let date = previous.at.split_whitespace().next().unwrap_or("");
    format!(
        "already downloaded on {date}: {} ({})",
        previous.path.display(),
        printable(&previous.release)
    )
}

/// Ask whether to fetch again what was already downloaded. Only `y` says yes: anything else,
/// or the input ending, skips.
async fn confirmed_again(
    app: &Usenaut,
    session: &mut Session,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Result<bool, Stop> {
    let _ = write!(out, "Fetch it again? [y/N]: ");
    let _ = out.flush();
    let mut line = String::new();
    input
        .read_line(&mut line)
        .map_err(|e| Stop::failed(format!("cannot read the answer: {e}")))?;
    let yes = line.trim().eq_ignore_ascii_case("y");
    settle_again(app, session, yes).await?;
    Ok(yes)
}

/// Run what the answer to `Fetch it again?` means: confirm the redownload, or skip.
async fn settle_again(app: &Usenaut, session: &mut Session, yes: bool) -> Result<(), Stop> {
    let action = if yes {
        Action::ConfirmRedownload
    } else {
        Action::Skip
    };
    act(app, session, action).await
}

/// The `Fetch it again?` dialog on its own full-screen. Only `y` says yes; a resize or any
/// other non-key event redraws and reads again.
fn confirm_on_screen(earlier: &str) -> Result<bool, Stop> {
    use crate::tui::dialog::{Answer, answer_for, render_confirm};
    use ratatui::crossterm::event;

    let (mut terminal, _screen) = enter_screen()?;
    let lines = [earlier.to_owned()];
    loop {
        terminal
            .draw(|frame| render_confirm(frame, &lines))
            .map_err(on_terminal)?;
        if let Some(answer) = answer_for(&event::read().map_err(on_terminal)?) {
            return Ok(answer == Answer::Yes);
        }
    }
}

fn on_terminal(e: std::io::Error) -> Stop {
    Stop::failed(format!("cannot use the terminal: {e}"))
}

/// Take over the terminal; it is put back when the returned guard drops.
fn enter_screen() -> Result<(ratatui::DefaultTerminal, Screen), Stop> {
    let terminal = ratatui::try_init().map_err(|e| {
        // Raw mode may be on already: undo whatever got done.
        let _ = ratatui::try_restore();
        on_terminal(e)
    })?;
    Ok((terminal, Screen))
}

/// Remove `note` from `banners`: a note left by an earlier refine must not read as this one's.
fn forget_note(banners: &mut Vec<String>, note: &str) {
    banners.retain(|b| b != note);
}

/// Take `note` out of `banners` when it is there, to show it in one place only.
fn take_note(banners: &mut Vec<String>, note: &str) -> Option<String> {
    let before = banners.len();
    forget_note(banners, note);
    (banners.len() < before).then(|| note.to_owned())
}

/// What `r` at the prompt offers; shown once, before the first prompt.
const REFINE_HINT: &str = "(r TEXT narrows the list, for example: r no 4k, r under 10gb)";

/// The words after `r`, when the answer is `r` followed by some.
fn refine_text(answer: &str) -> Option<&str> {
    let rest = answer.strip_prefix('r')?;
    let text = rest.strip_prefix(char::is_whitespace)?.trim();
    (!text.is_empty()).then_some(text)
}

/// Ask until the user picks, skips or the input ends (which skips).
async fn prompt_loop(
    app: &Usenaut,
    session: &mut Session,
    input: &mut dyn BufRead,
    ctx: &Ctx,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Stop> {
    let mut hinted = false;
    while session.state == State::Choosing {
        let shown = session.shortlist.len();
        if !std::mem::replace(&mut hinted, true) {
            let _ = writeln!(out, "{REFINE_HINT}");
        }
        let enter = session
            .preselected
            .map_or(String::new(), |i| format!(" (Enter = {})", i + 1));
        let _ = write!(
            out,
            "Pick 1-{shown}{enter}, x N to explain, m for more, s to skip: "
        );
        let _ = out.flush();
        let mut line = String::new();
        let read = input
            .read_line(&mut line)
            .map_err(|e| Stop::failed(format!("cannot read the answer: {e}")))?;
        let answer = line.trim();
        let valid = |n: usize| (1..=shown).contains(&n);

        let action = if read == 0 || answer == "s" {
            Action::Skip
        } else if answer.is_empty() {
            match session.preselected {
                Some(i) => Action::PickVia(i, PickedBy::EnterOnPreselected),
                None => continue,
            }
        } else if answer == "m" {
            Action::More
        } else if let Some(text) = refine_text(answer) {
            Action::Refine(text.to_owned())
        } else if let Some(n) = answer.strip_prefix('x').and_then(|n| n.trim().parse().ok())
            && valid(n)
        {
            Action::Explain(n - 1)
        } else if let Some(n) = answer.parse().ok().filter(|n| valid(*n)) {
            Action::PickVia(n - 1, PickedBy::Typed)
        } else {
            let _ = writeln!(err, "usenaut: {answer:?} is not a choice");
            continue;
        };

        apply(app, session, action, ctx, out, err).await?;
    }
    Ok(())
}

/// The status line while a refine runs on the screen.
const REFINING: &str = "refining…";
/// What both front-ends say when `More` finds no other page.
const NO_MORE: &str = "no more candidates";

/// Show the next page. Whether it changed: the first row is a different release.
async fn more(app: &Usenaut, session: &mut Session) -> Result<bool, Stop> {
    let first = |s: &Session| s.shortlist.first().map(|c| c.candidate.row.hash.clone());
    let before = first(session);
    act(app, session, Action::More).await?;
    Ok(first(session) != before)
}

/// Run what the user chose, through the same code whether a prompt or the screen asked.
async fn apply(
    app: &Usenaut,
    session: &mut Session,
    action: Action,
    ctx: &Ctx,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Stop> {
    match action {
        Action::Pick(i) => pick(app, session, i, PickedBy::Typed, ctx, out).await?,
        Action::PickVia(i, by) => pick(app, session, i, by, ctx, out).await?,
        Action::More => {
            if more(app, session).await? {
                write_shortlist(session, out);
            } else {
                let _ = writeln!(out, "{NO_MORE}");
            }
        }
        Action::Explain(i) => {
            act(app, session, Action::Explain(i)).await?;
            for line in session.explanation.iter().flatten() {
                let _ = writeln!(out, "  {}", printable(line));
            }
        }
        Action::Skip => act(app, session, Action::Skip).await?,
        Action::ConfirmRedownload => act(app, session, Action::ConfirmRedownload).await?,
        Action::Refine(text) => {
            ctx.ask
                .during(err, act(app, session, Action::Refine(text)))
                .await?;
            if session.state == State::Choosing {
                write_banners(session, out);
                write_shortlist(session, out);
            }
        }
    }
    ctx.note_session(session, err);
    Ok(())
}

/// Choose on the full-screen table until the user picks or skips. A pick keeps the screen up
/// and the download shows its progress there; any other action leaves it first.
async fn screen_loop(
    app: &Usenaut,
    session: &mut Session,
    ctx: &Ctx,
    command: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Stop> {
    while session.state == State::Choosing {
        // What the screen may not print while it is up waits here until it is left.
        let mut deferred = Vec::new();
        let chosen = choose_on_screen(app, session, ctx, command, &mut deferred).await;
        // A pick keeps its screen up: what waited for it is written once it is gone.
        match chosen? {
            (Action::Pick(i), Some(held)) => {
                let wait = Waiting {
                    bytes: &deferred,
                    err: &mut *err,
                };
                pick_on_screen(app, session, (i, PickedBy::Typed), ctx, out, held, wait).await?;
                ctx.note_session(session, err);
            }
            (Action::PickVia(i, by), Some(held)) => {
                let wait = Waiting {
                    bytes: &deferred,
                    err: &mut *err,
                };
                pick_on_screen(app, session, (i, by), ctx, out, held, wait).await?;
                ctx.note_session(session, err);
            }
            (action, _) => {
                // Ignored on purpose: a broken stderr leaves nowhere to say so.
                let _ = err.write_all(&deferred);
                apply(app, session, action, ctx, out, err).await?;
            }
        }
    }
    Ok(())
}

/// Puts the terminal back on every way out of the screen, a panic included.
struct Screen;

/// A screen kept up past the choice that ended it, so the download it started can show its
/// progress on the same one. The terminal is put back when this drops.
struct Held {
    terminal: ratatui::DefaultTerminal,
    _screen: Screen,
}

/// What the screen could not write to stderr while it was up, and where it goes once it is gone.
struct Waiting<'a> {
    bytes: &'a [u8],
    err: &'a mut dyn Write,
}

/// What ends the choice on the shortlist screen: the action, and the screen when that action
/// is a pick, which goes on to download.
type Chosen = (Action, Option<Held>);

impl Drop for Screen {
    fn drop(&mut self) {
        ratatui::restore();
    }
}

fn update_refine_activity(
    thinking: &mut Option<crate::tui::thinking::Thinking>,
    activity: Option<&Activity>,
) -> bool {
    use crate::tui::thinking::Thinking;
    match activity {
        Some(Activity::Started(label)) => {
            *thinking = Some(Thinking {
                label: label.clone(),
                started: Instant::now(),
                facts: Vec::new(),
            });
        }
        Some(Activity::Finished) => *thinking = None,
        None if thinking.is_none() => return false,
        None => {}
    }
    true
}

/// Show the shortlist full-screen and return the action that ends the choice. Explain and More
/// run here, on the one screen, because they download nothing: the screen stays up, the cursor
/// stays put, and only the model is rebuilt. The panic hook ratatui installs restores the
/// terminal on a panic; the guard does on every other exit.
async fn choose_on_screen(
    app: &Usenaut,
    session: &mut Session,
    ctx: &Ctx,
    command: &str,
    deferred: &mut Vec<u8>,
) -> Result<Chosen, Stop> {
    use crate::tui::shortlist::{KeyOutcome, on_key, render, start};
    use ratatui::crossterm::event::{self, Event, KeyEventKind};

    let (mut terminal, _screen) = enter_screen()?;
    let mut model = shortlist_model(session, None, None, command);
    let mut state = start(&model);
    loop {
        let size = terminal
            .draw(|frame| render(frame, &model, &state))
            .map_err(on_terminal)?
            .area;
        let (width, height) = (size.width, size.height);
        // What on_key needs to know of the drawing: how tall the detail pane came out.
        state.pane = crate::tui::shortlist::pane_height(&model, &state, width, height);
        finish_search_handoff(&ctx.hidden_input, read_pending_key)?;
        let Event::Key(key) = event::read().map_err(on_terminal)? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        let outcome = on_key(&model, &state, key);
        if !matches!(outcome, KeyOutcome::Ignored) {
            model.status = None;
        }
        match outcome {
            KeyOutcome::Move(row) => {
                state.selected = row;
                state.explaining = false;
                state.scroll = 0;
            }
            KeyOutcome::View(next) => state = next,
            KeyOutcome::Act(Action::Explain(row)) => {
                act(app, session, Action::Explain(row)).await?;
                model = shortlist_model(session, Some(row), None, command);
                state.selected = row;
                state.explaining = true;
                state.scroll = 0;
                state.dropped_open = false;
                state.dropped_scroll = 0;
            }
            KeyOutcome::Act(Action::More) => {
                let status = (!more(app, session).await?).then(|| NO_MORE.to_owned());
                model = shortlist_model(session, None, status, command);
                state.selected = state.selected.min(model.rows.len().saturating_sub(1));
                state.explaining = false;
                state.scroll = 0;
                state.dropped_open = false;
                state.dropped_scroll = 0;
            }
            KeyOutcome::Act(Action::Refine(text)) => {
                // Nothing may write to stderr while the screen is up: the pane's status line is
                // the only indicator, and what the refine would print waits in `deferred`.
                state.refine = None;
                model.status = Some(REFINING.to_owned());
                terminal
                    .draw(|frame| render(frame, &model, &state))
                    .map_err(on_terminal)?;
                let note = usenaut_core::get::nothing_matched_note(&text);
                forget_note(&mut session.banners, &note);
                let mut redraw = Ok(());
                ctx.ask
                    .during_live(act(app, session, Action::Refine(text)), |activity| {
                        if !update_refine_activity(&mut model.thinking, activity) {
                            return;
                        }
                        if redraw.is_ok() {
                            redraw = terminal
                                .draw(|frame| render(frame, &model, &state))
                                .map(|_| ());
                        }
                    })
                    .await?;
                redraw.map_err(on_terminal)?;
                ctx.note_session(session, deferred);
                let status = take_note(&mut session.banners, &note);
                model = shortlist_model(session, None, status, command);
                state = start(&model);
            }
            KeyOutcome::Act(action) => {
                // A pick keeps the screen: the download shows its progress on it.
                let held = matches!(action, Action::Pick(_) | Action::PickVia(..))
                    .then_some(Held { terminal, _screen });
                return Ok((action, held));
            }
            KeyOutcome::Ignored => {}
        }
    }
}

/// An action with no progress to show.
async fn act(app: &Usenaut, session: &mut Session, action: Action) -> Result<(), Stop> {
    app.act(session, action, Arc::new(|_| {}))
        .await
        .map_err(Stop::failed)
}

/// Download row `index`, drawing the progress line.
async fn pick(
    app: &Usenaut,
    session: &mut Session,
    index: usize,
    by: PickedBy,
    ctx: &Ctx,
    out: &mut dyn Write,
) -> Result<(), Stop> {
    with_progress_notes(out, ctx.live, Some(&ctx.notes), |sink| {
        app.act(session, Action::PickVia(index, by), sink)
    })
    .await
    .map_err(Stop::from_error)
}

/// Download row `index` under the progress view, on the screen the pick was made on. The screen
/// is left before anything is printed.
async fn pick_on_screen(
    app: &Usenaut,
    session: &mut Session,
    (index, by): (usize, PickedBy),
    ctx: &Ctx,
    out: &mut dyn Write,
    held: Held,
    deferred: Waiting<'_>,
) -> Result<(), Stop> {
    let title = match session.shortlist.get(index) {
        Some(scored) => scored.candidate.name().to_owned(),
        None => String::new(),
    };
    let dock = DockHeader {
        command: dock_command(&ctx.typed),
        facts: dock_facts(session, index),
        segments: ctx.segments,
        rate_cap: ctx.rate_cap.clone(),
        landing: app
            .destination(session, index)
            .map(|dir| landing_text(&dir, &ctx.home)),
    };
    with_progress_screen(held, title, dock, ctx, out, deferred, |sink| {
        app.act(session, Action::PickVia(index, by), sink)
    })
    .await
    .map_err(Stop::from_error)
}

/// Run `work` under the progress view on `held`, and leave the screen before anything is
/// printed. The notes the core reports meanwhile (RAR stages and the like) are kept, and
/// printed on `out` in the order they came once the screen is gone. Nothing is written to
/// stdout or stderr while the screen is up.
///
/// Keys are read on a tick. Ctrl-C arrives as a key, not a SIGINT: the first, while a fetch is
/// running, cancels it as `main` does for the signal; any other leaves the screen and exits 130.
async fn with_progress_screen<T, F>(
    mut held: Held,
    title: String,
    dock: DockHeader,
    ctx: &Ctx,
    out: &mut dyn Write,
    deferred: Waiting<'_>,
    work: impl FnOnce(ProgressSink) -> F,
) -> T
where
    F: std::future::Future<Output = T>,
{
    use crate::tui::progress::{CtrlC, ProgressModel, is_ctrl_c, on_ctrl_c, render};
    use ratatui::crossterm::event::{self, Event};

    let (tx, mut rx) = unbounded_channel::<ProgressEvent>();
    // The only sender lives in the sink, which `work` owns: when it finishes the channel closes.
    let sink: ProgressSink = Arc::new(move |event| {
        // Ignored on purpose: the receiver only goes away once the work is over.
        let _ = tx.send(event);
    });
    let work = work(sink);
    tokio::pin!(work);
    let mut model = ProgressModel {
        title,
        event: None,
        stopping: false,
        command: dock.command,
        facts: dock.facts,
        segments: dock.segments,
        rate_cap: dock.rate_cap,
        landing: dock.landing,
    };
    let mut notes: Vec<String> = Vec::new();
    let mut tick = tokio::time::interval(TICK);
    // Drawing is best effort: a download in progress is never failed by the screen.
    let draw = |held: &mut Held, model: &ProgressModel| {
        let _ = held.terminal.draw(|frame| render(frame, model));
        Instant::now()
    };
    let mut last_drawn = draw(&mut held, &model);
    let mut dirty = false;
    let result = loop {
        tokio::select! {
            biased;
            result = &mut work => break result,
            Some(note) = next_note(Some(&ctx.notes)) => notes.push(note),
            Some(event) = rx.recv() => {
                let due = redraw_due(Some(last_drawn.elapsed()), &event);
                model.event = Some(event);
                if due {
                    last_drawn = draw(&mut held, &model);
                    dirty = false;
                } else {
                    dirty = true;
                }
            }
            _ = tick.tick() => {
                // A key the terminal cannot give is skipped: the screen never fails a download.
                while event::poll(Duration::ZERO).unwrap_or(false) {
                    match event::read() {
                        Ok(Event::Key(key)) if is_ctrl_c(&key) => {
                            match on_ctrl_c(ctx.cancel.is_armed(), ctx.cancel.is_cancelled()) {
                                CtrlC::Stop => {
                                    ctx.cancel.cancel();
                                    model.stopping = true;
                                    dirty = true;
                                }
                                CtrlC::Exit => {
                                    // The guard's drop does not run on exit.
                                    ratatui::restore();
                                    std::process::exit(INTERRUPTED);
                                }
                            }
                        }
                        Ok(Event::Resize(..)) => dirty = true,
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                if dirty && last_drawn.elapsed() >= REDRAW {
                    last_drawn = draw(&mut held, &model);
                    dirty = false;
                }
            }
        }
    };
    // What came in before the work ended still counts: the last event is always drawn.
    while let Ok(event) = rx.try_recv() {
        model.event = Some(event);
    }
    while let Ok(note) = ctx.notes.lock().await.try_recv() {
        notes.push(note);
    }
    draw(&mut held, &model);
    drop(held);
    // What the screen could not print while it was up: first, as it came before the download.
    // Ignored on purpose: a broken stderr leaves nowhere to say so.
    let _ = deferred.err.write_all(deferred.bytes);
    for note in &notes {
        let _ = writeln!(out, "{}", printable(note));
    }
    result
}

/// Report where the session ended. A fetch that failed already came back as an error; a
/// `Failed` state here means there was nothing to choose from.
fn finish(session: &Session, out: &mut dyn Write) -> Result<(), Stop> {
    match &session.state {
        State::Done(path) => {
            let bytes = std::fs::metadata(path)
                .map_err(|e| Stop::failed(format!("cannot read {}: {e}", path.display())))?
                .len();
            let _ = writeln!(out, "saved {} ({bytes} bytes)", path.display());
            Ok(())
        }
        State::Skipped => {
            let _ = writeln!(out, "skipped");
            Ok(())
        }
        State::Failed(reason) => Err(Stop::failed(reason)),
        State::Choosing => Ok(()),
    }
}

fn write_banners(session: &Session, out: &mut dyn Write) {
    let listing = session.listing();
    for banner in session.reading_reason().into_iter().chain(
        listing
            .lead
            .iter()
            .chain(&session.banners)
            .map(String::as_str),
    ) {
        let _ = writeln!(out, "{}", printable(banner));
    }
}

/// What each step of the title ladder found, once more, above the shortlist.
fn write_steps(session: &Session, ctx: &Ctx, out: &mut dyn Write) {
    let bar = session.bar_report().bar;
    for step in session.steps() {
        let _ = writeln!(out, "{}", printable(&step.line(bar)));
    }
    let _ = write_agent(
        &[],
        if ctx.printed_agent.get() {
            &[]
        } else {
            &session.agent_steps
        },
        session
            .agent_banner
            .as_deref()
            .filter(|banner| !session.banners.iter().any(|s| s == *banner)),
        out,
    );
}

/// The page on show as `search` prints its rows, each ending in its grade, with `▶` on the
/// preselected one, then what the whole ranking says about the quality bar.
fn write_shortlist(session: &Session, out: &mut dyn Write) {
    let grades = session.grades();
    for (i, scored) in session.shortlist.iter().enumerate() {
        let mark = if session.preselected == Some(i) {
            '▶'
        } else {
            ' '
        };
        let lead = format!("{:>3} {mark} {:>4}", i + 1, scored.score);
        let grade = grades.get(i).map_or(String::new(), |g| format!("  [{g}]"));
        let _ = writeln!(out, "{}{grade}", candidate_row(&lead, &scored.candidate));
        // Model output: shown as data, with control and format (Cf) characters replaced.
        if let Some(reason) = session.reason(i) {
            let _ = writeln!(out, "      LLM: {}", printable(reason));
        }
        if let Some(flag) = session.suspicious(i) {
            let _ = writeln!(out, "      \u{26a0} suspicious: {}", printable(flag));
        }
        // A row an LLM phrase found says so: with no runtime of its own, nothing vouches for it.
        if let Some(found) = found_by(session, i) {
            let _ = writeln!(out, "      {found}");
        }
    }
    for line in session.bar_report().lines() {
        let _ = writeln!(out, "{}", printable(&line));
    }
}

/// Run `work` with a progress sink. When `live`, one line is redrawn in place on `out` as
/// events arrive; otherwise only the final state is printed, as one plain line.
async fn with_progress<T, F>(
    out: &mut dyn Write,
    live: bool,
    work: impl FnOnce(ProgressSink) -> F,
) -> T
where
    F: std::future::Future<Output = T>,
{
    with_progress_notes(out, live, None, work).await
}

/// The next stage line the core reported, or never when there is nowhere they come from.
async fn next_note(notes: Option<&Mutex<UnboundedReceiver<String>>>) -> Option<String> {
    match notes {
        Some(cell) => cell.lock().await.recv().await,
        None => std::future::pending().await,
    }
}

/// As [`with_progress`], and every line `notes` yields while `work` runs is printed on a line
/// of its own, ahead of the progress that follows it.
async fn with_progress_notes<T, F>(
    out: &mut dyn Write,
    live: bool,
    notes: Option<&Mutex<UnboundedReceiver<String>>>,
    work: impl FnOnce(ProgressSink) -> F,
) -> T
where
    F: std::future::Future<Output = T>,
{
    let (tx, mut rx) = unbounded_channel::<ProgressEvent>();
    // The only sender lives in the sink, which `work` owns: when it finishes the channel
    // closes and the drawing loop ends.
    let sink: ProgressSink = Arc::new(move |event| {
        // Ignored on purpose: the receiver only goes away once the work is over.
        let _ = tx.send(event);
    });
    let drawing = async {
        // A progress line is on screen, not yet ended with a newline.
        let mut open = false;
        let mut last_drawn: Option<Instant> = None;
        let mut latest: Option<ProgressEvent> = None;
        loop {
            let event = tokio::select! {
                biased;
                Some(note) = next_note(notes) => {
                    let clear = if open { "\r\x1b[K" } else { "" };
                    let _ = writeln!(out, "{clear}{}", printable(&note));
                    open = false;
                    continue;
                }
                event = rx.recv() => event,
            };
            let Some(event) = event else {
                break;
            };
            if latest.is_none() && resumed(&event) {
                // Its own line, before any progress is drawn.
                let _ = writeln!(
                    out,
                    "resuming from {}%",
                    percent(event.bytes_done, event.total)
                );
            }
            if live && redraw_due(last_drawn.map(|t| t.elapsed()), &event) {
                let _ = write!(out, "\r{}\x1b[K", progress_line(&event));
                let _ = out.flush();
                open = true;
                last_drawn = Some(Instant::now());
            }
            latest = Some(event);
        }
        if let Some(cell) = notes {
            while let Ok(note) = cell.lock().await.try_recv() {
                let clear = if open { "\r\x1b[K" } else { "" };
                let _ = writeln!(out, "{clear}{}", printable(&note));
                open = false;
            }
        }
        if open {
            let _ = writeln!(out);
        } else if let (false, Some(event)) = (live, &latest) {
            let _ = writeln!(out, "{}", progress_line(event));
        }
    };
    let (result, ()) = tokio::join!(work(sink), drawing);
    result
}

/// Does the first event of a fetch say some of the file was already on disk?
fn resumed(first: &ProgressEvent) -> bool {
    0 < first.bytes_done && first.bytes_done < first.total
}

/// Is `event` drawn? The first one, any that comes `REDRAW` after the last drawn, and the
/// final one.
fn redraw_due(since_last_drawn: Option<Duration>, event: &ProgressEvent) -> bool {
    since_last_drawn.is_none_or(|t| t >= REDRAW) || event.bytes_done >= event.total
}

/// `12.3 MiB / 23.6 MiB (52%)  4.1 MiB/s`.
fn progress_line(event: &ProgressEvent) -> String {
    let percent = percent(event.bytes_done, event.total);
    format!(
        "{} / {} ({percent}%)  {}/s",
        human(event.bytes_done as f64),
        human(event.total as f64),
        human(event.bytes_per_sec)
    )
}

pub(crate) fn human(bytes: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

const LLM_UNCHECKED: &str = "LLM phrase, runtime unchecked";
const LLM_FOUND: &str = "found by an LLM phrase";

/// What found row `index`, in the words the plain prompt prints under it.
fn found_by(session: &Session, index: usize) -> Option<String> {
    if session.unchecked(index) {
        Some(LLM_UNCHECKED.to_owned())
    } else if matches!(session.provenance(index), Some(Provenance::LlmPhrase(_))) {
        Some(LLM_FOUND.to_owned())
    } else {
        None
    }
}

/// A candidate's name and extension as `candidate_row` prints them: a RAR set by its set name,
/// with no extension.
fn name_parts(c: &usenaut_core::rank::Candidate) -> (&str, &str) {
    match &c.archive {
        Some(set) => (set.name.as_str(), ""),
        None => (c.row.name.as_str(), c.row.extension.as_str()),
    }
}

/// The name a shortlist row and a dropped row show, through `printable`.
fn display_name(c: &usenaut_core::rank::Candidate) -> String {
    let (name, extension) = name_parts(c);
    format!("{}{}", printable(name), printable(extension))
}

/// The dig screen's model: the session's ladder steps, the rung that found row 1, and the
/// telemetry. Query texts and reasons go through `printable`.
pub fn dig_model(session: &Session) -> crate::tui::DigModel {
    let steps = printable_steps(session.steps());
    let surfaced = session.shortlist.first().map(|scored| {
        let cells = row_cells(&scored.candidate);
        let size = size_text(&scored.candidate);
        (
            display_name(&scored.candidate),
            scored.score,
            format!("{} · {} · {size}", cells.resolution, cells.codec),
        )
    });
    crate::tui::DigModel::build(
        &steps,
        session.provenance(0),
        session.bar_report(),
        session.dropped().len(),
        surfaced,
    )
}

/// A candidate's size as the shortlist shows it.
fn size_text(c: &usenaut_core::rank::Candidate) -> String {
    format!(
        "{:.1} GiB",
        c.row.raw_size as f64 / (1024.0 * 1024.0 * 1024.0)
    )
}

/// The ladder's reports with the texts a user or an Easynews name can reach made printable.
fn printable_steps(
    steps: &[usenaut_core::ladder::StepReport],
) -> Vec<usenaut_core::ladder::StepReport> {
    steps
        .iter()
        .map(|step| usenaut_core::ladder::StepReport {
            query: step.query.as_deref().map(printable),
            skipped: step.skipped.as_deref().map(printable),
            ..step.clone()
        })
        .collect()
}

/// The tokens a shortlist row shows beside its name, through `printable`: `-` when unknown.
struct RowCells {
    resolution: String,
    codec: String,
    source: String,
    group: String,
}

/// A candidate's name parsed once into its cells.
fn row_cells(c: &usenaut_core::rank::Candidate) -> RowCells {
    let parsed = parse(name_parts(c).0);
    let tag = |s: String| printable(&if s.is_empty() { "-".to_owned() } else { s });
    RowCells {
        resolution: tag(c
            .resolution
            .or(parsed.resolution)
            .map(|r| format!("{r}p"))
            .unwrap_or_default()),
        codec: tag(parsed
            .codec
            .map(|c| c.as_str().to_owned())
            .unwrap_or_default()),
        source: tag(parsed
            .source
            .map(|s| s.as_str().to_owned())
            .unwrap_or_default()),
        group: tag(parsed.group.unwrap_or_default()),
    }
}

/// The shortlist as the full-screen view shows it: each cell is the token the plain row
/// prints for the same field, through `printable`. `command` is what the user typed after
/// `get`; the header shows it quoted, with no flags.
pub fn shortlist_model(
    session: &Session,
    explained: Option<usize>,
    status: Option<String>,
    command: &str,
) -> crate::tui::ShortlistModel {
    let grades = session.grades();
    let report = session.bar_report();
    let rows = session
        .shortlist
        .iter()
        .enumerate()
        .map(|(i, scored)| {
            let c = &scored.candidate;
            let cells = row_cells(c);
            crate::tui::RowView {
                number: i + 1,
                score: scored.score,
                name: display_name(c),
                resolution: cells.resolution,
                codec: cells.codec,
                source: cells.source,
                group: cells.group,
                size: size_text(c),
                grade: grades.get(i).map_or(String::new(), ToString::to_string),
                reason: session.reason(i).map(printable),
                suspicious: session.suspicious(i).map(printable),
                found_by: found_by(session, i),
                parts: scored
                    .parts
                    .iter()
                    .map(|p| crate::tui::PartView {
                        component: printable(&p.component),
                        points: p.points,
                        detail: printable(&p.detail),
                    })
                    .collect(),
                size_bytes: c.row.raw_size,
                meets_bar: grades.get(i).is_some_and(|g| g.meets(report.bar)),
                preselected: session.preselected == Some(i),
                breakdown: if explained == Some(i) {
                    session
                        .explanation
                        .iter()
                        .flatten()
                        .map(|l| printable(l))
                        .collect()
                } else {
                    Vec::new()
                },
            }
        })
        .collect();
    crate::tui::ShortlistModel {
        rows,
        preselected: session.preselected,
        banners: session
            .reading_reason()
            .into_iter()
            .chain(
                session
                    .listing()
                    .lead
                    .iter()
                    .chain(&session.banners)
                    .map(String::as_str),
            )
            .map(printable)
            .collect(),
        report: report.lines().iter().map(|l| printable(l)).collect(),
        dig: dig_model(session),
        status: status.map(|s| printable(&s)),
        thinking: None,
        command: format!("get \"{}\"", printable(command)),
        bar: report.bar.to_string(),
        met: report.met,
        of: report.of,
        good_4k: report.good_4k.len(),
        dropped: session.dropped().len(),
        dropped_reasons: session
            .dropped_reasons()
            .into_iter()
            .map(|(reason, n)| (printable(&reason), n))
            .collect(),
        dropped_rows: session
            .dropped()
            .iter()
            .map(|d| crate::tui::DroppedView {
                name: display_name(&d.candidate),
                reasons: d.reasons.iter().map(|r| printable(r)).collect(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use usenaut_core::get::EpisodeOutcome;

    #[test]
    fn the_dock_command_is_the_typed_text_quoted_and_printable() {
        assert_eq!(dock_command("dune part two"), "get \"dune part two\"");
        assert_eq!(dock_command("a\u{202e}b\u{1b}c"), "get \"a?b?c\"");
    }

    #[test]
    fn the_cap_is_the_flag_when_given_else_the_configured_limit() {
        assert_eq!(
            rate_cap(Some("5MB/s"), Some("40MB/s")).as_deref(),
            Some("5MB/s")
        );
        assert_eq!(rate_cap(None, Some("40MB/s")).as_deref(), Some("40MB/s"));
        assert_eq!(rate_cap(Some("5MB/s"), None).as_deref(), Some("5MB/s"));
        assert_eq!(rate_cap(None, None), None);
    }

    #[test]
    fn the_landing_folder_shows_home_as_a_tilde_and_ends_without_a_slash() {
        let home = std::path::Path::new("/home/u");
        let show = |dir: &str| landing_text(std::path::Path::new(dir), home);
        assert_eq!(
            show("/home/u/Downloads/movies/X (2024)"),
            "~/Downloads/movies/X (2024)"
        );
        assert_eq!(
            show("/home/u/Downloads/movies/X (2024)/"),
            "~/Downloads/movies/X (2024)"
        );
        assert_eq!(show("/home/u"), "~");
        // Only whole path components are home.
        assert_eq!(show("/home/u2/x"), "/home/u2/x");
        assert_eq!(show("/tmp/m/X"), "/tmp/m/X");
        assert_eq!(show("/tmp/m/X (2024)/"), "/tmp/m/X (2024)");
        assert_eq!(show("/tmp/a\u{202e}b\u{1b}c"), "/tmp/a?b?c");
        // No home known: nothing is `~`.
        let none = landing_text(std::path::Path::new("/tmp/m"), std::path::Path::new(""));
        assert_eq!(none, "/tmp/m");
        assert_eq!(landing_text(std::path::Path::new("/"), home), "/");
    }

    #[test]
    fn the_season_facts_count_the_episodes_and_carry_the_plan_summary() {
        assert_eq!(
            season_facts(22, "22/22 from mmi DVD h264"),
            "22 episodes · 22/22 from mmi DVD h264"
        );
        assert_eq!(season_facts(1, "1/1 from x"), "1 episode · 1/1 from x");
        assert_eq!(season_facts(2, "a\u{202e}b"), "2 episodes · a?b");
    }

    #[test]
    fn a_step_query_and_a_skip_reason_are_made_printable() {
        let step = |query: Option<&str>, skipped: Option<&str>| usenaut_core::ladder::StepReport {
            step: "2b".to_owned(),
            query: query.map(str::to_owned),
            new_rows: 3,
            met: 1,
            skipped: skipped.map(str::to_owned),
            rescue: None,
        };
        let out = printable_steps(&[
            step(Some("q\u{202e}x\u{1b}[2J"), None),
            step(None, Some("why\u{202e}not")),
        ]);
        assert_eq!(out[0].query.as_deref(), Some("q?x?[2J"));
        assert_eq!(out[0].skipped, None);
        assert_eq!((out[0].new_rows, out[0].met), (3, 1));
        assert_eq!(out[1].skipped.as_deref(), Some("why?not"));
        assert_eq!(out[1].query, None);
    }

    #[test]
    fn a_note_from_an_earlier_refine_is_not_taken_for_this_ones() {
        let note = "nothing matched \"x\"; kept the list";
        let mut banners = vec!["other".to_owned(), note.to_owned()];
        // The refine ran and pushed nothing: the stale note was forgotten first.
        forget_note(&mut banners, note);
        assert_eq!(take_note(&mut banners, note), None);
        // The refine pushed it: it is taken, once, and no banner keeps it.
        banners.push(note.to_owned());
        assert_eq!(take_note(&mut banners, note), Some(note.to_owned()));
        assert_eq!(banners, vec!["other".to_owned()]);
    }

    fn event(done: u64, total: u64) -> ProgressEvent {
        ProgressEvent {
            bytes_done: done,
            total,
            bytes_per_sec: 2048.0,
            files: Vec::new(),
        }
    }

    #[test]
    fn a_show_name_in_an_error_is_printed_without_its_control_characters() {
        let hostile = "Evil\u{1b}[31m\u{7}Show\nnext";
        let errors = [
            Error::NoSuchEpisode {
                show: hostile.to_owned(),
                season: 1,
                episode: 9,
                first: 1,
                last: 2,
            },
            Error::NoSuchSeason {
                show: hostile.to_owned(),
                season: 9,
                first: 1,
                last: 2,
            },
            Error::NotAiredYet {
                show: hostile.to_owned(),
                season: 1,
                episode: 1,
                airs: None,
            },
        ];
        for e in errors {
            let stop = Stop::from_error(e);
            assert_eq!(stop.code, 1);
            assert!(!stop.line.chars().any(char::is_control), "{:?}", stop.line);
            assert!(stop.line.contains("Evil?[31m?Show?next"), "{:?}", stop.line);
        }
    }

    // governance: enforces DEC-1
    #[test]
    fn control_unpack_error_cleans_the_set_name() {
        let hostile = "cannot unpack \u{1b}[31mFilm\u{202E}: compressed";
        let stop = Stop::from_error(Error::Unsupported {
            what: hostile.to_owned(),
        });
        assert!(!stop.line.chars().any(char::is_control), "{:?}", stop.line);
        assert!(!stop.line.contains('\u{202E}'), "{:?}", stop.line);
        assert!(stop.line.contains("cannot unpack ?[31mFilm?: compressed"));
        // A failed download can send the message straight to Stop::failed.
        let stop = Stop::failed(hostile);
        assert_eq!(
            stop.line, "usenaut: cannot unpack ?[31mFilm?: compressed",
            "DEC-1: clean outside text with printable in cmd/get.rs Stop::failed"
        );
    }

    #[test]
    fn a_bidi_override_in_a_show_name_is_printed_neutralised() {
        let stop = Stop::from_error(Error::NoSuchSeason {
            show: "\u{202E}4pm.exe".to_owned(),
            season: 9,
            first: 1,
            last: 2,
        });
        assert!(stop.line.contains("?4pm.exe"), "{:?}", stop.line);
        assert!(!stop.line.contains('\u{202E}'), "{:?}", stop.line);
    }

    #[test]
    fn human_sizes_pick_the_largest_unit_under_1024() {
        assert_eq!(human(0.0), "0 B");
        assert_eq!(human(1023.0), "1023 B");
        assert_eq!(human(1024.0), "1.0 KiB");
        assert_eq!(human(1536.0), "1.5 KiB");
        assert_eq!(human(3.0 * 1024.0 * 1024.0), "3.0 MiB");
        assert_eq!(human(5.0 * 1024.0 * 1024.0 * 1024.0), "5.0 GiB");
        // TiB is the last unit: bigger numbers stay in it.
        assert_eq!(
            human(5000.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0),
            "5000.0 TiB"
        );
    }

    #[test]
    fn the_progress_line_shows_done_total_percent_and_rate() {
        assert_eq!(
            progress_line(&event(1024, 4096)),
            "1.0 KiB / 4.0 KiB (25%)  2.0 KiB/s"
        );
        assert!(progress_line(&event(0, 0)).contains("(100%)"));
        assert!(progress_line(&event(7, 7)).contains("(100%)"));
    }

    #[test]
    fn redraws_are_throttled_but_the_first_and_last_always_draw() {
        let mid = event(10, 100);
        assert!(redraw_due(None, &mid));
        assert!(!redraw_due(Some(Duration::from_millis(99)), &mid));
        assert!(redraw_due(Some(REDRAW), &mid));
        assert!(redraw_due(Some(Duration::ZERO), &event(100, 100)));
        assert!(!redraw_due(Some(Duration::ZERO), &event(99, 100)));
    }

    /// What `with_progress` writes when the work reports `events`.
    fn drawn(live: bool, events: Vec<ProgressEvent>) -> Result<String, Box<dyn std::error::Error>> {
        let runtime = tokio::runtime::Builder::new_current_thread().build()?;
        let mut out = Vec::new();
        runtime.block_on(with_progress(&mut out, live, |sink| async move {
            for e in events {
                sink(e);
            }
        }));
        Ok(String::from_utf8(out)?)
    }

    #[test]
    fn a_live_line_is_redrawn_in_place_and_ended_with_a_newline()
    -> Result<(), Box<dyn std::error::Error>> {
        let text = drawn(true, vec![event(0, 100), event(100, 100)])?;
        assert_eq!(
            text,
            format!(
                "\r{}\x1b[K\r{}\x1b[K\n",
                progress_line(&event(0, 100)),
                progress_line(&event(100, 100))
            )
        );
        Ok(())
    }

    #[test]
    fn without_a_terminal_only_the_final_state_is_one_plain_line()
    -> Result<(), Box<dyn std::error::Error>> {
        let text = drawn(false, vec![event(0, 100), event(50, 100), event(100, 100)])?;
        assert_eq!(text, format!("{}\n", progress_line(&event(100, 100))));
        assert_eq!(drawn(false, Vec::new())?, "");
        assert_eq!(drawn(true, Vec::new())?, "");
        Ok(())
    }

    #[test]
    fn a_first_event_part_way_in_prints_one_resuming_line_before_any_progress()
    -> Result<(), Box<dyn std::error::Error>> {
        let line = progress_line(&event(100, 400));
        let plain = drawn(
            false,
            vec![event(100, 400), event(250, 400), event(400, 400)],
        )?;
        assert_eq!(
            plain,
            format!("resuming from 25%\n{}\n", progress_line(&event(400, 400)))
        );
        let live = drawn(true, vec![event(100, 400), event(400, 400)])?;
        assert!(
            live.starts_with(&format!("resuming from 25%\n\r{line}\x1b[K")),
            "{live:?}"
        );
        assert_eq!(live.matches("resuming").count(), 1);
        Ok(())
    }

    #[test]
    fn a_first_event_at_the_start_or_the_end_is_not_a_resume()
    -> Result<(), Box<dyn std::error::Error>> {
        for first in [event(0, 400), event(400, 400), event(0, 0)] {
            assert!(!drawn(false, vec![first])?.contains("resuming"));
        }
        // Only the first event counts: a later one part way in is just progress.
        assert!(!drawn(false, vec![event(0, 400), event(100, 400)])?.contains("resuming"));
        assert!(resumed(&event(1, 400)) && resumed(&event(399, 400)));
        assert!(!resumed(&event(0, 400)) && !resumed(&event(400, 400)));
        Ok(())
    }

    fn report(episodes: Vec<(u32, EpisodeOutcome)>, interrupted: bool) -> SeasonReport {
        SeasonReport {
            episodes,
            interrupted,
            history_warning: None,
        }
    }

    #[test]
    fn a_plan_line_notes_what_history_has_and_what_is_missing() {
        assert_eq!(plan_notes(0, 0), "");
        assert_eq!(plan_notes(3, 0), "  [3 already have]");
        assert_eq!(plan_notes(0, 2), "  [2 missing]");
        assert_eq!(plan_notes(3, 2), "  [3 already have, 2 missing]");
    }

    #[test]
    fn a_season_exits_130_when_interrupted_1_when_an_episode_failed_and_0_otherwise() {
        let saved = EpisodeOutcome::Saved(PathBuf::from("a"));
        let failed = EpisodeOutcome::Failed("no".to_owned());
        let ok = report(
            vec![(1, saved.clone()), (2, EpisodeOutcome::AlreadyHave)],
            false,
        );
        assert!(season_exit(&ok).is_ok());

        let stop = season_exit(&report(
            vec![(1, saved.clone()), (2, failed.clone())],
            false,
        ))
        .err()
        .map(|s| (s.code, s.line));
        assert_eq!(stop, Some((1, "usenaut: 1 episode failed".to_owned())));
        let stop = season_exit(&report(vec![(1, failed.clone()), (2, failed)], false))
            .err()
            .map(|s| (s.code, s.line));
        assert_eq!(stop, Some((1, "usenaut: 2 episodes failed".to_owned())));

        // Ctrl-C wins over a failure, and says how to go on.
        let stop = season_exit(&report(
            vec![(1, saved), (2, EpisodeOutcome::NotStarted)],
            true,
        ))
        .err()
        .map(|s| (s.code, s.line));
        assert_eq!(
            stop,
            Some((
                130,
                "interrupted — run the same command again to resume".to_owned()
            ))
        );
    }

    #[test]
    fn an_interrupt_exits_130_with_the_percent_reached_and_any_other_error_exits_1() {
        let stop = Stop::from_error(Error::Interrupted {
            bytes_done: 3,
            total: 8,
        });
        assert_eq!(stop.code, 130);
        assert_eq!(
            stop.line,
            "interrupted at 37% — run the same command again to resume"
        );
        let stop = Stop::from_error(Error::AuthExpired);
        assert_eq!(stop.code, 1);
        assert!(stop.line.starts_with("usenaut: "), "{}", stop.line);
        assert_eq!(percent(0, 0), 100);
        assert_eq!(percent(1, 3), 33);
        // Huge numbers saturate instead of wrapping.
        assert_eq!(percent(u64::MAX, 1), u64::MAX);
    }
}

#[cfg(test)]
mod fd09 {
    use super::*;
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use ratatui::layout::{Rect, Size};

    #[test]
    fn only_interactive_requests_without_flags_wait_for_questions() {
        assert!(accepts_search_questions(true, None, false));
        assert!(!accepts_search_questions(false, None, false));
        assert!(!accepts_search_questions(true, Some(1), false));
        assert!(!accepts_search_questions(true, None, true));
    }

    #[test]
    fn stderr_width_is_available_only_on_a_terminal() {
        let mut tty = Terminals {
            input: false,
            output: false,
            error: true,
            error_columns: || Some(80),
            screen: false,
        };
        assert_eq!(tty.error_width().and_then(|width| width()), Some(80));
        tty.error = false;
        assert!(tty.error_width().is_none());
    }

    #[test]
    fn a_queued_ctrl_c_press_interrupts_the_handoff() {
        let hidden = Cell::new(true);
        let mut keys = [
            KeyEvent::new_with_kind(
                KeyCode::Char('c'),
                KeyModifiers::CONTROL,
                KeyEventKind::Release,
            ),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ]
        .into_iter()
        .map(Event::Key);
        let error = finish_search_handoff(&hidden, || Ok(keys.next())).err();
        assert_eq!(error.map(|stop| stop.code), Some(INTERRUPTED));
        assert!(!hidden.get());
        assert!(keys.next().is_none());
    }

    #[test]
    fn stale_question_frames_reject_either_dimension_change() {
        let drawn = Rect::new(0, 0, 80, 24);
        assert!(!question_frame_resized(Size::new(80, 24), drawn));
        assert!(question_frame_resized(Size::new(79, 24), drawn));
        assert!(question_frame_resized(Size::new(80, 23), drawn));
    }

    #[test]
    fn only_active_refine_ticks_cause_redraws() {
        let mut thinking = None;
        assert!(!update_refine_activity(&mut thinking, None));
        assert!(update_refine_activity(
            &mut thinking,
            Some(&Activity::Started("fixture".into()))
        ));
        assert!(update_refine_activity(&mut thinking, None));
        assert!(update_refine_activity(
            &mut thinking,
            Some(&Activity::Finished)
        ));
        assert!(!update_refine_activity(&mut thinking, None));
    }
}
