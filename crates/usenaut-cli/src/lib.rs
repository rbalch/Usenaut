//! Usenaut CLI adapter: argument parsing and terminal output over the core library.
//!
//! This crate translates and prints; behaviour lives in `usenaut-core`. Each command is a
//! module under `cmd/`.

pub mod cmd;
pub mod tui;

use std::io::{BufRead, Write};

use clap::{Parser, Subcommand, error::ErrorKind};
use usenaut_core::download::CancelHandle;
use usenaut_core::paths::EnvLookup;

pub use cmd::get::Terminals;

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
    about = "A preference-aware Easynews client",
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    front: cmd::front::Args,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check that everything Usenaut depends on is healthy.
    Doctor(cmd::doctor::Args),
    /// Alias for --list.
    Search(cmd::search::Args),
    /// Show what the release-name parser finds in one or more names.
    Parse(cmd::parse::Args),
    /// Alias for a bare request.
    Get(cmd::get::Args),
    /// Ask NZBGeek what releases exist for a film.
    Indexer(cmd::indexer::Args),
    /// Explain why a downloaded file was picked.
    Why(cmd::why::Args),
    /// Show or change the prefs files.
    Prefs(cmd::prefs::Args),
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

/// The streams a run reads and writes, and which of them are terminals.
pub struct Console<'a> {
    pub input: &'a mut dyn BufRead,
    pub terminals: Terminals,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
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
    let console = Console {
        input,
        terminals: Terminals {
            input: input_is_tty,
            output: output_is_tty,
            error: false,
            error_columns: || None,
            screen: false,
        },
        out,
        err,
    };
    run_with_cancel(args, env, console, CancelHandle::new())
}

/// As [`run_with_terminals`], with the handle a Ctrl-C handler cancels: while a download
/// runs, cancelling it stops the download and keeps what it fetched.
pub fn run_with_cancel(
    args: &[String],
    env: EnvLookup<'_>,
    console: Console<'_>,
    cancel: CancelHandle,
) -> i32 {
    let Console {
        input,
        terminals,
        out,
        err,
    } = console;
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
    let Some(command) = cli.command else {
        return cmd::front::run(cli.front, env, input, terminals, cancel, out, err);
    };
    match command {
        Command::Doctor(args) => cmd::doctor::run(&args, env, out, err),
        Command::Search(args) => cmd::search::run(&args, env, terminals, out, err),
        Command::Parse(args) => cmd::parse::run(&args, out, err),
        Command::Get(args) => cmd::get::run(&args, env, input, terminals, cancel, out, err),
        Command::Indexer(args) => cmd::indexer::run(&args, env, out, err),
        Command::Why(args) => cmd::why::run(&args, env, out, err),
        Command::Prefs(args) => cmd::prefs::run(&args, env, input, terminals, out, err),
    }
}
