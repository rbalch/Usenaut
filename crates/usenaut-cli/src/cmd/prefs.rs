//! `usenaut prefs`: show and change the files Usenaut reads its taste and behaviour from.

use std::io::{BufRead, Write};
use std::path::Path;

use clap::{Args as ClapArgs, Subcommand, ValueEnum};
use usenaut_core::config::Config;
use usenaut_core::history::{History, Verdict};
use usenaut_core::learn;
use usenaut_core::paths::{self, EnvLookup};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::prefs_edit::{self, EditError, EditOp, Target};

use super::get::Terminals;
use super::llm;
use super::search::printable;

#[derive(Debug, ClapArgs)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub struct Args {
    /// With a sentence: write without asking (required when input is not a terminal).
    #[arg(long)]
    yes: bool,
    /// With a sentence: do not ask the LLM, and say how to use `prefs set` instead.
    #[arg(long)]
    no_llm: bool,
    #[command(subcommand)]
    action: Option<Action>,
    /// What you want, in plain English: "I've gone off 2160p".
    #[arg(required = true)]
    text: Vec<String>,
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
    /// Show the change your overrides point to, and apply it only if you say yes.
    Suggest {
        /// List every suggestion you have answered, with the answer and the date; ask nothing.
        #[arg(long)]
        all: bool,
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
        Some(Action::Show { which }) => show(&dir, *which, out),
        Some(Action::Set { yes, key, value }) => set(&dir, *yes, key, value, input, terminals, out),
        Some(Action::Suggest { all }) => suggest(&dir, env, *all, input, terminals, out),
        None => sentence(&dir, args, input, terminals, out, err),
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
            EditError::ChangedOnDisk(_)
            | EditError::Io(_)
            | EditError::NothingToChange(_)
            | EditError::LlmUnavailable => 1,
        };
        Self {
            // A key or value the LLM named may carry control characters.
            message: printable(&e.to_string()),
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
    confirm_and_write(&proposals, yes, None, input, terminals, out)
}

fn history_error(e: &usenaut_core::Error) -> Stop {
    Stop {
        message: printable(&e.to_string()),
        code: 1,
    }
}

/// `prefs suggest`: show what the overrides point to and the change it would make, and apply
/// it only on an explicit `y` at a terminal. Only an explicit `n` is remembered.
fn suggest(
    dir: &Path,
    env: EnvLookup<'_>,
    all: bool,
    input: &mut dyn BufRead,
    terminals: Terminals,
    out: &mut dyn Write,
) -> Result<(), Stop> {
    let history = paths::data_dir(env)
        .and_then(|data| History::open_in(&data))
        .map_err(|e| history_error(&e))?;
    if all {
        let answered = history.verdicts().map_err(|e| history_error(&e))?;
        if answered.is_empty() {
            writeln!(out, "no suggestions answered yet")?;
        }
        for (key, verdict, at) in answered {
            let word = match verdict {
                Verdict::Accepted => "accepted",
                Verdict::Rejected => "rejected",
            };
            let day = at.split_whitespace().next().unwrap_or(&at);
            writeln!(out, "{}  {word}  {day}", printable(&key))?;
        }
        return Ok(());
    }
    let prefs = VideoPrefs::load(dir).map_err(|e| Stop {
        message: printable(&e.to_string()),
        code: 1,
    })?;
    let suggestion = learn::suggest(&history, &prefs).map_err(|e| history_error(&e))?;
    // The ops are fenced and validated like any other edit; nothing to change is nothing to say.
    let proposals = match &suggestion {
        Some(found) => prefs_edit::propose(dir, &found.ops)?,
        None => Vec::new(),
    };
    let Some(found) = suggestion.filter(|_| !proposals.is_empty()) else {
        writeln!(out, "nothing to suggest yet")?;
        return Ok(());
    };
    writeln!(out, "{}", printable(&found.summary))?;
    for e in &found.evidence {
        writeln!(
            out,
            "  {}  {}: picked {} over {}",
            printable(&e.at),
            printable(&e.request),
            printable(&e.picked),
            printable(&e.top)
        )?;
    }
    for proposal in &proposals {
        write!(out, "{}", proposal.diff())?;
    }
    // Nothing is asked, written or remembered without a terminal.
    if !terminals.input {
        return Ok(());
    }
    write!(out, "Apply this? [y/N] ")?;
    out.flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    match line.trim().to_lowercase().as_str() {
        "y" | "yes" => {
            prefs_edit::apply(&proposals)?;
            for proposal in &proposals {
                writeln!(out, "wrote {}", proposal.path.display())?;
            }
            // Only a write that happened is remembered.
            history
                .record_verdict(&found.key, Verdict::Accepted)
                .map_err(|e| history_error(&e))?;
        }
        "n" | "no" => {
            history
                .record_verdict(&found.key, Verdict::Rejected)
                .map_err(|e| history_error(&e))?;
            writeln!(out, "will not suggest this again")?;
        }
        // Enter, end of input or anything else: an accidental key never silences it for good.
        _ => writeln!(out, "not applied")?,
    }
    Ok(())
}

/// `prefs <sentence>`: ask the LLM for typed edits, then show them and ask, as `set` does.
fn sentence(
    dir: &Path,
    args: &Args,
    input: &mut dyn BufRead,
    terminals: Terminals,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Stop> {
    let text = args.text.join(" ");
    // A prefs-level flag turns subcommand parsing off, so `prefs --yes set k v` arrives here
    // as a sentence: say where the flag goes instead of asking the LLM about it.
    let first = text.split_whitespace().next().unwrap_or("");
    if matches!(first, "show" | "set" | "suggest") {
        return Err(Stop {
            message: format!(
                "`prefs {first}` is a subcommand: put its options after it, as in usenaut prefs {first} …"
            ),
            code: 2,
        });
    }
    // `--no-llm` asks nothing and writes nothing: say so before anything else.
    if args.no_llm {
        return Err(EditError::LlmUnavailable.into());
    }
    // Refuse before the slow LLM call, not after it.
    if !args.yes && !terminals.input {
        return Err(Stop {
            message: "refusing to write without a terminal: pass --yes".to_owned(),
            code: 2,
        });
    }
    let config = Config::load(dir)
        .map_err(|e| Stop {
            message: e.to_string(),
            code: 1,
        })?
        .llm;
    let (llm, ask) = llm::client(&config, false, terminals.error_width());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let asked =
        runtime.block_on(ask.during(err, prefs_edit::from_text(llm.as_deref(), dir, &text)));
    let edit = match asked {
        Ok(edit) => edit,
        Err(EditError::NothingToChange(summary)) => {
            writeln!(out, "{}", printable(&summary))?;
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    confirm_and_write(
        &edit.proposals,
        args.yes,
        Some(&edit.summary),
        input,
        terminals,
        out,
    )
}

/// Refuse without a terminal unless `yes`, show the summary and each diff, ask per file,
/// then write.
fn confirm_and_write(
    proposals: &[prefs_edit::Proposal],
    yes: bool,
    summary: Option<&str>,
    input: &mut dyn BufRead,
    terminals: Terminals,
    out: &mut dyn Write,
) -> Result<(), Stop> {
    if !yes && !terminals.input {
        return Err(Stop {
            message: "refusing to write without a terminal: pass --yes".to_owned(),
            code: 2,
        });
    }
    if let Some(summary) = summary.filter(|s| !s.is_empty()) {
        writeln!(out, "{}", printable(summary))?;
    }
    for proposal in proposals {
        write!(out, "{}", proposal.diff())?;
    }
    if !yes {
        for proposal in proposals {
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
    prefs_edit::apply(proposals)?;
    for proposal in proposals {
        writeln!(out, "wrote {}", proposal.path.display())?;
    }
    Ok(())
}
