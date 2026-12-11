//! `usenaut why <path>`: explain a file Usenaut put on disk.
//!
//! Prints what history recorded: the release, when, the request, the score breakdown and
//! whether the user overrode Usenaut's own first choice. Nothing here decides anything.

use std::io::Write;
use std::path::PathBuf;

use clap::Args as ClapArgs;
use usenaut_core::history::History;
use usenaut_core::paths::{self, EnvLookup};

use super::search::printable;

#[derive(Debug, ClapArgs)]
pub struct Args {
    /// A file Usenaut downloaded, as `get` printed it.
    path: PathBuf,
}

pub fn run(args: &Args, env: EnvLookup<'_>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let opened = paths::data_dir(env).and_then(|dir| {
        // Asking about a file never creates the database: no database, no record.
        if dir.join("history.sqlite").exists() {
            History::open_in(&dir)?.explain(&args.path)
        } else {
            Ok(None)
        }
    });
    let explanation = match opened {
        Ok(Some(explanation)) => explanation,
        Ok(None) => {
            // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
            let _ = writeln!(err, "no record for {}", args.path.display());
            return 1;
        }
        Err(e) => {
            let _ = writeln!(err, "usenaut: {e}");
            return 1;
        }
    };
    // Ignored on purpose: a closed stdout leaves nowhere to say so.
    let _ = writeln!(out, "{}", printable(&explanation.release));
    let _ = writeln!(out, "when: {}", explanation.at);
    if let Some(request) = &explanation.request {
        let _ = writeln!(out, "request: {}", printable(request));
    }
    if let Some(overrode) = explanation.overrode {
        let _ = writeln!(out, "override: {}", if overrode { "yes" } else { "no" });
    }
    let _ = writeln!(out, "breakdown:");
    for line in &explanation.breakdown {
        let _ = writeln!(out, "  {}", printable(line));
    }
    0
}
