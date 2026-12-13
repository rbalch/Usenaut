//! `usenaut prefs`: show and change the files Usenaut reads its taste and behaviour from.

use std::io::{BufRead, Write};
use std::path::Path;

use clap::{Args as ClapArgs, Subcommand, ValueEnum};
use usenaut_core::paths::{self, EnvLookup};
use usenaut_core::prefs_edit::{self, EditError, EditOp, Target};

use super::get::Terminals;

#[derive(Debug, ClapArgs)]
pub struct Args {
    #[command(subcommand)]
    action: Action,
}

/// The files `prefs show` can print.
#[derive(Debug, Clone, Copy, ValueEnum)]
enum Which {
    Video,
    Music,
    Behaviour,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Print the prefs files (`video`, `music` or `behaviour`; all three by default).
    Show {
        /// Which file to print.
        which: Option<Which>,
    },
    /// Change one key: show the diff, ask, then write with a `.bak` beside the file.
    Set {
        /// Write without asking (required when input is not a terminal).
        #[arg(long)]
        yes: bool,
        /// The key, such as `quality.resolutions` or `behaviour.max_choices`.
        key: String,
        /// The new value, as a TOML value; text that is not one is taken as a string.
        value: String,
    },
}

pub fn run(
    args: &Args,
    env: EnvLookup<'_>,
    input: &mut dyn BufRead,
    terminals: Terminals,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let dir = match paths::config_dir(env) {
        Ok(dir) => dir,
        Err(e) => return fail(err, &e.to_string(), 1),
    };
    let result = match &args.action {
        Action::Show { which } => show(&dir, *which, out),
        Action::Set { yes, key, value } => set(&dir, *yes, key, value, input, terminals, out),
    };
    match result {
        Ok(()) => 0,
        Err(Stop { message, code }) => fail(err, &message, code),
    }
}

/// Why a command stopped, and the exit code it stops with.
struct Stop {
    message: String,
    code: i32,
}

impl From<std::io::Error> for Stop {
    fn from(e: std::io::Error) -> Self {
        Self {
            message: format!("cannot read or write: {e}"),
            code: 1,
        }
    }
}

impl From<EditError> for Stop {
    fn from(e: EditError) -> Self {
        let code = match e {
            EditError::NotEditable(_)
            | EditError::UnknownKey(_)
            | EditError::NotInList { .. }
            | EditError::Invalid(_) => 2,
            EditError::ChangedOnDisk(_) | EditError::Io(_) => 1,
        };
        Self {
            message: e.to_string(),
            code,
        }
    }
}

fn fail(err: &mut dyn Write, message: &str, code: i32) -> i32 {
    // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
    let _ = writeln!(err, "{message}");
    code
}

fn show(dir: &Path, which: Option<Which>, out: &mut dyn Write) -> Result<(), Stop> {
    let targets = match which {
        None => vec![Target::Video, Target::Music, Target::Behaviour],
        Some(Which::Video) => vec![Target::Video],
        Some(Which::Music) => vec![Target::Music],
        Some(Which::Behaviour) => vec![Target::Behaviour],
    };
    for target in targets {
        let shown = prefs_edit::show(dir, target)?;
        match shown.text {
            Some(text) => {
                writeln!(out, "# {}", shown.path.display())?;
                out.write_all(text.as_bytes())?;
                if !text.is_empty() && !text.ends_with('\n') {
                    writeln!(out)?;
                }
            }
            None => writeln!(
                out,
                "# {} (missing: the defaults apply)",
                shown.path.display()
            )?,
        }
    }
    Ok(())
}

fn set(
    dir: &Path,
    yes: bool,
    key: &str,
    value: &str,
    input: &mut dyn BufRead,
    terminals: Terminals,
    out: &mut dyn Write,
) -> Result<(), Stop> {
    let op = EditOp::Set {
        key: key.to_owned(),
        value: prefs_edit::parse_value(value),
    };
    let proposals = prefs_edit::propose(dir, &[op])?;
    if proposals.is_empty() {
        writeln!(out, "{key} already has that value: nothing to change")?;
        return Ok(());
    }
    if !yes && !terminals.input {
        return Err(Stop {
            message: "refusing to write without a terminal: pass --yes".to_owned(),
            code: 2,
        });
    }
    for proposal in &proposals {
        write!(out, "{}", proposal.diff())?;
    }
    if !yes {
        for proposal in &proposals {
            write!(out, "Write {}? [y/N] ", proposal.path.display())?;
            out.flush()?;
            let mut line = String::new();
            input.read_line(&mut line)?;
            if !matches!(line.trim().to_lowercase().as_str(), "y" | "yes") {
                writeln!(out, "not written")?;
                return Ok(());
            }
        }
    }
    prefs_edit::apply(&proposals)?;
    for proposal in &proposals {
        writeln!(out, "wrote {}", proposal.path.display())?;
    }
    Ok(())
}
