//! `usenaut search`: query Easynews, then rank the video rows against the user's prefs. With
//! `--raw`, and always for audio, the rows are printed as found.

use std::io::Write;

use clap::{Args as ClapArgs, ValueEnum};
use usenaut_core::config::Config;
use usenaut_core::easynews::{FileType, HttpsSearch, Row, SearchQuery, search_all};
use usenaut_core::paths::{self, EnvLookup};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::rank::{Ranking, Scored, rank};
use usenaut_core::release::{ParsedName, parse};
use usenaut_core::request::parse_request;
use usenaut_core::secrets::Secrets;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Kind {
    Video,
    Audio,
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
}

pub fn run(args: &Args, env: EnvLookup<'_>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match execute(args, env, out) {
        Ok(()) => 0,
        Err(message) => {
            // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
            let _ = writeln!(err, "usenaut: {message}");
            1
        }
    }
}

fn execute(args: &Args, env: EnvLookup<'_>, out: &mut dyn Write) -> Result<(), String> {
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
    };
    let query = SearchQuery::new(args.text.join(" "), file_type);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start the async runtime: {e}"))?;
    let page = runtime
        .block_on(search_all(&backend, &query, args.pages.max(1)))
        .map_err(|e| e.to_string())?;

    let io_err = |e: std::io::Error| format!("cannot write output: {e}");
    if page.rows.is_empty() {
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

    // The search text goes to Easynews unchanged; the parsed request only filters and scores.
    let request = parse_request(&query.text);
    let ranking = rank(&page.rows, &request, &prefs, &config.behaviour);
    print_ranking(args, &ranking, (page.page, page.num_pages), out).map_err(io_err)
}

/// The ranked rows best first (`★` on a clear winner), then, as asked, each row's breakdown
/// and the dropped rows with their reasons.
fn print_ranking(
    args: &Args,
    ranking: &Ranking,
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
            "{}",
            format_row(&lead, &scored.candidate.row, scored.candidate.resolution,)
        )?;
        if args.why {
            write_breakdown(scored, out)?;
        }
    }
    if args.dropped {
        writeln!(out, "dropped:")?;
        for d in &ranking.dropped {
            let row = &d.candidate.row;
            writeln!(
                out,
                "    {}{}  [{}]",
                printable(&row.name),
                printable(&row.extension),
                d.reasons.join(", ")
            )?;
        }
    }
    writeln!(
        out,
        "{} ranked, {} dropped (page {page} of {pages})",
        ranking.candidates.len(),
        ranking.dropped.len()
    )
}

/// One line per score component, then the total.
fn write_breakdown(scored: &Scored, out: &mut dyn Write) -> std::io::Result<()> {
    for p in &scored.parts {
        writeln!(out, "      {:+} {} {}", p.points, p.component, p.detail)?;
    }
    writeln!(out, "      = {} total", scored.score)
}

/// Result names are untrusted: control characters (terminal escapes) are replaced.
pub(super) fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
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
