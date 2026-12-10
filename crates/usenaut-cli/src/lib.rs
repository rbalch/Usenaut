//! Usenaut CLI adapter: argument parsing and terminal output over the core library.
//!
//! This crate translates and prints; behaviour lives in `usenaut-core`. Each command is a
//! module under `cmd/`.

pub mod cmd;

use std::io::{BufRead, Write};

use clap::{Parser, Subcommand, error::ErrorKind};
use usenaut_core::paths::EnvLookup;

/// The version string: the `USENAUT_VERSION` stamped in by the Nix build, or
/// `<CARGO_PKG_VERSION>-dev` for a plain cargo build.
pub const fn version() -> &'static str {
    match option_env!("USENAUT_VERSION") {
        Some(v) => v,
        None => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "usenaut",
    version = version(),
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
    /// Search Easynews and print the ranked candidates (`--raw` for the raw rows).
    Search(cmd::search::Args),
    /// Show what the release-name parser finds in one or more names.
    Parse(cmd::parse::Args),
    /// Search, show a shortlist, ask, and download a movie.
    Get(cmd::get::Args),
}

/// Run the CLI with the given arguments (without the program name) and return the process
/// exit code. The environment and both output streams are injected so tests run
/// in-process.
pub fn run(args: &[String], env: EnvLookup<'_>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    run_with_input(args, env, &mut std::io::empty(), false, out, err)
}

/// As [`run`], with the input a prompt reads and whether it is a terminal. `run` passes
/// empty, non-terminal input. The output is taken as not a terminal.
pub fn run_with_input(
    args: &[String],
    env: EnvLookup<'_>,
    input: &mut dyn BufRead,
    input_is_tty: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    run_with_terminals(args, env, input, input_is_tty, false, out, err)
}

/// As [`run_with_input`], also saying whether `out` is a terminal, which decides whether the
/// progress line is redrawn in place.
pub fn run_with_terminals(
    args: &[String],
    env: EnvLookup<'_>,
    input: &mut dyn BufRead,
    input_is_tty: bool,
    output_is_tty: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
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
        Command::Get(args) => cmd::get::run(
            &args,
            env,
            input,
            cmd::get::Terminals {
                input: input_is_tty,
                output: output_is_tty,
            },
            out,
            err,
        ),
    }
}
