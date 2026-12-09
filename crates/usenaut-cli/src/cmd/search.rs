//! `usenaut search`: query Easynews and print the raw rows.

use std::io::Write;

use clap::{Args as ClapArgs, ValueEnum};
use usenaut_core::config::Config;
use usenaut_core::easynews::{FileType, HttpsSearch, Row, SearchQuery, search_all};
use usenaut_core::paths::{self, EnvLookup};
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
    for (i, row) in page.rows.iter().enumerate() {
        writeln!(out, "{}", format_row(i + 1, row)).map_err(io_err)?;
    }
    writeln!(
        out,
        "{} rows (page {} of {})",
        page.rows.len(),
        page.page,
        page.num_pages
    )
    .map_err(io_err)
}

/// Result names are untrusted: control characters (terminal escapes) are replaced.
fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

fn format_row(n: usize, row: &Row) -> String {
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
    format!(
        "{n:>3}  {}{}  {gib:.1} GiB  {res}  {vcodec}  {langs}",
        printable(&row.name),
        printable(&row.extension)
    )
}
