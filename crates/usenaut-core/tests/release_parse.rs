//! Acceptance tests for G-02: the release-name parser, table-driven over real Easynews names.

use std::collections::HashSet;
use std::error::Error;
use std::path::PathBuf;

use serde::Deserialize;
use usenaut_core::release::{ParsedName, parse, title_matches};

type TestResult = Result<(), Box<dyn Error>>;

/// A parse flattened to plain values, so a table row and a real parse compare with one `==`.
#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Fields {
    title: Option<String>,
    year: Option<u16>,
    season: Option<u32>,
    episodes: Vec<u32>,
    season_pack: bool,
    extras: bool,
    resolution: Option<u16>,
    codec: Option<String>,
    source: Option<String>,
    hdr: Vec<String>,
    audio: Vec<String>,
    languages: Vec<String>,
    edition: Vec<String>,
    group: Option<String>,
    sample: bool,
    bare: bool,
}

#[derive(Debug, Deserialize)]
struct Row {
    #[serde(rename = "fn")]
    name: String,
    #[serde(flatten)]
    fields: Fields,
}

#[derive(Debug, Deserialize)]
struct Table {
    names: Vec<Row>,
}

fn flatten(p: ParsedName) -> Fields {
    Fields {
        title: p.title,
        year: p.year,
        season: p.season,
        episodes: p.episodes,
        season_pack: p.season_pack,
        extras: p.extras,
        resolution: p.resolution,
        codec: p.codec.map(|c| c.as_str().to_owned()),
        source: p.source.map(|s| s.as_str().to_owned()),
        hdr: p.hdr,
        audio: p.audio,
        languages: p.languages,
        edition: p.edition,
        group: p.group,
        sample: p.is_sample,
        bare: p.bare,
    }
}

fn load_table() -> Result<Table, Box<dyn Error>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/release-names.toml");
    Ok(toml::from_str(&std::fs::read_to_string(path)?)?)
}

fn fixture_names() -> Result<HashSet<String>, Box<dyn Error>> {
    fn walk(v: &serde_json::Value, out: &mut HashSet<String>) {
        match v {
            serde_json::Value::Object(map) => {
                if let Some(serde_json::Value::String(s)) = map.get("fn") {
                    out.insert(s.clone());
                }
                map.values().for_each(|v| walk(v, out));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/specs/easynews-api/fixtures");
    let mut out = HashSet::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            walk(
                &serde_json::from_str(&std::fs::read_to_string(path)?)?,
                &mut out,
            );
        }
    }
    Ok(out)
}

fn p(name: &str) -> Fields {
    flatten(parse(name))
}

#[test]
fn every_table_name_is_a_real_fixture_fn_and_there_are_enough() -> TestResult {
    let table = load_table()?;
    let real = fixture_names()?;
    assert!(table.names.len() >= 60, "only {} names", table.names.len());
    let unique: HashSet<&str> = table.names.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        unique.len(),
        table.names.len(),
        "duplicate names in the table"
    );
    for row in &table.names {
        assert!(real.contains(&row.name), "not a fixture fn: {}", row.name);
    }
    Ok(())
}

#[test]
fn the_table_parses_exactly() -> TestResult {
    let mut wrong = Vec::new();
    for row in load_table()?.names {
        let got = p(&row.name);
        if got != row.fields {
            wrong.push(format!(
                "{}\n  want {:?}\n  got  {got:?}",
                row.name, row.fields
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} mismatches:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    Ok(())
}

// --- the named acceptance cases, restated so a table edit cannot loosen them ---------------

#[test]
fn the_named_acceptance_cases() {
    let kebab = p("Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab");
    assert_eq!(kebab.resolution, Some(2160));
    assert_eq!(kebab.codec.as_deref(), Some("hevc"));
    assert_eq!(kebab.source.as_deref(), Some("web-dl"));
    assert_eq!(kebab.hdr, ["dv"]);
    assert!(kebab.audio.contains(&"atmos".to_owned()));
    assert_eq!(kebab.group.as_deref(), Some("kebab"));

    let sev = p("severance.2022.s02e01.multi.dv.2160p.web.h265-higgsboson");
    assert_eq!(
        (sev.year, sev.season, sev.episodes),
        (Some(2022), Some(2), vec![1])
    );
    assert_eq!(sev.languages, ["multi"]);

    assert_eq!(
        p("Babylon.5.S03E01.1080p.BluRay.x264-BORDURE")
            .group
            .as_deref(),
        Some("bordure")
    );
    assert!(p("dune.part.two.2024.dv.2160p.web.h265-ethel.sample").sample);
    let flame = p("dune.part.two.2024.polish.web.h264-flame-sample");
    assert!(flame.sample);
    assert_eq!(flame.group.as_deref(), Some("flame"));
    assert!(p("flame-dune.part.two.2024.pldub.dual.720p.bluray.x264-sample").sample);
    assert_eq!(
        p("babylon.5.s03e01.720p.bluray.x264-bordure.sample")
            .group
            .as_deref(),
        Some("bordure")
    );

    let mmi = p("BABYLON 5 - S05 E05 - LEARNING CURVE NTSC DVD DD5.1 x264 MMI");
    assert_eq!(
        (mmi.season, mmi.episodes.as_slice()),
        (Some(5), [5].as_slice())
    );
    assert_eq!(mmi.codec.as_deref(), Some("h264"));
    assert_eq!(mmi.source.as_deref(), Some("dvd"));
    assert_eq!(mmi.group.as_deref(), Some("mmi"));

    let extras = p("Babylon.5.S05P01.EXTRAS.iNTERNAL.DVDRip.x264-TABULARiA");
    assert_eq!(extras.season, Some(5));
    assert!(extras.episodes.is_empty() && extras.extras);

    let pack = p("Babylon.5.S05.1080p.WEBRip.x265-RARBG");
    assert!(pack.season_pack && pack.episodes.is_empty());
    assert_eq!(pack.season, Some(5));

    let bare = p("Babylon 5 S05E05");
    assert_eq!(
        (bare.season, bare.episodes.as_slice()),
        (Some(5), [5].as_slice())
    );
    assert!(bare.group.is_none() && bare.bare);

    let ts = p("Dune.Part.Two.English.HDTS.1080p-CxN-Will1869");
    assert_eq!(ts.source.as_deref(), Some("ts"));
    assert_eq!(ts.group.as_deref(), Some("will1869"));
    assert!(p("Babylon 5 - S03E02 - Bombenterror").group.is_none());
}

// --- every normalisation alias, each pinned on its own --------------------------------------

fn with_tag(tag: &str) -> Fields {
    p(&format!("Some.Show.2020.S01E01.{tag}.x265-GRP"))
}

#[test]
fn resolution_tags() {
    for (tag, want) in [
        ("2160p", 2160),
        ("1080p", 1080),
        ("720p", 720),
        ("576p", 576),
        ("480p", 480),
    ] {
        assert_eq!(with_tag(tag).resolution, Some(want), "{tag}");
    }
}

#[test]
fn codec_aliases() {
    for (name, want) in [
        ("Show.S01E01.1080p.AV1-GRP", "av1"),
        ("Show.S01E01.1080p.x265-GRP", "hevc"),
        ("Show.S01E01.1080p.h265-GRP", "hevc"),
        ("Show.S01E01.1080p.HEVC-GRP", "hevc"),
        ("Show.S01E01.1080p.H.265-GRP", "hevc"),
        ("Show.S01E01.1080p.x264-GRP", "h264"),
        ("Show.S01E01.1080p.h264-GRP", "h264"),
        ("Show.S01E01.1080p.AVC-GRP", "h264"),
        ("Show.S01E01.1080p.H.264-GRP", "h264"),
        ("Show.S01E01.1080p.XviD-GRP", "xvid"),
        ("Show.S01E01.1080p.DivX-GRP", "xvid"),
    ] {
        assert_eq!(p(name).codec.as_deref(), Some(want), "{name}");
    }
}

#[test]
fn source_aliases() {
    for (tag, want) in [
        ("Remux", "remux"),
        ("BluRay", "bluray"),
        ("BDRip", "bluray"),
        ("BRRip", "bluray"),
        ("WEB-DL", "web-dl"),
        ("WEBRip", "webrip"),
        ("WEB", "web"),
        ("HDTV", "hdtv"),
        ("PDTV", "hdtv"),
        ("DVDRip", "dvd"),
        ("DVD", "dvd"),
        ("CAM", "cam"),
        ("TS", "ts"),
        ("HDTS", "ts"),
        ("TELESYNC", "telesync"),
        ("TC", "telecine"),
        ("TELECINE", "telecine"),
        ("SCR", "screener"),
        ("SCREENER", "screener"),
    ] {
        let got = p(&format!("Some.Show.2020.{tag}.x264-GRP"));
        assert_eq!(got.source.as_deref(), Some(want), "{tag}");
    }
    // Remux outranks the BluRay it is cut from.
    assert_eq!(
        p("Some.Show.2020.1080p.BluRay.REMUX.AVC-GRP")
            .source
            .as_deref(),
        Some("remux")
    );
}

#[test]
fn hdr_audio_edition_and_language_aliases() {
    for (tag, want) in [
        ("HDR", "hdr"),
        ("HDR10", "hdr10"),
        ("HDR10+", "hdr10+"),
        ("DV", "dv"),
        ("DoVi", "dv"),
        ("HYBRID", "hybrid"),
    ] {
        assert_eq!(with_tag(tag).hdr, [want], "{tag}");
    }
    for (tag, want) in [
        ("Atmos", "atmos"),
        ("DDP5.1", "ddp5.1"),
        ("DD5.1", "dd5.1"),
        ("TrueHD", "truehd"),
        ("DTS-HD.MA", "dts-hd.ma"),
        ("AAC2.0", "aac2.0"),
        ("AAC.2.0", "aac2.0"),
        ("DD+", "ddp"),
        ("DD+5.1", "ddp5.1"),
    ] {
        assert_eq!(with_tag(tag).audio, [want], "{tag}");
    }
    for (tag, want) in [
        ("MULTI", "multi"),
        ("DUAL", "dual"),
        ("DL", "dl"),
        ("FRENCH", "french"),
        ("TRUEFRENCH", "french"),
        ("VFi", "french"),
        ("iTALiAN", "italian"),
        ("ITALIAN", "italian"),
        ("GERMAN", "german"),
        ("POLISH", "polish"),
        ("PLDUB", "polish"),
        ("LATIN.SPANISH", "latin spanish"),
        ("RUS", "rus"),
        ("NORDiC", "nordic"),
    ] {
        assert_eq!(with_tag(tag).languages, [want], "{tag}");
    }
    for (tag, want) in [
        ("PROPER", "proper"),
        ("REPACK", "repack"),
        ("REMASTERED", "remastered"),
        ("INTERNAL", "internal"),
        ("iNTERNAL", "internal"),
    ] {
        assert_eq!(with_tag(tag).edition, [want], "{tag}");
    }
}

#[test]
fn web_dl_is_one_source_not_web_plus_a_dl_language() {
    let got = p("Some.Show.2020.1080p.WEB-DL.x264-GRP");
    assert_eq!(got.source.as_deref(), Some("web-dl"));
    assert!(got.languages.is_empty(), "{:?}", got.languages);
}

// --- episodes -------------------------------------------------------------------------------

#[test]
fn episode_shapes() {
    assert_eq!(p("Show.S01E01E02.1080p.x264-GRP").episodes, [1, 2]);
    assert_eq!(p("Show.S01E01-E03.1080p.x264-GRP").episodes, [1, 2, 3]);
    assert_eq!(p("Show S05 E05 1080p x264").episodes, [5]);
    assert_eq!(p("Show.S12E103.x264").episodes, [103]);
    let pack = p("Show.S05.1080p.x264");
    assert!(pack.season_pack && pack.episodes.is_empty());
    let extras = p("Show.S05P01.EXTRAS.x264");
    assert!(extras.extras && !extras.season_pack && extras.episodes.is_empty());
    let data = p("Show.S05_Data.Files_Drakh");
    assert!(data.extras && !data.season_pack && data.episodes.is_empty());
    let marker = p("show.s05.extras.dvdrip.xvid-sfm");
    assert!(marker.extras && !marker.season_pack);
    // An underscore before an episode token is not an extras marker.
    let bd = p("Show (S05_E04)");
    assert!(!bd.extras && bd.episodes == [4]);
}

#[test]
fn bare_means_no_resolution_codec_or_source() {
    assert!(p("Babylon 5 S05E05").bare);
    assert!(!p("Babylon 5 S05E05 720p").bare);
    assert!(!p("Babylon 5 S05E05 x264").bare);
    assert!(!p("Babylon 5 S05E05 DVD").bare);
}

// --- year -----------------------------------------------------------------------------------

#[test]
fn the_year_rule() {
    // The first token is title, not a year.
    let a = p("2001.A.Space.Odyssey.1968.720p.BluRay.x264-GRP");
    assert_eq!(
        (a.year, a.title.as_deref()),
        (Some(1968), Some("2001 a space odyssey"))
    );
    // The last year before the first other marker wins.
    let b = p("Blade.Runner.2049.2017.1080p.BluRay.x264-GRP");
    assert_eq!(
        (b.year, b.title.as_deref()),
        (Some(2017), Some("blade runner 2049"))
    );
    // A year after the season marker is still the year, and the title stops at the season.
    let c = p("Severance.S02.2025.WEB-DL.x264");
    assert_eq!(
        (c.year, c.title.as_deref()),
        (Some(2025), Some("severance"))
    );
    // No year at all.
    assert_eq!(p("Severance.S02E01.1080p").year, None);
    // Not a year: resolution-like numbers.
    assert_eq!(p("Show.S01E01.2160p").year, None);
}

// --- sample forms and the group rule --------------------------------------------------------

#[test]
fn sample_forms_are_stripped_and_flagged() {
    let dot = p("show.s01e01.720p.x264-grp.sample");
    assert!(dot.sample);
    assert_eq!(dot.group.as_deref(), Some("grp"));
    let dash = p("show.s01e01.720p.x264-grp-sample");
    assert!(dash.sample);
    assert_eq!(dash.group.as_deref(), Some("grp"));
    let lead = p("sample-show.s01e01.720p.x264-grp");
    assert!(lead.sample);
    assert_eq!(lead.group.as_deref(), Some("grp"));
    assert_eq!(lead.title.as_deref(), Some("show"));
    let mid = p("show.s01e01.720p.x264.sample-grp");
    assert!(mid.sample);
    assert_eq!(mid.group.as_deref(), Some("grp"));
    // `sample` as a bare token anywhere.
    assert!(p("show.sample.s01e01").sample);
    // A name containing sample only as part of a longer word is not a sample.
    assert!(!p("show.samples.s01e01.720p.x264-grp").sample);
    assert!(!p("show.s01e01.720p.x264-grp").sample);
}

#[test]
fn a_trailing_bracket_tag_is_stripped_before_the_group_is_read() {
    let got = p("Show.S01E01.1080p.x264-GRP [rarbg]");
    assert_eq!(got.group.as_deref(), Some("grp"));
    let both = p("Show.S01E01.1080p.x264-GRP.sample [tag]");
    assert_eq!(both.group.as_deref(), Some("grp"));
    assert!(both.sample);
}

#[test]
fn the_group_rule_has_three_cases() {
    // 1. After the final dash, one token, with a tag before it.
    assert_eq!(p("Show.S01E01.1080p-GRP").group.as_deref(), Some("grp"));
    assert_eq!(p("Show.S01E01.DD5.1-GRP").group.as_deref(), Some("grp"));
    assert_eq!(
        p("Show.S01E01.WEB-DL.x264-A-Grp9").group.as_deref(),
        Some("grp9")
    );
    // ...but not when no tag precedes it...
    assert_eq!(p("Show.S01E01-GRP").group, None);
    // ...nor when the segment is more than one token.
    assert_eq!(p("Show.S01E01.1080p.x264-GRP.part1").group, None);
    assert_eq!(p("Show.S01E01.1080p.x264-GR P").group, None);
    assert_eq!(p("Show.S01E01.1080p.x264-GR_P").group, None);
    assert_eq!(p("Show - S01E01 - Gasohol 1080p").group, None);
    // ...nor when the segment is itself a tag (WEB-DL, DTS-HD).
    assert_eq!(p("Show.S01E01.1080p.WEB-DL").group, None);
    assert_eq!(p("Show.S01E01.1080p.DTS-HD").group, None);
    // 2. A single all-caps token at the very end after a codec or audio token.
    assert_eq!(
        p("Show S01E01 DD5.1 x264 MMI").group.as_deref(),
        Some("mmi")
    );
    assert_eq!(p("Show S01E01 x264 MMI9").group.as_deref(), Some("mmi9"));
    assert_eq!(
        p("Show S01E01 1080p MMI").group,
        None,
        "needs a codec or audio before"
    );
    assert_eq!(p("Show S01E01 x264 Mmi").group, None, "not all caps");
    assert_eq!(
        p("Show S01E01 x264 EXTRA STUFF").group,
        None,
        "the token before must be the tag"
    );
    assert_eq!(p("Show S01E01 x264 dd5.1 mmi").group, None, "lower case");
    assert_eq!(
        p("Show S01E01 x264 x265").group,
        None,
        "a codec is not a group"
    );
    // 3. Otherwise none.
    assert_eq!(p("Show S01E01").group, None);
    assert_eq!(p("Show.S01E01.1080p.x264").group, None);
}

#[test]
fn the_group_is_not_part_of_the_title() {
    let got = p("Show.S01E01.1080p.x264-Kebab");
    assert_eq!(got.title.as_deref(), Some("show"));
    assert_eq!(got.group.as_deref(), Some("kebab"));
}

#[test]
fn the_less_common_spellings() {
    for (name, want) in [
        ("Some.Show.2020.Blu.Ray.x264-GRP", "bluray"),
        ("Some.Show.2020.WEB.Rip.x264-GRP", "webrip"),
        ("Some.Show.2020.WEBDL.x264-GRP", "web-dl"),
        ("Some.Show.2020.HDCAM.x264-GRP", "cam"),
    ] {
        assert_eq!(p(name).source.as_deref(), Some(want), "{name}");
    }
    assert_eq!(
        p("Some.Show.2020.1080p.AVC1-GRP").codec.as_deref(),
        Some("h264")
    );
    assert_eq!(
        p("Some.Show.2020.1080p.X.265-GRP").codec.as_deref(),
        Some("hevc")
    );
    assert_eq!(p("Some.Show.2020.HDR10PLUS.x264-GRP").hdr, ["hdr10+"]);
    for (tag, want) in [
        ("VFF", "french"),
        ("VF2", "french"),
        ("SPANISH", "spanish"),
        ("ENGLISH", "english"),
        ("ENG", "english"),
        ("DANISH", "danish"),
        ("SWEDISH", "swedish"),
        ("NORWEGIAN", "norwegian"),
        ("DUTCH", "dutch"),
        ("FINNISH", "finnish"),
        ("PORTUGUESE", "portuguese"),
    ] {
        assert_eq!(with_tag(tag).languages, [want], "{tag}");
    }
    // The same tag twice is listed once.
    assert_eq!(
        p("Show.S01E01.GERMAN.DL.GERMAN.1080p").languages,
        ["german", "dl"]
    );
    // A spaced `latin` on its own is not a language.
    assert!(with_tag("LATIN").languages.is_empty());
}

#[test]
fn dts_and_channel_spellings() {
    assert_eq!(p("Show.S01E01.DTS-HD.x264").audio, ["dts-hd"]);
    assert_eq!(p("Show.S01E01.DTS-HD.MA.5.1.x264").audio, ["dts-hd.ma"]);
    assert_eq!(p("Show.S01E01.DTS-HD.MA5.1.x264").audio, ["dts-hd.ma"]);
    assert_eq!(p("Show.S01E01.DTS-HD.MASTER.x264").audio, ["dts-hd"]);
    assert_eq!(p("Show.S01E01.DTS.5.1.x264").audio, ["dts"]);
    assert_eq!(p("Show.S01E01.DDP5.x264").audio, ["ddp5"]);
    assert_eq!(p("Show.S01E01.DD51.x264").audio, ["dd5.1"]);
    assert_eq!(p("Show.S01E01.DDP.5.1.x264").audio, ["ddp5.1"]);
    assert_eq!(p("Show.S01E01.EAC3.5.1.x264").audio, ["eac3"]);
    assert_eq!(p("Show.S01E01.AC3.x264").audio, ["ac3"]);
    assert_eq!(p("Show.S01E01.AC3x.x264").audio, Vec::<String>::new());
    assert_eq!(p("Show.S01E01.DD123.x264").audio, Vec::<String>::new());
    // Channel digits belong to the audio tag, so a group may follow them.
    assert_eq!(
        p("Show S01E01 TrueHD 5 1 MMI").group.as_deref(),
        Some("mmi")
    );
    assert_eq!(p("Show S01E01 DTS 5 1 MMI").group.as_deref(), Some("mmi"));
    assert_eq!(
        p("Show S01E01 DTS-HD MA 5 1 MMI").group.as_deref(),
        Some("mmi")
    );
    assert_eq!(p("Show S01E01 AAC 2 0 MMI").group.as_deref(), Some("mmi"));
    assert_eq!(p("Show S01E01 H 264 MMI").group.as_deref(), Some("mmi"));
}

#[test]
fn a_title_may_start_with_a_word_that_is_also_a_tag() {
    let got = p("Dual.Survival.S01E01.1080p.x264-GRP");
    assert_eq!(got.title.as_deref(), Some("dual survival"));
    assert!(got.languages.is_empty());
    assert_eq!(p("Web.of.Lies.S01E01").source, None);
}

#[test]
fn episode_corners() {
    assert_eq!(p("Show.s04e02a.x264").episodes, [2]);
    // A range needs the dash; a dot just lists the next episode.
    assert_eq!(p("Show.S01E01.E03.x264").episodes, [1, 3]);
    assert_eq!(p("Show.S01E05-E03.x264").episodes, [3, 5]);
    assert_eq!(p("Show.S01E01E02E01.x264").episodes, [1, 2]);
    assert_eq!(p("Show.E01-E03.x264").episodes, [1, 2, 3]);
    assert_eq!(p("Show.S01E01E02-E04.x264").episodes, [1, 2, 3, 4]);
    // The first season marker wins; a later one is ignored.
    assert_eq!(p("Show.S01E01.S02E02.x264").season, Some(1));
    // A disc is a season-level release with no episode.
    let disc = p("Show.S01D02.COMPLETE.BLURAY");
    assert!(disc.season_pack && disc.episodes.is_empty());
    assert!(!disc.extras);
}

#[test]
fn junk_and_empty_names_do_not_panic() {
    for name in [
        "", " ", "-", "...", "[x]", "S", "E", "sample", "-sample", "x264", "1999", "ÃÂ·",
    ] {
        let _ = p(name);
    }
    assert_eq!(p("").title, None);
}

// --- fix round 1: titles that contain vocabulary words, and the corners the plants found ----

/// Hand-written (not fixture) names whose title holds a language, source or similar word.
#[test]
fn vocabulary_words_inside_a_title_stay_title_words() {
    let cases = [
        (
            "The.Italian.Job.2003.1080p.BluRay.x264-GRP",
            Fields {
                title: Some("the italian job".into()),
                year: Some(2003),
                resolution: Some(1080),
                codec: Some("h264".into()),
                source: Some("bluray".into()),
                group: Some("grp".into()),
                ..Fields::default()
            },
        ),
        (
            "The.English.Patient.1996.720p.BluRay.x264-GRP",
            Fields {
                title: Some("the english patient".into()),
                year: Some(1996),
                resolution: Some(720),
                codec: Some("h264".into()),
                source: Some("bluray".into()),
                group: Some("grp".into()),
                ..Fields::default()
            },
        ),
        (
            "The.French.Dispatch.2021.2160p.WEB-DL.DDP5.1.H.265-GRP",
            Fields {
                title: Some("the french dispatch".into()),
                year: Some(2021),
                resolution: Some(2160),
                codec: Some("hevc".into()),
                source: Some("web-dl".into()),
                audio: vec!["ddp5.1".into()],
                group: Some("grp".into()),
                ..Fields::default()
            },
        ),
        (
            "Charlottes.Web.2006.1080p.BluRay.x264-GRP",
            Fields {
                title: Some("charlottes web".into()),
                year: Some(2006),
                resolution: Some(1080),
                codec: Some("h264".into()),
                source: Some("bluray".into()),
                group: Some("grp".into()),
                ..Fields::default()
            },
        ),
        (
            "Dark.Web.Cicada.3301.2021.1080p.BluRay.x264-GRP",
            Fields {
                title: Some("dark web cicada 3301".into()),
                year: Some(2021),
                resolution: Some(1080),
                codec: Some("h264".into()),
                source: Some("bluray".into()),
                group: Some("grp".into()),
                ..Fields::default()
            },
        ),
    ];
    for (name, want) in cases {
        assert_eq!(p(name), want, "{name}");
    }
    // Hard tags before the year keep today's behaviour: the title still stops there.
    let late = p("Show.S01E01.GERMAN.2003.1080p.x264-GRP");
    assert_eq!(late.title.as_deref(), Some("show"));
    assert_eq!(late.languages, ["german"]);
    // A year with the tags after it still reads them.
    let after = p("Movie.2003.GERMAN.WEB.1080p.x264-GRP");
    assert_eq!(after.languages, ["german"]);
    assert_eq!(after.source.as_deref(), Some("web"));
    // Any hard tag before the year (episode, codec, audio) keeps the words after it as tags.
    assert_eq!(p("Show.E01.ITALIAN.2003").languages, ["italian"]);
    assert_eq!(p("Show.x264.ITALIAN.2003").languages, ["italian"]);
    assert_eq!(p("Show.DDP5.1.ITALIAN.2003").languages, ["italian"]);
    // A word that ends a title before a year is not a title word if a hard tag precedes it.
    assert_eq!(p("Movie.1080p.ITALIAN.2003").languages, ["italian"]);
}

#[test]
fn blocked_and_scene_only_words_are_tags_even_before_a_year() {
    let ts = p("Movie.HDTS.2024.x264");
    assert_eq!(
        (ts.source.as_deref(), ts.title.as_deref()),
        (Some("ts"), Some("movie"))
    );
    let cam = p("Movie.CAM.2024");
    assert_eq!(cam.source.as_deref(), Some("cam"));
    assert!(!cam.bare);
    assert_eq!(p("Movie.TS.2024.XviD").source.as_deref(), Some("ts"));
    assert_eq!(p("Movie.HDCAM.2024.x264").source.as_deref(), Some("cam"));
    assert_eq!(p("Movie.TELESYNC.2024").source.as_deref(), Some("telesync"));
    assert_eq!(p("Movie.TC.2024").source.as_deref(), Some("telecine"));
    assert_eq!(p("Movie.SCR.2024").source.as_deref(), Some("screener"));
    let fr = p("Movie.TRUEFRENCH.2020.1080p.BluRay.x264-GRP");
    assert_eq!(
        (fr.languages, fr.title.as_deref()),
        (vec!["french".to_owned()], Some("movie"))
    );
    assert_eq!(
        p("Movie.MULTi.2020.1080p.BluRay.x264-GRP").languages,
        ["multi"]
    );
    // Each scene-only word, before a year, stays a tag.
    for (name, field) in [
        ("Movie.VFi.2020", "languages"),
        ("Movie.PLDUB.2020", "languages"),
        ("Movie.DL.2020", "languages"),
        ("Movie.REMASTERED.2020", "edition"),
        ("Movie.REPACK.2020", "edition"),
        ("Movie.INTERNAL.2020", "edition"),
        ("Movie.HDR10.2020", "hdr"),
        ("Movie.HDR10PLUS.2020", "hdr"),
        ("Movie.HDR10+.2020", "hdr"),
        ("Movie.DoVi.2020", "hdr"),
        ("Movie.REMUX.2020", "source"),
        ("Movie.BDRip.2020", "source"),
        ("Movie.DVDRip.2020", "source"),
        ("Movie.WEBRip.2020", "source"),
        ("Movie.WEB-DL.2020", "source"),
        ("Movie.HDTV.2020", "source"),
        ("Movie.BluRay.2020", "source"),
    ] {
        let got = p(name);
        assert_eq!(got.title.as_deref(), Some("movie"), "{name}");
        let present = match field {
            "languages" => !got.languages.is_empty(),
            "edition" => !got.edition.is_empty(),
            "hdr" => !got.hdr.is_empty(),
            _ => got.source.is_some(),
        };
        assert!(present, "{name}: {got:?}");
    }
}

#[test]
fn soft_words_before_a_year_are_title_words() {
    let cases = [
        ("The.Hybrid.2014.1080p.BluRay.x264-GRP", "the hybrid"),
        ("The.Proper.Way.2020.1080p.WEB.x264-GRP", "the proper way"),
        ("The.Dual.Life.2019.1080p", "the dual life"),
        ("The.DV.Show.2018.1080p.WEB", "the dv show"),
        ("The.HDR.Show.2018.1080p.WEB", "the hdr show"),
        ("The.Extras.2018.1080p.WEB", "the extras"),
    ];
    for (name, title) in cases {
        let got = p(name);
        assert_eq!(got.title.as_deref(), Some(title), "{name}");
        assert!(
            got.hdr.is_empty() && got.edition.is_empty(),
            "{name}: {got:?}"
        );
        assert!(got.languages.is_empty() && !got.extras, "{name}: {got:?}");
    }
    let fr = p("Movie.VFF.2019.1080p");
    assert_eq!(
        (fr.title.as_deref(), fr.languages),
        (Some("movie"), vec!["french".to_owned()])
    );
    let fr2 = p("Movie.VF2.2019.1080p");
    assert_eq!(
        (fr2.title.as_deref(), fr2.languages),
        (Some("movie"), vec!["french".to_owned()])
    );
}

/// A tag in the last token is never a group, however it is spelled; found by `make mutants`.
#[test]
fn a_tag_in_the_last_token_is_not_a_group() {
    assert_eq!(p("Show.x264-S05E05").group, None);
    assert_eq!(p("Show.x264-E01").group, None);
    assert_eq!(p("Show.x264.E01-E02").group, None);
    assert_eq!(p("Show.x264-1080p").group, None);
    assert_eq!(p("Show.1080p-x264").group, None);
    assert_eq!(p("Show.x264-GERMAN").group, None);
    assert_eq!(
        p("Show.x264.Season.2.Episode.3-GRP").group.as_deref(),
        Some("grp")
    );
    assert_eq!(
        p("Show.Foo.x264.Latin.Spanish-GRP").group.as_deref(),
        Some("grp")
    );
    // `sample` must be a word of its own to be a sample marker.
    let glued = p("Show.1080p.x264-GRPsample");
    assert_eq!(glued.group.as_deref(), Some("grpsample"));
    assert!(!glued.sample);
}

#[test]
fn several_episode_tokens_after_a_lone_or_spaced_episode() {
    let a = p("Show.E01-E02-E03.1080p.x264-GRP");
    assert_eq!((a.episodes, a.resolution), (vec![1, 2, 3], Some(1080)));
    let b = p("Show S05 E05 E06 E07 1080p x264");
    assert_eq!((b.episodes, b.resolution), (vec![5, 6, 7], Some(1080)));
}

#[test]
fn half_a_two_token_tag_is_not_a_tag() {
    assert_eq!(p("Show.2020.Blu.x264").source, None);
    assert_eq!(p("Show.2020.X.Marks.1080p").codec, None);
    assert_eq!(p("Show.2020.H.Foo.1080p").codec, None);
}

#[test]
fn an_underscore_after_the_season_is_extras_only_before_a_name() {
    let pack = p("Show_S05_1080p_WEB_x264-GRP");
    assert!(pack.season_pack && !pack.extras, "{pack:?}");
    for tag in ["x264", "WEB", "GERMAN", "2020", "E04", "1080p", "DDP5"] {
        let got = p(&format!("Show_S05_{tag}_Rest"));
        assert!(!got.extras, "{tag}: {got:?}");
    }
    assert!(p("Show.S05_Data.Files_Drakh").extras);
    // A season marker repeated many times must not recurse without bound.
    let long = vec!["S05"; 20_000].join("_");
    assert_eq!(p(&long).season, Some(5));
}

#[test]
fn corners_the_mutation_run_found() {
    // A codec alone before the final dash is enough for a group.
    assert_eq!(p("show.s01e01.x264-grp").group.as_deref(), Some("grp"));
    // Year bounds.
    assert_eq!(p("Casablanca.1942.1080p.BluRay.x264-GRP").year, Some(1942));
    assert_eq!(p("Show.1900.1080p.x264").year, Some(1900));
    assert_eq!(p("Show.2099.1080p.x264").year, Some(2099));
    assert_eq!(p("Show.1899.1080p.x264").year, None);
    assert_eq!(p("Show.2100.1080p.x264").year, None);
    // S05P01 alone is an extras release.
    let e = p("Show.S05P01.DVDRip.x264-GRP");
    assert!(e.extras && !e.season_pack && e.episodes.is_empty());
    // The bracket tag may follow the sample marker.
    let b = p("Show.S01E01.1080p.x264-GRP [tag].sample");
    assert_eq!(b.group.as_deref(), Some("grp"));
    assert!(b.sample);
    // Any separator may precede a trailing sample.
    assert_eq!(
        p("show_s01e01_720p_x264-grp_sample").group.as_deref(),
        Some("grp")
    );
    assert_eq!(
        p("Show S01E01 x264 MMI sample").group.as_deref(),
        Some("mmi")
    );
    // An empty segment after the last dash is not a group.
    assert_eq!(p("Show.1080p.x264.GRP-").group.as_deref(), Some("grp"));
    // The group token leaves the title, and the last matching token is the one removed.
    assert_eq!(
        p("Flame.2020.1080p.x264-FLAME").title.as_deref(),
        Some("flame")
    );
    let numeric = p("Movie.1080p.x264-2020");
    assert_eq!(
        (numeric.group.as_deref(), numeric.year),
        (Some("2020"), None)
    );
    // An all-caps group needs a letter.
    assert_eq!(p("Show S01E01 x264 2020").group, None);
    assert_eq!(p("Show S01E01 x264 1234").group, None);
    // Aliases and channel digits.
    assert_eq!(p("Some.Show.2020.X.264-GRP").codec.as_deref(), Some("h264"));
    assert_eq!(p("Show S01E01 AC3 5 1 MMI").group.as_deref(), Some("mmi"));
    // The first tag of a kind wins.
    assert_eq!(
        p("Show.2020.BluRay.WEB.x264").source.as_deref(),
        Some("bluray")
    );
    assert_eq!(
        p("Show.2020.WEB.BluRay.x264").source.as_deref(),
        Some("web")
    );
    assert_eq!(p("Show.2020.x264.x265").codec.as_deref(), Some("h264"));
    assert_eq!(p("Show.2020.720p.1080p").resolution, Some(720));
    // A repeated audio tag is listed once.
    assert_eq!(p("Show.2020.AAC.AAC.x264").audio, ["aac"]);
    // Episode ranges: the dash is needed, the span is capped at 100, and it must ascend.
    assert_eq!(p("Show.S01E01-E101.x264").episodes.len(), 101);
    assert_eq!(p("Show.S01E01-E102.x264").episodes, [1, 102]);
    assert_eq!(p("Show.S01E02-E02.x264").episodes, [2]);
    // Two SxxEyy tokens: the first wins, and a later one is not appended.
    let two = p("Show.S01E01.S02E02.x264");
    assert_eq!((two.season, two.episodes), (Some(1), vec![1]));
    // A lone episode takes up to three digits.
    assert_eq!(p("Show.E123.x264").episodes, [123]);
    assert!(p("Show.E1234.x264").episodes.is_empty());
}

// --- title_matches --------------------------------------------------------------------------

#[test]
fn the_bear_matches_only_the_bear() {
    let m = |name: &str| title_matches(name, "The Bear", None);
    assert!(m(
        "The.Bear.S02E01.Beef.1080p.DSNP.WEB-DL.DDP5.1.H.264-FLUX"
    ));
    assert!(m("The Bear S02E05"));
    assert!(m("the.bear.s02e01.german.dl.1080p.web.h264-wayne"));
    assert!(m("Bear.S02E01"), "a leading The is optional in the name");
    assert!(m("THE_BEAR_S02E01"));
    assert!(!m(
        "B.J. and the Bear - S02E01 - Snow White and the Seven Lady Truckers Part 1"
    ));
    assert!(!m("the.yogi.bear.show.s02e04.internal.dvdrip.xvid-runner"));
    assert!(!m("the.island.with.bear.grylls.s02e01.1080p"));
    assert!(!m("Gummi.Bears.S02E01"));
    assert!(
        !m("Spacecenter The Bear S02E01"),
        "the title is at the start"
    );
}

#[test]
fn a_leading_the_is_optional_in_the_canonical_title_too() {
    assert!(title_matches("Bear.S02E01", "The Bear", None));
    assert!(title_matches("The.Bear.S02E01", "Bear", None));
    assert!(title_matches("The.Bear.S02E01", "the bear", None));
}

#[test]
fn babylon_5_compact_and_spaced() {
    let m = |name: &str| title_matches(name, "Babylon 5", None);
    assert!(m("BABYLON5 S03E01"));
    assert!(m("Babylon5_S03E01"));
    assert!(m(
        "BABYLON 5 - S05 E05 - LEARNING CURVE NTSC DVD DD5.1 x264 MMI"
    ));
    assert!(m("Babylon.5.S03E01.1080p.BluRay.x264-BORDURE"));
    assert!(m("babylon-5-s03e01"));
    assert!(!m(
        "Babylon.Berlin.S03E01.GERMAN.1080p.WEB.H264.DD5.1-DERMAGiC"
    ));
    assert!(!m("Hotel.Babylon.S03E01.1080p.WEB-DL.x264-NGP"));
    assert!(!m("Spacecenter Babylon 5 S03e09"));
    assert!(!m("Babylon.50.S03E01"));
    assert!(!m("Babylon"));
    assert!(!m(""));
    assert!(!title_matches("Babylon.5.S03E01", "", None));
    assert!(!title_matches("Babylon.5.S03E01", " - ", None));
    assert!(title_matches(
        "Greys.Anatomy.S01E01",
        "Grey's Anatomy",
        None
    ));
}

#[test]
fn a_typed_year_only_rules_out_a_different_year_right_after_the_title() {
    let m = |name: &str, y: Option<u16>| title_matches(name, "Babylon 5", y);
    assert!(m("Babylon.5.1993.S03E01.1080p", Some(1993)));
    assert!(m("Babylon.5.(1993).S03E01", Some(1993)));
    assert!(
        m("BABYLON5 S03E01", Some(1993)),
        "no year after the title still matches"
    );
    assert!(!m("Babylon.5.2014.S03E01.1080p", Some(1993)));
    assert!(m("Babylon.5.2014.S03E01.1080p", Some(2014)));
    assert!(
        m("Babylon.5.2014.S03E01.1080p", None),
        "no year given: any year matches"
    );
    // A year later in the name is not "right after the title".
    assert!(m("Babylon.5.S03E01.2014.1080p", Some(1993)));
}
