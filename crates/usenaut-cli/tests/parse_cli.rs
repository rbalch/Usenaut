//! Acceptance tests for G-02: `usenaut parse`, driving `run` in-process. No config or
//! credentials are needed: the command is pure.

use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

const KEBAB: &str = "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab";

struct Outcome {
    code: i32,
    out: String,
    err: String,
}

fn parse_cmd(names: &[&str]) -> Result<Outcome, Box<dyn Error>> {
    let env = |_: &str| None;
    let mut args = vec!["parse".to_owned()];
    args.extend(names.iter().map(|n| (*n).to_owned()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run(&args, &env, &mut out, &mut err);
    Ok(Outcome {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
    })
}

#[test]
fn the_kebab_name_prints_exactly_its_fields() -> TestResult {
    let o = parse_cmd(&[KEBAB])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    assert!(o.err.is_empty(), "{}", o.err);
    assert_eq!(
        o.out,
        "title: dune part two\nresolution: 2160p\ncodec: hevc\nsource: web-dl\nhdr: dv\n\
         audio: ddp5.1,atmos\ngroup: kebab\n"
    );
    Ok(())
}

#[test]
fn the_first_try_it_name() -> TestResult {
    let o = parse_cmd(&["BABYLON 5 - S05 E05 - LEARNING CURVE NTSC DVD DD5.1 x264 MMI"])?;
    assert_eq!(o.code, 0);
    assert_eq!(
        o.out,
        "title: babylon 5\nseason: 5\nepisode: 5\ncodec: h264\nsource: dvd\naudio: dd5.1\n\
         group: mmi\n"
    );
    Ok(())
}

#[test]
fn the_sample_name_prints_yes() -> TestResult {
    let o = parse_cmd(&["dune.part.two.2024.dv.2160p.web.h265-ethel.sample"])?;
    assert_eq!(
        o.out,
        "title: dune part two\nyear: 2024\nresolution: 2160p\ncodec: hevc\nsource: web\n\
         hdr: dv\ngroup: ethel\nsample: yes\n"
    );
    Ok(())
}

#[test]
fn every_field_prints_in_the_documented_order_with_its_label() -> TestResult {
    // Not a single real name has all of these at once, so the order is pinned across a few.
    let labels = |name: &str| -> Result<Vec<String>, Box<dyn Error>> {
        let o = parse_cmd(&[name])?;
        Ok(o.out
            .lines()
            .map(|l| l.split(':').next().unwrap_or_default().to_owned())
            .collect())
    };
    assert_eq!(
        labels("Show.2020.S01E01.1080p.BluRay.x265.HDR.Atmos.MULTI.PROPER.sample-GRP")?,
        [
            "title",
            "year",
            "season",
            "episode",
            "resolution",
            "codec",
            "source",
            "hdr",
            "audio",
            "languages",
            "edition",
            "group",
            "sample"
        ]
    );
    assert_eq!(
        labels("Show.S05.P.EXTRAS")?,
        ["title", "season", "extras", "bare"]
    );
    assert_eq!(
        labels("Show.S05.1080p.x264-GRP")?,
        [
            "title",
            "season",
            "season_pack",
            "resolution",
            "codec",
            "group"
        ]
    );
    assert_eq!(
        labels("Show.S01E01.1080p.x264-GRP")?,
        ["title", "season", "episode", "resolution", "codec", "group"]
    );
    Ok(())
}

#[test]
fn booleans_print_yes_and_bare_is_flagged() -> TestResult {
    assert!(
        parse_cmd(&["Babylon 5 S05E05"])?
            .out
            .ends_with("bare: yes\n")
    );
    assert!(
        parse_cmd(&["Babylon.5.S05.1080p.WEBRip.x265-RARBG"])?
            .out
            .contains("season_pack: yes\n")
    );
    assert!(
        parse_cmd(&["Babylon.5.S05P01.EXTRAS.iNTERNAL.DVDRip.x264-TABULARiA"])?
            .out
            .contains("extras: yes\n")
    );
    // A false boolean is not printed at all.
    let plain = parse_cmd(&["Babylon.5.S03E01.1080p.BluRay.x264-BORDURE"])?.out;
    assert!(!plain.contains("sample") && !plain.contains("bare") && !plain.contains("extras"));
    assert!(!plain.contains("season_pack"), "{plain}");
    Ok(())
}

#[test]
fn lists_are_comma_joined_and_episodes_expand() -> TestResult {
    let o = parse_cmd(&["Show.S02E02-E04.MULTI.GERMAN.PROPER.REPACK.1080p.x264-GRP"])?;
    assert!(o.out.contains("episode: 2,3,4\n"), "{}", o.out);
    assert!(o.out.contains("languages: multi,german\n"), "{}", o.out);
    assert!(o.out.contains("edition: proper,repack\n"), "{}", o.out);
    Ok(())
}

#[test]
fn several_names_are_separated_by_one_blank_line() -> TestResult {
    let o = parse_cmd(&["Babylon 5 S05E05", KEBAB])?;
    assert_eq!(o.code, 0);
    assert_eq!(
        o.out,
        "title: babylon 5\nseason: 5\nepisode: 5\nbare: yes\n\n\
         title: dune part two\nresolution: 2160p\ncodec: hevc\nsource: web-dl\nhdr: dv\n\
         audio: ddp5.1,atmos\ngroup: kebab\n"
    );
    Ok(())
}

#[test]
fn control_characters_in_a_name_never_reach_the_terminal() -> TestResult {
    let o = parse_cmd(&["Evil\u{1b}[31m.Show.S01E01.1080p.x264-GRP"])?;
    assert_eq!(o.code, 0);
    assert!(!o.out.contains('\u{1b}'), "{:?}", o.out);
    assert!(o.out.contains("title: evil 31m show\n"), "{:?}", o.out);
    Ok(())
}

#[test]
fn no_names_is_a_usage_error() -> TestResult {
    let o = parse_cmd(&[])?;
    assert_eq!(o.code, 2);
    assert!(o.out.is_empty());
    assert!(o.err.contains("<NAMES>"), "{}", o.err);
    Ok(())
}

/// A stdout that always fails, like a closed pipe.
struct Broken;

impl std::io::Write for Broken {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("closed"))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_broken_stdout_is_one_error_line_and_exit_1() -> TestResult {
    let env = |_: &str| None;
    let args = vec!["parse".to_owned(), KEBAB.to_owned()];
    let mut err = Vec::new();
    let code = usenaut_cli::run(&args, &env, &mut Broken, &mut err);
    let err = String::from_utf8(err)?;
    assert_eq!(code, 1);
    assert_eq!(err.trim_end().lines().count(), 1, "{err}");
    Ok(())
}
