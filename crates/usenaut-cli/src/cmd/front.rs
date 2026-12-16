//! Route a request without a subcommand to `get` or to a listing.

use std::io::{BufRead, Write};

use clap::Args as ClapArgs;
use usenaut_core::download::CancelHandle;
use usenaut_core::paths::EnvLookup;
use usenaut_core::prefs::Bar;

use super::{get, search};

#[derive(Debug, ClapArgs)]
pub struct Args {
    /// What to find, for example `dune part two`.
    #[arg(required = true, num_args = 1..)]
    text: Vec<String>,
    /// Print the results without asking or downloading.
    #[arg(long, conflicts_with_all = ["pick", "yes", "redownload", "limit_rate"])]
    list: bool,
    /// Download this row of the shortlist without asking.
    #[arg(long, value_name = "N")]
    pick: Option<usize>,
    /// Download a clear winner if your preferences allow it.
    #[arg(long)]
    yes: bool,
    /// Cap the download rate for this run, for example `5MB/s`.
    #[arg(long, value_name = "RATE")]
    limit_rate: Option<String>,
    /// Fetch again something history says you already downloaded.
    #[arg(long)]
    redownload: bool,
    /// Read the request and rank by the rules alone.
    #[arg(long)]
    no_llm: bool,
    /// Set the quality bar to 2160p, 1080p or 720p.
    #[arg(long, value_name = "BAR")]
    bar: Option<Bar>,
    /// What kind of file to look for. Audio requires --list.
    #[arg(long = "type", value_enum, default_value_t = search::Kind::Video, requires_if("audio", "list"))]
    kind: search::Kind,
    /// Search a film by its title only.
    #[arg(long)]
    no_dig: bool,
    /// Use the numbered prompt even on a terminal.
    #[arg(long)]
    plain: bool,
    /// Print each candidate's score breakdown.
    #[arg(long, requires = "list")]
    why: bool,
    /// Show the filtered rows and their reasons.
    #[arg(long, requires = "list")]
    dropped: bool,
    /// How many result pages to fetch at most, one by default.
    #[arg(long, value_name = "N", requires = "list")]
    pages: Option<u32>,
    /// Print the rows as found.
    #[arg(long, requires = "list")]
    raw: bool,
}

pub fn run(
    args: Args,
    env: EnvLookup<'_>,
    input: &mut dyn BufRead,
    terminals: get::Terminals,
    cancel: CancelHandle,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if args.list {
        return search::run(
            &search::Args {
                text: args.text,
                pages: args.pages.unwrap_or(1),
                kind: args.kind,
                why: args.why,
                dropped: args.dropped,
                raw: args.raw,
                no_llm: args.no_llm,
                bar: args.bar,
                no_dig: args.no_dig,
                plain: args.plain,
            },
            env,
            terminals,
            out,
            err,
        );
    }
    let kind = match args.kind {
        search::Kind::Video => get::Kind::Video,
        search::Kind::Archive => get::Kind::Archive,
        search::Kind::Audio => {
            let _ = writeln!(err, "usenaut: --type audio requires --list");
            return 2;
        }
    };
    get::run(
        &get::Args {
            text: args.text,
            pick: args.pick,
            yes: args.yes,
            limit_rate: args.limit_rate,
            redownload: args.redownload,
            no_llm: args.no_llm,
            bar: args.bar,
            kind,
            no_dig: args.no_dig,
            plain: args.plain,
        },
        env,
        input,
        terminals,
        cancel,
        out,
        err,
    )
}
