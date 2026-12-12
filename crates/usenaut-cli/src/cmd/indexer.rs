//! `usenaut indexer search`: ask NZBGeek what releases exist for a film, what files each was
//! posted as, and (the checkpoint's measuring tool) whether Easynews has them.

use std::io::Write;

use clap::{Args as ClapArgs, Subcommand};
use usenaut_core::config::Config;
use usenaut_core::easynews::HttpsSearch;
use usenaut_core::indexer::{EasynewsMatch, Indexer, IndexerRelease, Newznab, easynews_match};
use usenaut_core::paths::{self, EnvLookup};
use usenaut_core::secrets::Secrets;

use super::search::printable;

#[derive(Debug, ClapArgs)]
pub struct Args {
    #[command(subcommand)]
    command: Sub,
}

#[derive(Debug, Subcommand)]
enum Sub {
    /// Search NZBGeek for a film: one line per release, in NZBGeek's order.
    Search(SearchArgs),
}

#[derive(Debug, ClapArgs)]
pub struct SearchArgs {
    /// The film's title.
    #[arg(required_unless_present = "imdb", conflicts_with = "imdb", num_args = 1..)]
    text: Vec<String>,
    /// An IMDb id (`tt1055369`) instead of a title.
    #[arg(long)]
    imdb: Option<String>,
    /// Fetch the NZBs of the first n releases and list their files, largest first. NZBGeek
    /// counts each NZB as a grab on your account.
    #[arg(long, default_value_t = 0)]
    files: usize,
    /// Also search Easynews for each fetched release's largest file (needs --files of 1 or more).
    #[arg(long)]
    on_easynews: bool,
}

pub fn run(args: &Args, env: EnvLookup<'_>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let Sub::Search(search) = &args.command;
    if search.on_easynews && search.files == 0 {
        // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
        let _ = writeln!(
            err,
            "error: --on-easynews needs --files <n> with n of at least 1"
        );
        return 2;
    }
    match execute(search, env, out) {
        Ok(()) | Err(Failure::ClosedOutput) => 0,
        Err(Failure::Message(message)) => {
            // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
            let _ = writeln!(err, "usenaut: {message}");
            1
        }
    }
}

/// Why a search stopped early.
enum Failure {
    Message(String),
    /// The reader of our output went away (`| head`): not an error.
    ClosedOutput,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure::Message(message)
    }
}

fn execute(args: &SearchArgs, env: EnvLookup<'_>, out: &mut dyn Write) -> Result<(), Failure> {
    let dir = paths::config_dir(env).map_err(|e| e.to_string())?;
    let config = Config::load(&dir).map_err(|e| e.to_string())?;
    let secrets = Secrets::load(&dir, env).map_err(|e| e.to_string())?;
    let key = secrets.indexer_api_key.clone().ok_or_else(|| {
        format!(
            "no NZBGeek API key: add [indexer] api_key to {}, or set USENAUT_INDEXER_API_KEY",
            dir.join("secrets.toml").display()
        )
    })?;
    let indexer = Newznab::new(&config.indexer.base_url, key).map_err(|e| e.to_string())?;
    let easynews = if args.on_easynews {
        Some(
            HttpsSearch::new(&config.easynews.base_url, &secrets.easynews)
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start the async runtime: {e}"))?;
    let io_err = |e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            Failure::ClosedOutput
        } else {
            Failure::Message(format!("cannot write output: {e}"))
        }
    };
    runtime.block_on(async {
        let releases = match &args.imdb {
            Some(imdb) => indexer.movie_by_imdb(imdb).await,
            None => indexer.movie_by_title(&args.text.join(" ")).await,
        }
        .map_err(|e| e.to_string())?;
        let mut failed = 0usize;
        for (i, release) in releases.iter().enumerate() {
            writeln!(out, "{}", release_line(i + 1, release)).map_err(io_err)?;
            if i >= args.files {
                continue;
            }
            let (lines, ok) = fetch_lines(&indexer, easynews.as_ref(), release).await;
            failed += usize::from(!ok);
            for line in lines {
                writeln!(out, "    {line}").map_err(io_err)?;
            }
        }
        if failed > 0 {
            return Err(Failure::Message(format!(
                "{failed} release(s) could not be checked (see the lines above)"
            )));
        }
        Ok(())
    })
}

fn release_line(index: usize, r: &IndexerRelease) -> String {
    let mut line = format!("{index:<4}{}  {}", printable(&r.title), size(r.size_bytes));
    if let Some(mins) = r.runtime_mins {
        line.push_str(&format!("  {mins} min"));
    }
    if !r.languages.is_empty() {
        let langs: Vec<String> = r.languages.iter().map(|l| printable(l)).collect();
        line.push_str(&format!("  {}", langs.join(",")));
    }
    if let Some(p) = r.password.filter(|p| *p != 0) {
        line.push_str(&format!("  password={p}"));
    }
    line
}

/// The indented lines under one release: its files, then (when asked) the Easynews answer. A
/// failure is a line too, so one bad NZB does not stop the rest; the flag says all went well.
async fn fetch_lines(
    indexer: &dyn Indexer,
    easynews: Option<&HttpsSearch>,
    release: &IndexerRelease,
) -> (Vec<String>, bool) {
    let files = match indexer.files(&release.guid).await {
        Ok(files) => files,
        Err(e) => return (vec![format!("files: {}", printable(&e.to_string()))], false),
    };
    let mut lines: Vec<String> = files
        .iter()
        .map(|f| format!("{:>9}  {}", size(f.size_bytes), printable(&f.name)))
        .collect();
    let mut ok = true;
    if let (Some(backend), Some(largest)) = (easynews, files.first()) {
        match easynews_match(backend, largest).await {
            Ok(found) => lines.extend(easynews_lines(&found)),
            Err(e) => {
                ok = false;
                lines.push(format!("on Easynews: {}", printable(&e.to_string())));
            }
        }
    } else if easynews.is_some() {
        lines.push("on Easynews: no (the NZB lists no files)".to_owned());
    }
    (lines, ok)
}

/// The `on Easynews:` line and one indented line per exact match.
fn easynews_lines(found: &EasynewsMatch) -> Vec<String> {
    if found.rows_seen == 0 {
        return vec!["on Easynews: no".to_owned()];
    }
    let mut lines = vec![format!(
        "on Easynews: {}",
        counts_line(found.exact.len(), found.rows_seen, found.total)
    )];
    for row in &found.exact {
        let mut line = format!("    {:>9}", size(row.raw_size));
        if let Some(secs) = row.runtime_secs {
            line.push_str(&format!("  {} min", secs / 60));
        }
        line.push_str(&format!(
            "  {}",
            printable(&format!("{}{}", row.name, row.extension))
        ));
        lines.push(line);
    }
    lines
}

/// The verdict and counts in the `on Easynews:` line: `yes (1 exact of 3 rows)`, or when
/// Easynews has more rows than the page held, `yes (1 exact in the first 3 of 9 rows)`.
fn counts_line(exact: usize, rows_seen: usize, total: u64) -> String {
    let verdict = if exact == 0 { "no" } else { "yes" };
    let counts = if total > rows_seen as u64 {
        format!("({exact} exact in the first {rows_seen} of {total} rows)")
    } else {
        format!("({exact} exact of {rows_seen} rows)")
    };
    format!("{verdict} {counts}")
}

/// Binary units: GiB with one decimal for a release, down to bytes.
fn size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= KIB * KIB * KIB {
        format!("{:.1} GiB", b / (KIB * KIB * KIB))
    } else if b >= KIB * KIB {
        format!("{:.1} MiB", b / (KIB * KIB))
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::{counts_line, easynews_lines};
    use usenaut_core::easynews::Row;
    use usenaut_core::indexer::EasynewsMatch;

    #[test]
    fn the_counts_line_has_four_shapes() {
        assert_eq!(counts_line(1, 3, 3), "yes (1 exact of 3 rows)");
        assert_eq!(
            counts_line(1, 3, 9),
            "yes (1 exact in the first 3 of 9 rows)"
        );
        assert_eq!(counts_line(0, 3, 3), "no (0 exact of 3 rows)");
        assert_eq!(
            counts_line(0, 3, 9),
            "no (0 exact in the first 3 of 9 rows)"
        );
    }

    fn found(
        name: &str,
        extension: &str,
        runtime: Option<u64>,
    ) -> Result<EasynewsMatch, serde_json::Error> {
        let mut row = serde_json::json!({
            "hash": "h", "fn": name, "extension": extension, "rawSize": 2048, "sig": "s",
        });
        if let Some(secs) = runtime {
            row["runtime"] = secs.into();
        }
        Ok(EasynewsMatch {
            exact: vec![serde_json::from_value::<Row>(row)?],
            rows_seen: 1,
            total: 1,
        })
    }

    #[test]
    fn an_exact_rows_name_and_extension_are_printed_without_control_characters()
    -> Result<(), serde_json::Error> {
        let lines = easynews_lines(&found("na\u{202e}me", ".m\u{1b}kv", Some(60))?);
        assert_eq!(lines[1], "      2.0 KiB  1 min  na?me.m?kv");
        assert!(
            lines
                .iter()
                .all(|l| !l.contains('\u{1b}') && !l.contains('\u{202e}'))
        );
        Ok(())
    }

    #[test]
    fn an_exact_row_shows_its_runtime_in_whole_minutes_and_none_when_it_has_none()
    -> Result<(), serde_json::Error> {
        assert_eq!(
            easynews_lines(&found("a", ".mkv", Some(6990))?)[1],
            "      2.0 KiB  116 min  a.mkv"
        );
        let none = easynews_lines(&found("a", ".mkv", None)?);
        assert_eq!(none[1], "      2.0 KiB  a.mkv");
        assert!(!none[1].contains("min"));
        Ok(())
    }
}
