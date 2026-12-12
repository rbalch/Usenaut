//! `usenaut indexer search`: ask NZBGeek what releases exist for a film, what files each was
//! posted as, and (the checkpoint's measuring tool) whether Easynews has them.

use std::io::Write;

use clap::{Args as ClapArgs, Subcommand};
use usenaut_core::config::Config;
use usenaut_core::easynews::HttpsSearch;
use usenaut_core::indexer::{Indexer, IndexerRelease, Newznab, easynews_rows};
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
        lines.push(match easynews_rows(backend, largest).await {
            Ok(0) => "on Easynews: no".to_owned(),
            Ok(n) => format!("on Easynews: yes ({n} rows)"),
            Err(e) => {
                ok = false;
                format!("on Easynews: {}", printable(&e.to_string()))
            }
        });
    } else if easynews.is_some() {
        lines.push("on Easynews: no (the NZB lists no files)".to_owned());
    }
    (lines, ok)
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
