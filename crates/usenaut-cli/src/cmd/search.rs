//! `usenaut search`: query Easynews, then rank the video rows against the user's prefs. With
//! `--raw`, and always for audio, the rows are printed as found.

use std::io::Write;
use std::sync::Arc;

use clap::{Args as ClapArgs, ValueEnum};
use usenaut_core::config::Config;
use usenaut_core::easynews::{FileType, HttpsSearch, Row, SearchQuery, search_all};
use usenaut_core::get::advised;
use usenaut_core::llm::{self, Advice, LlmClient, Tripping};
use usenaut_core::paths::{self, EnvLookup};
use usenaut_core::prefs::{Bar, VideoPrefs};
use usenaut_core::rank::{
    BarReport, Candidate, Ranking, Scored, bar_report, effective_bar, grade, rank,
    rank_archive_rows,
};
use usenaut_core::release::{ParsedName, parse};
use usenaut_core::request::{parse_request_llm, search_text};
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
    let query = SearchQuery::new(
        parsed
            .as_ref()
            .map_or_else(|| text.clone(), |p| search_text(&p.request)),
        file_type,
    );
    let page = runtime
        .block_on(search_all(&backend, &query, args.pages.max(1)))
        .map_err(|e| e.to_string())?;

    let io_err = |e: std::io::Error| format!("cannot write output: {e}");
    if page.rows.is_empty() {
        if let Some(parsed) = &parsed {
            write_banners(&llm::banners(parsed, None), out).map_err(io_err)?;
        }
        writeln!(out, "no results").map_err(io_err)?;
        return Ok(());
    }
    let Some(prefs) = prefs else {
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

    // What Easynews was sent is the title words; the parsed request filters and scores.
    let Some(parsed) = parsed else {
        return Ok(());
    };
    let ranking = if matches!(args.kind, Kind::Archive) {
        rank_archive_rows(&page.rows, &[], &parsed.request, &prefs, &config.behaviour)
    } else {
        rank(&page.rows, &parsed.request, &prefs, &config.behaviour)
    };
    let (ranking, advice) =
        runtime.block_on(ask.during(err, advised(llm.as_deref(), ranking, &config.behaviour)));
    write_banners(&llm::banners(&parsed, advice.as_ref()), out).map_err(io_err)?;
    // `search` looks no film up: a row with no runtime of its own stays unchecked.
    let bar = effective_bar(args.bar, &parsed.request, &prefs);
    let report = bar_report(&ranking, bar, &prefs, None);
    print_ranking(
        args,
        &ranking,
        &Graded {
            prefs: &prefs,
            report: &report,
        },
        advice.as_ref(),
        (page.page, page.num_pages),
        out,
    )
    .map_err(io_err)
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
            grade(&scored.candidate, graded.prefs, None)
        )?;
        // Model output: shown as data, with control and format (Cf) characters replaced.
        if let Some(reason) = advice.and_then(|a| a.reason_for(i)) {
            writeln!(out, "      LLM: {}", printable(reason))?;
        }
        if args.why {
            write_breakdown(scored, out)?;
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

/// One ranked line: a RAR set shows its set name, no resolution columns that archive rows
/// do not have, and its volume count.
fn candidate_row(lead: &str, c: &Candidate) -> String {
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
        writeln!(out, "      {:+} {} {}", p.points, p.component, p.detail)?;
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
fn is_format(c: char) -> bool {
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
