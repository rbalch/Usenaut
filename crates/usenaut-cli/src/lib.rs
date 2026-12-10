//! Usenaut CLI adapter: argument parsing and terminal output over the core library.
//!
//! This crate translates and prints; behaviour lives in `usenaut-core`. Each command is a
//! module under `cmd/`.

pub mod cmd;

use std::io::Write;

use clap::{Parser, Subcommand, error::ErrorKind};
use usenaut_core::paths::EnvLookup;

#[derive(Debug, Parser)]
#[command(
    name = "usenaut",
    version,
    about = "A preference-aware Easynews client"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check that everything Usenaut depends on is healthy.
    Doctor(cmd::doctor::Args),
    /// Search Easynews and print the raw result rows.
    Search(cmd::search::Args),
    /// Show what the release-name parser finds in one or more names.
    Parse(cmd::parse::Args),
}

/// Run the CLI with the given arguments (without the program name) and return the process
/// exit code. The environment and both output streams are injected so tests run
/// in-process.
pub fn run(args: &[String], env: EnvLookup<'_>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let parsed =
        Cli::try_parse_from(std::iter::once("usenaut").chain(args.iter().map(String::as_str)));
    let cli = match parsed {
        Ok(cli) => cli,
        Err(e) => {
            let (stream, code): (&mut dyn Write, i32) = match e.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => (out, 0),
                _ => (err, 2),
            };
            // Ignored on purpose: if the stream is broken there is nowhere left to report.
            let _ = write!(stream, "{e}");
            return code;
        }
    };
    match cli.command {
        Command::Doctor(args) => cmd::doctor::run(&args, env, out, err),
        Command::Search(args) => cmd::search::run(&args, env, out, err),
        Command::Parse(args) => cmd::parse::run(&args, out, err),
    }
}
