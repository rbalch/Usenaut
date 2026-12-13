//! `usenaut search`: query Easynews, then rank the video rows against the user's prefs. With
//! `--raw`, and always for audio, the rows are printed as found.

use std::io::Write;
use std::sync::Arc;

use clap::{Args as ClapArgs, ValueEnum};
use usenaut_core::config::Config;
use usenaut_core::easynews::{FileType, HttpsSearch, Row, SearchQuery, search_all};
use usenaut_core::get::advised;
use usenaut_core::ladder::{self, Climb, LLM_OFFLINE, Provenance, StepReport};
use usenaut_core::llm::{self, Advice, LlmClient, RulesOnlyReason, Tripping};
use usenaut_core::metadata::FilmFacts;
use usenaut_core::metadata::tmdb::{Tmdb, TmdbSetup};
use usenaut_core::paths::{self, EnvLookup};
use usenaut_core::prefs::{Bar, VideoPrefs};
use usenaut_core::rank::{
    BarReport, Candidate, Ranking, Scored, bar_report, effective_bar, grade, rank,
    rank_archive_rows,
};
use usenaut_core::release::{ParsedName, parse};
use usenaut_core::request::{ParsedRequest, RequestKind, parse_request_llm, search_text};
use usenaut_core::secrets::Secrets;

use super::llm as ask_llm;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Kind {
    Video,
    Audio,
    /// RAR sets, one ranked line per set.
    Archive,
}

#[derive(Debug, ClapArgs)]
pub struct Args {
    /// The search text.
    #[arg(required = true, num_args = 1..)]
    text: Vec<String>,
    /// How many result pages to fetch at most.
    #[arg(long, default_value_t = 1)]
    pages: u32,
    /// What kind of file to look for.
    #[arg(long = "type", value_enum, default_value_t = Kind::Video)]
    kind: Kind,
    /// Print each candidate's score breakdown under its row.
    #[arg(long)]
    why: bool,
    /// Print the rows the filter dropped, with their reasons.
    #[arg(long)]
    dropped: bool,
    /// Print the raw, unranked rows (audio searches are always raw).
    #[arg(long)]
    raw: bool,
    /// Do not ask the LLM: parse the request and rank by the rules alone.
    #[arg(long)]
    no_llm: bool,
    /// The quality bar to report against: 2160p, 1080p or 720p. Beats "in 4k" in the request.
    #[arg(long, value_name = "BAR", value_parser = clap::value_parser!(Bar))]
    bar: Option<Bar>,
    /// Search a movie's own title only: do not try its other titles, the LLM's phrases or RAR
    /// sets when it is not found.
    #[arg(long)]
    no_dig: bool,
}

pub fn run(args: &Args, env: EnvLookup<'_>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if args.bar.is_some() && (args.raw || matches!(args.kind, Kind::Audio)) {
        // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
        let _ = writeln!(
            err,
            "usenaut: --bar cannot be used with --raw or --type audio: those print rows as found"
        );
        return 2;
    }
    match execute(args, env, out, err) {
        Ok(()) => 0,
        Err(message) => {
            // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
            let _ = writeln!(err, "usenaut: {message}");
            1
        }
    }
}

fn execute(
    args: &Args,
    env: EnvLookup<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), String> {
    let dir = paths::config_dir(env).map_err(|e| e.to_string())?;
    let config = Config::load(&dir).map_err(|e| e.to_string())?;
    let raw = args.raw || matches!(args.kind, Kind::Audio);
    // A bad prefs file is reported before any request is made.
    let prefs = if raw {
        None
    } else {
        Some(VideoPrefs::load(&dir).map_err(|e| e.to_string())?)
    };
    let secrets = Secrets::load(&dir, env).map_err(|e| e.to_string())?;
    let backend = HttpsSearch::new(&config.easynews.base_url, &secrets.easynews)
        .map_err(|e| e.to_string())?;
    let file_type = match args.kind {
        Kind::Video => FileType::Video,
        Kind::Audio => FileType::Audio,
        Kind::Archive => FileType::Archive,
    };
    let text = args.text.join(" ");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start the async runtime: {e}"))?;
    // `--raw` (and audio) searches the text as typed and asks no LLM.
    let (llm, ask) = ask_llm::client(&config.llm, raw || args.no_llm);
    let llm: Option<Arc<dyn LlmClient>> =
        llm.map(|inner| Arc::new(Tripping::new(inner)) as Arc<dyn LlmClient>);
    let parsed = if raw {
        None
    } else {
        Some(runtime.block_on(ask.during(err, parse_request_llm(&text, llm.as_deref()))))
    };
    if args.no_llm
        && let Some(clause) = parsed.as_ref().and_then(|p| p.ignored_clause.as_ref())
    {
        // Ignored on purpose: a broken stderr leaves nowhere to say so.
        let _ = writeln!(err, "ignored: {}", printable(clause));
    }
    let io_err = |e: std::io::Error| format!("cannot write output: {e}");
    let Some(prefs) = prefs else {
        let query = SearchQuery::new(text.clone(), file_type);
        let page = runtime
            .block_on(search_all(&backend, &query, args.pages.max(1)))
            .map_err(|e| e.to_string())?;
        if page.rows.is_empty() {
            writeln!(out, "no results").map_err(io_err)?;
            return Ok(());
        }
        for (i, row) in page.rows.iter().enumerate() {
            writeln!(out, "{}", format_row(&format!("{:>3}", i + 1), row, None)).map_err(io_err)?;
        }
        return writeln!(
            out,
            "{} rows (page {} of {})",
            page.rows.len(),
            page.page,
            page.num_pages
        )
        .map_err(io_err);
    };
    // What Easynews is sent is the title words; the parsed request filters and scores.
    let Some(parsed) = parsed else {
        return Ok(());
    };
    let bar = effective_bar(args.bar, &parsed.request, &prefs);
    // What the request's own reading says leads, ahead of the steps' lines; a failure that only
    // the search brings (the advice, the phrases) is added after them, before the rows.
    let early = banners_of(&parsed, None, &Found::none());
    write_banners(&early, out).map_err(io_err)?;
    let found = if parsed.request.kind == RequestKind::Movie && matches!(args.kind, Kind::Video) {
        let cx = MovieSearch {
            args,
            config: &config,
            secrets: &secrets,
            backend: &backend,
            runtime: &runtime,
            ask: &ask,
            llm: llm.as_deref(),
            parsed: &parsed,
            prefs: &prefs,
            bar,
            text: &text,
        };
        movie_search(&cx, out, err)?
    } else {
        let query = SearchQuery::new(search_text(&parsed.request), file_type);
        let page = runtime
            .block_on(search_all(&backend, &query, args.pages.max(1)))
            .map_err(|e| e.to_string())?;
        Found {
            ranking: if matches!(args.kind, Kind::Archive) {
                rank_archive_rows(&page.rows, &[], &parsed.request, &prefs, &config.behaviour)
            } else {
                rank(&page.rows, &parsed.request, &prefs, &config.behaviour)
            },
            page: (page.page, page.num_pages),
            nothing: page.rows.is_empty(),
            facts: None,
            climb: None,
            lookup_failure: None,
        }
    };
    if found.nothing {
        let late = banners_of(&parsed, None, &found);
        write_banners(&new_lines(&late, &early), out).map_err(io_err)?;
        writeln!(out, "no results").map_err(io_err)?;
        return Ok(());
    }
    let (ranking, advice) = runtime.block_on(ask.during(
        err,
        advised(
            llm.as_deref(),
            found.ranking.clone(),
            &config.behaviour,
            &prefs.weights,
        ),
    ));
    let late = banners_of(&parsed, advice.as_ref(), &found);
    write_banners(&new_lines(&late, &early), out).map_err(io_err)?;
    let film_runtime = found.facts.as_ref().and_then(|f| f.runtime_mins);
    let report = bar_report(&ranking, bar, &prefs, film_runtime);
    print_ranking(
        args,
        &ranking,
        &Graded {
            prefs: &prefs,
            report: &report,
            film_runtime,
            climb: found.climb.as_ref(),
        },
        advice.as_ref(),
        found.page,
        out,
    )
    .map_err(io_err)
}

/// The lines of `now` that `shown` does not have, in order.
fn new_lines(now: &[String], shown: &[String]) -> Vec<String> {
    now.iter().filter(|l| !shown.contains(l)).cloned().collect()
}

/// What a ranked search found.
struct Found {
    ranking: Ranking,
    /// The first search's last page fetched and its number of pages.
    page: (u32, u32),
    /// No search returned a row.
    nothing: bool,
    facts: Option<FilmFacts>,
    climb: Option<Climb>,
    /// Why the LLM could not suggest a film when TMDB had none of the typed name.
    lookup_failure: Option<RulesOnlyReason>,
}

impl Found {
    /// Nothing searched yet.
    fn none() -> Found {
        Found {
            ranking: Ranking {
                candidates: Vec::new(),
                dropped: Vec::new(),
                clear_winner: false,
            },
            page: (1, 1),
            nothing: true,
            facts: None,
            climb: None,
            lookup_failure: None,
        }
    }
}

/// What a movie search needs, gathered so the search is a function of its own.
struct MovieSearch<'a> {
    args: &'a Args,
    config: &'a Config,
    secrets: &'a Secrets,
    backend: &'a HttpsSearch,
    runtime: &'a tokio::runtime::Runtime,
    ask: &'a ask_llm::Ask,
    llm: Option<&'a dyn LlmClient>,
    parsed: &'a ParsedRequest,
    prefs: &'a VideoPrefs,
    bar: Bar,
    text: &'a str,
}

/// Look the film up (when there is a TMDB key), then climb the title ladder, saying each step
/// as it is reported. The lookup's banners come first, as `get` shows them: a film taken in
/// place of the one typed is never silent.
fn movie_search(
    cx: &MovieSearch<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Found, String> {
    let io_err = |e: std::io::Error| format!("cannot write output: {e}");
    let (runtime, ask, llm) = (cx.runtime, cx.ask, cx.llm);
    let tmdb = match Tmdb::new(
        &cx.config.metadata.tmdb_base_url,
        cx.secrets.tmdb_api_key.clone(),
    ) {
        Ok(tmdb) => Some(tmdb),
        Err(TmdbSetup::NotConfigured) => None,
        Err(TmdbSetup::Client(e)) => return Err(e.to_string()),
    };
    // A failed lookup says so and the climb goes on without facts.
    let mut facts = None;
    let mut lookup_failure = None;
    if let Some(tmdb) = &tmdb {
        let looked_up = runtime.block_on(ask.during(
            err,
            ladder::lookup_film_with(tmdb, llm, &cx.parsed.request, cx.text),
        ));
        match looked_up {
            Ok(lookup) => {
                write_banners(&lookup.banners, out).map_err(io_err)?;
                facts = lookup.facts;
                lookup_failure = lookup.llm_failure;
            }
            Err(e) => {
                writeln!(out, "metadata unavailable: {}", printable(&e.to_string()))
                    .map_err(io_err)?;
            }
        }
    }
    let bar = cx.bar;
    let case = ladder::Case {
        request: &cx.parsed.request,
        facts: facts.as_ref(),
        prefs: cx.prefs,
        behaviour: &cx.config.behaviour,
        bar,
        max_step: if cx.args.no_dig {
            ladder::Step::Title
        } else {
            ladder::Step::Archives
        },
    };
    let mut failed = None;
    let climbed = {
        let mut progress = |report: &StepReport| {
            if failed.is_none()
                && let Err(e) = writeln!(out, "{}", printable(&report.line(bar)))
            {
                failed = Some(e);
            }
        };
        runtime.block_on(ask.during(
            err,
            ladder::climb_with(
                cx.backend,
                llm,
                &case,
                cx.args.pages.max(1),
                None,
                &mut progress,
            ),
        ))
    }
    .map_err(|e| e.to_string())?;
    if let Some(e) = failed {
        return Err(io_err(e));
    }
    Ok(Found {
        ranking: climbed.ranking.clone(),
        page: climbed.page,
        nothing: climbed.provenance.is_empty(),
        facts,
        climb: Some(climbed),
        lookup_failure,
    })
}

/// The notices about the LLM: its first failure, whether in reading the request, in advising,
/// in suggesting a film or in suggesting phrases, then the request's notes.
fn banners_of(parsed: &ParsedRequest, advice: Option<&Advice>, found: &Found) -> Vec<String> {
    let mut lines = llm::banners(parsed, advice);
    let offline = found.climb.as_ref().is_some_and(|c| {
        c.steps
            .iter()
            .any(|s| s.skipped.as_deref() == Some(LLM_OFFLINE))
    });
    let failure = if offline {
        Some(RulesOnlyReason::Unreachable)
    } else {
        found.lookup_failure
    };
    if let Some(reason) = failure
        && !lines.iter().any(|l| l.starts_with("LLM "))
    {
        lines.splice(0..0, reason.banner(None));
    }
    lines
}

/// Notices about the LLM, before the rows.
fn write_banners(lines: &[String], out: &mut dyn Write) -> std::io::Result<()> {
    for line in lines {
        writeln!(out, "{}", printable(line))?;
    }
    Ok(())
}

/// What grades a row and what the bar report says.
struct Graded<'a> {
    prefs: &'a VideoPrefs,
    report: &'a BarReport,
    /// The film's runtime, which grades a row that carries none.
    film_runtime: Option<u32>,
    /// Where each row came from, for a movie search.
    climb: Option<&'a Climb>,
}

/// The ranked rows best first (`★` on a clear winner), each ending in its grade, then the bar
/// report and, as asked, each row's breakdown and the dropped rows with their reasons.
fn print_ranking(
    args: &Args,
    ranking: &Ranking,
    graded: &Graded<'_>,
    advice: Option<&Advice>,
    (page, pages): (u32, u32),
    out: &mut dyn Write,
) -> std::io::Result<()> {
    if ranking.candidates.is_empty() {
        writeln!(out, "no candidates passed the filter")?;
    }
    for (i, scored) in ranking.candidates.iter().enumerate() {
        let star = if i == 0 && ranking.clear_winner {
            '★'
        } else {
            ' '
        };
        let lead = format!("{:>3} {star} {:>4}", i + 1, scored.score);
        writeln!(
            out,
            "{}  [{}]",
            candidate_row(&lead, &scored.candidate),
            grade(&scored.candidate, graded.prefs, graded.film_runtime)
        )?;
        // Model output: shown as data, with control and format (Cf) characters replaced.
        if let Some(reason) = advice.and_then(|a| a.reason_for(i)) {
            writeln!(out, "      LLM: {}", printable(reason))?;
        }
        if let Some(why) = advice.and_then(|a| a.suspicious_for(i)) {
            writeln!(out, "      \u{26a0} suspicious: {}", printable(why))?;
        }
        let hash = &scored.candidate.row.hash;
        if graded.climb.is_some_and(|c| c.unchecked.contains(hash)) {
            writeln!(out, "      LLM phrase, runtime unchecked")?;
        }
        if args.why {
            write_breakdown(scored, out)?;
            if let Some(how) = graded.climb.and_then(|c| c.provenance.get(hash)) {
                let queries = match how {
                    Provenance::Archive { queries } => queries
                        .iter()
                        .map(|(q, _)| format!("\"{}\"", printable(q)))
                        .collect::<Vec<_>>()
                        .join(", "),
                    other => format!("\"{}\"", printable(other.query())),
                };
                writeln!(out, "      found by: {queries} ({})", how.kind())?;
            }
        }
    }
    for line in graded.report.lines() {
        writeln!(out, "{}", printable(&line))?;
    }
    if args.dropped {
        writeln!(out, "dropped:")?;
        for d in &ranking.dropped {
            let row = &d.candidate.row;
            // A set is named by the set, not by its first volume.
            let file = match &d.candidate.archive {
                Some(set) => printable(&set.name),
                None => format!("{}{}", printable(&row.name), printable(&row.extension)),
            };
            writeln!(out, "    {file}  [{}]", d.reasons.join(", "))?;
        }
    }
    writeln!(
        out,
        "{} ranked, {} dropped (page {page} of {pages})",
        ranking.candidates.len(),
        ranking.dropped.len()
    )
}

/// One ranked line, for `search` and `get` alike: a RAR set shows its set name, no resolution columns that archive rows
/// do not have, and its volume count.
pub(super) fn candidate_row(lead: &str, c: &Candidate) -> String {
    let Some(set) = &c.archive else {
        return format_row(lead, &c.row, c.resolution);
    };
    let mut row = c.row.clone();
    row.name.clone_from(&set.name);
    row.extension.clear();
    row.vcodec = None;
    row.alangs = None;
    format!(
        "{}  {} vols",
        format_row(lead, &row, c.resolution),
        set.volumes.len()
    )
}

/// One line per score component, then the total.
fn write_breakdown(scored: &Scored, out: &mut dyn Write) -> std::io::Result<()> {
    for p in &scored.parts {
        writeln!(
            out,
            "      {:+} {} {}",
            p.points,
            p.component,
            printable(&p.detail)
        )?;
    }
    writeln!(out, "      = {} total", scored.score)
}

/// Result names are untrusted: control characters (terminal escapes) and Unicode format
/// characters (bidi overrides that redraw a line backwards, zero-width joiners) are replaced.
pub(super) fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || is_format(c) {
                '?'
            } else {
                c
            }
        })
        .collect()
}

/// Matches Unicode 15.1 general category Cf, listed explicitly to avoid a dependency.
pub(crate) fn is_format(c: char) -> bool {
    matches!(u32::from(c),
        0x00AD
        | 0x0600..=0x0605
        | 0x061C
        | 0x06DD
        | 0x070F
        | 0x0890..=0x0891
        | 0x08E2
        | 0x180E
        | 0x200B..=0x200F
        | 0x202A..=0x202E
        | 0x2060..=0x2064
        | 0x2066..=0x206F
        | 0xFEFF
        | 0xFFF9..=0xFFFB
        | 0x110BD
        | 0x110CD
        | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3
        | 0x1D173..=0x1D17A
        | 0xE0001
        | 0xE0020..=0xE007F)
}

/// One result row after `lead`: the rank, and the score when ranked. `resolution` is the
/// merged candidate's (name tag, else width) when ranked; raw rows show the name's tag.
pub(super) fn format_row(lead: &str, row: &Row, resolution: Option<u16>) -> String {
    let gib = row.raw_size as f64 / (1024.0 * 1024.0 * 1024.0);
    let res = match (row.xres, row.yres) {
        (Some(x), Some(y)) => format!("{x}×{y}"),
        _ => "-".to_owned(),
    };
    let vcodec = row.vcodec.as_deref().map_or("-".to_owned(), printable);
    let langs = row
        .alangs
        .as_ref()
        .map_or("-".to_owned(), |l| printable(&l.join(",")));
    let parsed = parse(&row.name);
    let or_dash = |s: String| if s.is_empty() { "-".to_owned() } else { s };
    let tags = [
        resolution
            .or(parsed.resolution)
            .map(|r| format!("{r}p"))
            .unwrap_or_default(),
        parsed
            .codec
            .map(|c| c.as_str().to_owned())
            .unwrap_or_default(),
        parsed
            .source
            .map(|s| s.as_str().to_owned())
            .unwrap_or_default(),
        parsed.hdr.join(","),
        parsed.languages.join(","),
        parsed.group.clone().unwrap_or_default(),
    ]
    .map(|s| printable(&or_dash(s)))
    .join("  ");
    format!(
        "{lead}  {}{}  {tags}  {}  {gib:.1} GiB  {res}  {vcodec}  {langs}",
        printable(&row.name),
        printable(&row.extension),
        season_episode(&parsed)
    )
}

/// `S03E01`, `S03E01E02`, `S05` for a season with no episode, `E04` for an episode alone;
/// empty when the name carries neither.
fn season_episode(p: &ParsedName) -> String {
    let season = p.season.map(|s| format!("S{s:02}")).unwrap_or_default();
    let episodes: String = p.episodes.iter().map(|e| format!("E{e:02}")).collect();
    format!("{season}{episodes}")
}

#[cfg(test)]
mod printable_tests {
    use super::printable;

    #[test]
    fn a_right_to_left_override_is_neutralised() {
        assert_eq!(printable("\u{202E}4pm.exe"), "?4pm.exe");
    }

    #[test]
    fn invisible_format_characters_become_question_marks() {
        for c in ['\u{200B}', '\u{200E}', '\u{2066}', '\u{2069}', '\u{FEFF}'] {
            assert_eq!(printable(&format!("a{c}b")), "a?b", "U+{:04X}", c as u32);
        }
    }

    #[test]
    fn ordinary_text_is_unchanged_and_control_characters_still_become_question_marks() {
        assert_eq!(printable("Amélie 東京 🎬"), "Amélie 東京 🎬");
        assert_eq!(printable("a\u{1b}b"), "a?b");
    }
}
