//! `usenaut search`: query Easynews, then rank the video rows against the user's prefs. With
//! `--raw`, and always for audio, the rows are printed as found.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Args as ClapArgs, ValueEnum};
use usenaut_core::config::Config;
use usenaut_core::easynews::{FileType, HttpsSearch, Row, SearchQuery, search_all};
use usenaut_core::get::{Authorisation, Deps, DownloadOverrides, Listing, Started, Usenaut};
use usenaut_core::ladder::{Provenance, Step};
use usenaut_core::llm::Advice;
use usenaut_core::paths::{self, EnvLookup};
use usenaut_core::prefs::{Bar, VideoPrefs};
use usenaut_core::rank::{BarReport, Candidate, Scored};
use usenaut_core::release::{ParsedName, parse};
use usenaut_core::secrets::Secrets;

use super::{get, llm};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum Kind {
    Video,
    Audio,
    /// RAR sets, one ranked line per set.
    Archive,
}

#[derive(Debug, ClapArgs)]
pub struct Args {
    /// The search text.
    #[arg(required = true, num_args = 1..)]
    pub(super) text: Vec<String>,
    /// How many result pages to fetch at most.
    #[arg(long, default_value_t = 1)]
    pub(super) pages: u32,
    /// What kind of file to look for.
    #[arg(long = "type", value_enum, default_value_t = Kind::Video)]
    pub(super) kind: Kind,
    /// Print each candidate's score breakdown under its row.
    #[arg(long)]
    pub(super) why: bool,
    /// Print the rows the filter dropped, with their reasons.
    #[arg(long)]
    pub(super) dropped: bool,
    /// Print the raw, unranked rows (audio searches are always raw).
    #[arg(long)]
    pub(super) raw: bool,
    /// Do not ask the LLM: parse the request and rank by the rules alone.
    #[arg(long)]
    pub(super) no_llm: bool,
    /// The quality bar to report against: 2160p, 1080p or 720p. Beats "in 4k" in the request.
    #[arg(long, value_name = "BAR", value_parser = clap::value_parser!(Bar))]
    pub(super) bar: Option<Bar>,
    /// Search a movie's own title only: do not try its other titles, the LLM's phrases or RAR
    /// sets when it is not found.
    #[arg(long)]
    pub(super) no_dig: bool,
    /// Accepted for parity with the bare command. Listings always print plain text.
    #[arg(long = "plain", hide = true)]
    pub(super) plain: bool,
}

pub fn run(
    args: &Args,
    env: EnvLookup<'_>,
    terminals: get::Terminals,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if args.bar.is_some() && (args.raw || matches!(args.kind, Kind::Audio)) {
        // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
        let _ = writeln!(
            err,
            "usenaut: --bar cannot be used with --raw or --type audio: those print rows as found"
        );
        return 2;
    }
    match execute(args, env, terminals, out, err) {
        Ok(()) => 0,
        Err(message) => {
            // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
            let _ = writeln!(err, "usenaut: {}", printable(&message));
            1
        }
    }
}

fn execute(
    args: &Args,
    env: EnvLookup<'_>,
    terminals: get::Terminals,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), String> {
    let dir = paths::config_dir(env).map_err(|e| e.to_string())?;
    let config = Config::load(&dir).map_err(|e| e.to_string())?;
    let raw = args.raw || matches!(args.kind, Kind::Audio);
    let prefs = (!raw)
        .then(|| VideoPrefs::load(&dir))
        .transpose()
        .map_err(|e| e.to_string())?;
    let secrets = Secrets::load(&dir, env).map_err(|e| e.to_string())?;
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
    let io_err = |e: std::io::Error| format!("cannot write output: {e}");
    let Some(prefs) = prefs else {
        let backend = HttpsSearch::new(&config.easynews.base_url, &secrets.easynews)
            .map_err(|e| e.to_string())?;
        let query = SearchQuery::new(text, file_type);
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
    let (llm, ask) = llm::client(&config.llm, args.no_llm, terminals.error_width());
    let deps = Deps::production(
        &config,
        &secrets.easynews,
        secrets.tmdb_api_key.clone(),
        PathBuf::new(),
        DownloadOverrides::default(),
        llm,
    )
    .map_err(|e| e.to_string())?;
    let app = Usenaut::new(config, secrets, prefs, deps)
        .with_series_history_dir(paths::data_dir(env).ok())
        .with_bar(args.bar)
        .with_file_type(file_type)
        .with_pages(args.pages)
        .with_max_step(if args.no_dig {
            Step::Title
        } else {
            Step::Archives
        });
    let started = runtime
        .block_on(ask.during(
            err,
            app.start_get(&text, Authorisation::Asked, Arc::new(|_| {})),
        ))
        .map_err(|e| e.to_string())?;
    let ignored = match &started {
        Started::Single(session) => session.ignored_clause.as_deref(),
        Started::Series(series) => series.ignored_clause(),
        Started::Season(season) => season.ignored_clause.as_deref(),
    };
    if args.no_llm
        && let Some(clause) = ignored
    {
        let _ = writeln!(err, "ignored: {}", printable(clause));
    }
    if let Some(reason) = match &started {
        Started::Single(session) => session.reading_reason(),
        Started::Series(_) => None,
        Started::Season(season) => season.reading_reason(),
    } {
        writeln!(out, "{}", printable(reason)).map_err(io_err)?;
    }
    match started {
        Started::Series(series) => get::write_series(&series, out).map_err(io_err),
        Started::Single(session) => {
            let listing = session.listing();
            for line in listing.lead.iter().chain(listing.before_steps) {
                writeln!(out, "{}", printable(line)).map_err(io_err)?;
            }
            let report = session.bar_report();
            for step in session.steps() {
                writeln!(out, "{}", printable(&step.line(report.bar))).map_err(io_err)?;
            }
            get::write_agent(
                &[],
                &session.agent_steps,
                session.agent_banner.as_deref(),
                out,
            )
            .map_err(io_err)?;
            if let Some(line) = listing.after_steps {
                writeln!(out, "{}", printable(line)).map_err(io_err)?;
            }
            if listing.nothing_found {
                return writeln!(out, "no results").map_err(io_err);
            }
            print_ranking(args, &listing, report, session.advice.as_ref(), out).map_err(io_err)
        }
        Started::Season(season) => {
            for line in &season.banners {
                writeln!(out, "{}", printable(line)).map_err(io_err)?;
            }
            if season.plans.is_empty() {
                writeln!(
                    out,
                    "{}",
                    printable(season.failure.as_deref().unwrap_or("no results"))
                )
                .map_err(io_err)?;
            }
            get::write_plans(&season, true, out).map_err(io_err)?;
            get::write_agent(
                &season.agent_rules,
                &season.agent_steps,
                season.agent_banner.as_deref(),
                out,
            )
            .map_err(io_err)
        }
    }
}

/// The ranked rows best first (`★` on a clear winner), each ending in its grade, then the bar
/// report and, as asked, each row's breakdown and the dropped rows with their reasons.
fn print_ranking(
    args: &Args,
    listing: &Listing<'_>,
    report: &BarReport,
    advice: Option<&Advice>,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    let ranking = listing.ranking;
    if ranking.candidates.is_empty() {
        writeln!(out, "no candidates passed the filter")?;
    }
    for (i, (scored, grade)) in ranking.candidates.iter().zip(listing.grades).enumerate() {
        let star = if i == 0 && ranking.clear_winner {
            '★'
        } else {
            ' '
        };
        let lead = format!("{:>3} {star} {:>4}", i + 1, scored.score);
        writeln!(
            out,
            "{}  [{grade}]",
            candidate_row(&lead, &scored.candidate)
        )?;
        // Model output: shown as data, with control and format (Cf) characters replaced.
        if let Some(reason) = advice.and_then(|a| a.reason_for(i)) {
            writeln!(out, "      LLM: {}", printable(reason))?;
        }
        if let Some(why) = advice.and_then(|a| a.suspicious_for(i)) {
            writeln!(out, "      \u{26a0} suspicious: {}", printable(why))?;
        }
        let hash = &scored.candidate.row.hash;
        if listing.climb.is_some_and(|c| c.unchecked.contains(hash)) {
            writeln!(out, "      LLM phrase, runtime unchecked")?;
        }
        if args.why {
            write_breakdown(scored, out)?;
            if let Some(how) = listing.provenance(hash) {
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
    for line in report.lines() {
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
    let (page, pages) = listing.page;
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
