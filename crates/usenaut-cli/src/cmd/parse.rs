//! `usenaut parse`: show what the release-name parser makes of one or more names.

use std::io::Write;

use clap::Args as ClapArgs;
use usenaut_core::release::{ParsedName, parse};

use super::search::printable;

#[derive(Debug, ClapArgs)]
pub struct Args {
    /// Release names to parse, one per argument.
    #[arg(required = true, num_args = 1..)]
    names: Vec<String>,
}

pub fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match write_blocks(args, out) {
        Ok(()) => 0,
        Err(e) => {
            // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
            let _ = writeln!(err, "usenaut: cannot write output: {e}");
            1
        }
    }
}

fn write_blocks(args: &Args, out: &mut dyn Write) -> std::io::Result<()> {
    for (i, name) in args.names.iter().enumerate() {
        if i > 0 {
            writeln!(out)?;
        }
        for (label, value) in fields(&parse(name)) {
            writeln!(out, "{label}: {}", printable(&value))?;
        }
    }
    Ok(())
}

/// The fields a parse found, in the documented order. Booleans appear as `yes` when true.
fn fields(p: &ParsedName) -> Vec<(&'static str, String)> {
    let list = |v: &[String]| v.join(",");
    let yes = |b: bool| b.then(|| "yes".to_owned());
    let candidates = [
        ("title", p.title.clone()),
        ("year", p.year.map(|y| y.to_string())),
        ("season", p.season.map(|s| s.to_string())),
        (
            "episode",
            (!p.episodes.is_empty()).then(|| {
                p.episodes
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            }),
        ),
        ("season_pack", yes(p.season_pack)),
        ("extras", yes(p.extras)),
        ("resolution", p.resolution.map(|r| format!("{r}p"))),
        ("codec", p.codec.map(|c| c.as_str().to_owned())),
        ("source", p.source.map(|s| s.as_str().to_owned())),
        ("hdr", (!p.hdr.is_empty()).then(|| list(&p.hdr))),
        ("audio", (!p.audio.is_empty()).then(|| list(&p.audio))),
        (
            "languages",
            (!p.languages.is_empty()).then(|| list(&p.languages)),
        ),
        ("edition", (!p.edition.is_empty()).then(|| list(&p.edition))),
        ("group", p.group.clone()),
        ("sample", yes(p.is_sample)),
        ("bare", yes(p.bare)),
    ];
    candidates
        .into_iter()
        .filter_map(|(label, value)| value.map(|v| (label, v)))
        .collect()
}
