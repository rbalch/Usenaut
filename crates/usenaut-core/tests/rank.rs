//! Acceptance tests for G-03: candidates, the hard filter and additive scoring, over the
//! recorded fixtures with the shipped default prefs, plus synthetic rows for what no fixture
//! row proves. Nothing here touches the network.

use std::error::Error;
use std::path::PathBuf;

use serde_json::{Value, json};
use usenaut_core::config::BehaviourConfig;
use usenaut_core::easynews::{Row, SearchPage};
use usenaut_core::llm::{Advice, AdviceSource};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::rank::{
    Candidate, Ranking, ScorePart, Scored, apply_advice, candidates, rank, rank_for_movie, reasons,
    score,
};
use usenaut_core::release::{Codec, title_matches};
use usenaut_core::request::{Request, parse_request};

type TestResult = Result<(), Box<dyn Error>>;

const KEBAB: &str = "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab";
const ILDRAGONERO: &str = "Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-ildragonero2";
const DUNE_AVI: &str = "Dune - Part two";
const GIB: u64 = 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

fn fixture_rows(name: &str) -> Result<Vec<Row>, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    let page: SearchPage = serde_json::from_str(&std::fs::read_to_string(p)?)?;
    Ok(page.rows)
}

fn default_prefs() -> Result<VideoPrefs, Box<dyn Error>> {
    Ok(VideoPrefs::defaults()?)
}

fn prefs(text: &str) -> Result<VideoPrefs, Box<dyn Error>> {
    Ok(VideoPrefs::from_toml_str(text)?)
}

fn rank_with(rows: &[Row], text: &str, p: &VideoPrefs) -> Ranking {
    rank(rows, &parse_request(text), p, &BehaviourConfig::default())
}

fn dune(p: &VideoPrefs) -> Result<Ranking, Box<dyn Error>> {
    Ok(rank_with(
        &fixture_rows("movie-dune-part-two.json")?,
        "dune part two",
        p,
    ))
}

fn dropped<'a>(r: &'a Ranking, name: &str) -> Result<&'a [String], Box<dyn Error>> {
    r.dropped
        .iter()
        .find(|d| d.candidate.row.name == name)
        .map(|d| d.reasons.as_slice())
        .ok_or_else(|| format!("{name} should be dropped").into())
}

fn has(reasons: &[String], reason: &str) -> bool {
    reasons.iter().any(|r| r == reason)
}

fn kept_names(r: &Ranking) -> Vec<&str> {
    r.candidates
        .iter()
        .map(|s| s.candidate.row.name.as_str())
        .collect()
}

// --- synthetic rows -----------------------------------------------------------------------

/// A well-formed 1080p WEB-DL row; tests change the fields they care about.
fn json_row(name: &str) -> Value {
    json!({
        "hash": format!("hash-{name}"),
        "fn": name,
        "extension": ".mkv",
        "rawSize": 6 * GIB,
        "runtime": 7200,
        "xres": 1920,
        "yres": 1080,
        "vcodec": "H264",
        "alangs": ["eng"],
        "passwd": false,
        "virus": false,
        "ts": 1_700_000_000,
        "type": "VIDEO",
        "sig": "sig",
    })
}

fn to_row(v: Value) -> Result<Row, Box<dyn Error>> {
    Ok(serde_json::from_value(v)?)
}

fn row(name: &str) -> Result<Row, Box<dyn Error>> {
    to_row(json_row(name))
}

fn row_with(name: &str, changes: &[(&str, Value)]) -> Result<Row, Box<dyn Error>> {
    let mut v = json_row(name);
    for (k, val) in changes {
        v[*k] = val.clone();
    }
    to_row(v)
}

fn candidate(row: &Row) -> Candidate {
    Candidate::from_row(row)
}

fn parts(row: &Row, p: &VideoPrefs) -> Vec<ScorePart> {
    score(&candidate(row), p)
}

fn total(parts: &[ScorePart]) -> i32 {
    parts.iter().map(|p| p.points).sum()
}

/// The points of the named component (summed when it appears more than once), or 0.
fn points(parts: &[ScorePart], component: &str) -> i32 {
    parts
        .iter()
        .filter(|p| p.component == component)
        .map(|p| p.points)
        .sum()
}

fn movie_reasons(row: &Row, p: &VideoPrefs) -> Vec<String> {
    reasons(&candidate(row), &parse_request("test movie 2020"), p)
}

const MOVIE: &str = "Test.Movie.2020.1080p.WEB-DL.x264-GRP";

// --- Dune ------------------------------------------------------------------------------

#[test]
fn dune_kebab_is_first_and_the_only_clear_winner_of_three_survivors() -> TestResult {
    let r = dune(&default_prefs()?)?;
    assert_eq!(r.candidates.len(), 3, "{:?}", kept_names(&r));
    assert_eq!(r.dropped.len(), 43);
    assert_eq!(r.candidates[0].candidate.row.name, KEBAB);
    let mut names = kept_names(&r);
    names.sort_unstable();
    let mut want = [KEBAB, ILDRAGONERO, DUNE_AVI];
    want.sort_unstable();
    assert_eq!(names, want);
    assert!(r.clear_winner, "Kebab wins by the default margin");
    let scores: Vec<i32> = r.candidates.iter().map(|s| s.score).collect();
    assert!(
        scores.windows(2).all(|w| w[0] >= w[1]),
        "best first: {scores:?}"
    );
    Ok(())
}

#[test]
fn dune_samples_dubs_hdts_and_off_title_rows_are_dropped_with_their_reasons() -> TestResult {
    let r = dune(&default_prefs()?)?;
    let mut samples = 0;
    for d in &r.dropped {
        let c = &d.candidate;
        let name = c.row.name.to_lowercase();
        if name.contains("sample") {
            samples += 1;
            assert!(has(&d.reasons, "sample"), "{name}: {:?}", d.reasons);
            let langs = c.row.alangs.as_deref().unwrap_or_default();
            if langs.iter().any(|l| l == "eng") {
                assert!(
                    !has(&d.reasons, "no English audio"),
                    "{name}: {:?}",
                    d.reasons
                );
            } else {
                // German, French and Italian dubs.
                assert!(
                    has(&d.reasons, "no English audio"),
                    "{name}: {:?}",
                    d.reasons
                );
            }
        }
    }
    assert_eq!(samples, 39, "sample rows");
    // The Polish samples have English as a second track: sample, but not a missing language.
    let polish: Vec<_> = r
        .dropped
        .iter()
        .filter(|d| {
            d.candidate
                .row
                .alangs
                .as_deref()
                .is_some_and(|l| l == ["pol", "eng"])
        })
        .collect();
    assert!(!polish.is_empty());
    for d in polish {
        assert!(has(&d.reasons, "sample"), "{:?}", d.reasons);
        assert!(!has(&d.reasons, "no English audio"), "{:?}", d.reasons);
    }
    let hdts = r
        .dropped
        .iter()
        .find(|d| d.candidate.row.name.contains("HDTS"))
        .ok_or("the HDTS row")?;
    assert!(
        has(&hdts.reasons, "blocked source ts"),
        "{:?}",
        hdts.reasons
    );
    for needle in ["Maspalomas", "nicola_dunes_", "Dune (EU)"] {
        let d = r
            .dropped
            .iter()
            .find(|d| d.candidate.row.name.contains(needle))
            .ok_or(needle)?;
        assert!(
            has(&d.reasons, "title mismatch"),
            "{needle}: {:?}",
            d.reasons
        );
    }
    Ok(())
}

#[test]
fn every_breakdown_adds_up_to_its_score() -> TestResult {
    let p = default_prefs()?;
    let mut checked = 0;
    for (file, text) in [
        ("movie-dune-part-two.json", "dune part two"),
        ("tv-babylon5-s03e01.json", "babylon 5 s03e01"),
        ("season-babylon5-s05-p1.json", "babylon 5 s05"),
    ] {
        let r = rank_with(&fixture_rows(file)?, text, &p);
        for s in &r.candidates {
            assert_eq!(total(&s.parts), s.score, "{}", s.candidate.row.name);
            assert!(!s.parts.is_empty());
            checked += 1;
        }
    }
    assert!(checked > 20, "{checked} candidates checked");
    Ok(())
}

#[test]
fn the_default_breakdown_for_kebab_is_what_the_prefs_say() -> TestResult {
    let p = default_prefs()?;
    let r = dune(&p)?;
    let kebab = &r.candidates[0];
    // resolution 2160p first of 3, web-dl third of 5, hevc in the second of 2 codec tiers.
    assert_eq!(points(&kebab.parts, "resolution"), 40);
    assert_eq!(points(&kebab.parts, "source"), 18);
    assert_eq!(points(&kebab.parts, "codec"), 10);
    // 23.0 GiB in 9947 s is 8.3 GiB/h, inside the web-dl band.
    assert_eq!(points(&kebab.parts, "size"), 20);
    assert_eq!(points(&kebab.parts, "hdr"), -40);
    assert!(
        kebab
            .parts
            .iter()
            .any(|x| x.component == "hdr" && x.detail == "DV, no fallback"),
        "{:?}",
        kebab.parts
    );
    assert_eq!(points(&kebab.parts, "audio"), 3);
    assert_eq!(kebab.score, 51);
    Ok(())
}

#[test]
fn prefs_drive_the_result() -> TestResult {
    let default = dune(&default_prefs()?)?;
    let p = prefs("[quality]\nresolutions = [\"1080p\", \"2160p\", \"720p\"]\n")?;
    let flipped = dune(&p)?;
    assert_eq!(flipped.candidates[0].candidate.row.name, ILDRAGONERO);
    let res = |r: &Ranking, name: &str| -> Result<i32, Box<dyn Error>> {
        let s = r
            .candidates
            .iter()
            .find(|s| s.candidate.row.name == name)
            .ok_or(name.to_owned())?;
        Ok(points(&s.parts, "resolution"))
    };
    assert_ne!(res(&default, KEBAB)?, res(&flipped, KEBAB)?);
    assert_ne!(res(&default, ILDRAGONERO)?, res(&flipped, ILDRAGONERO)?);
    assert_eq!(
        (res(&flipped, ILDRAGONERO)?, res(&flipped, KEBAB)?),
        (40, 27)
    );
    Ok(())
}

#[test]
fn hard_limits_hold_whatever_the_weights() -> TestResult {
    for text in [
        "[limits]\nmax_size_gb = 20\n",
        "[limits]\nmax_size_gb = 20\n[weights]\nresolution = 1000\nsource = 1000\ncodec = 1000\nsize = 1000\nhdr = 1000\naudio = 1000\n",
    ] {
        let r = dune(&prefs(text)?)?;
        assert!(has(dropped(&r, KEBAB)?, "too large"), "{text}");
        assert!(!kept_names(&r).contains(&KEBAB));
    }
    Ok(())
}

// --- Babylon 5 S03E01 -----------------------------------------------------------------------

#[test]
fn babylon_title_language_and_episode_reasons() -> TestResult {
    let rows = fixture_rows("tv-babylon5-s03e01.json")?;
    let r = rank_with(&rows, "babylon 5 s03e01", &default_prefs()?);
    let mut checked = [0usize; 4];
    for d in &r.dropped {
        let name = d.candidate.row.name.as_str();
        let lower = name.to_lowercase();
        let bytes = name.as_bytes();
        let untitled = bytes.len() > 3
            && bytes[0] == b'S'
            && bytes[1].is_ascii_digit()
            && bytes[2].is_ascii_digit();
        if lower.starts_with("babylon berlin")
            || lower.contains("hotel babylon")
            || lower.contains("hotel.babylon")
            || lower.starts_with("spacecenter babylon 5")
            || untitled
        {
            assert!(has(&d.reasons, "title mismatch"), "{name}: {:?}", d.reasons);
            checked[0] += 1;
        }
        if name == "BABYLON5 S03E01" || name.starts_with("Babylon.5.1993.S03E01.VFi") {
            assert!(
                has(&d.reasons, "no English audio"),
                "{name}: {:?}",
                d.reasons
            );
            checked[1] += 1;
        }
        let squashed: String = lower.chars().filter(char::is_ascii_alphanumeric).collect();
        if title_matches(name, "babylon 5", None) && !squashed.contains("s03e01") {
            assert!(has(&d.reasons, "wrong episode"), "{name}: {:?}", d.reasons);
            checked[2] += 1;
        }
    }
    // Every dropped-or-kept row the criterion names was seen.
    checked[3] = r
        .candidates
        .iter()
        .filter(|s| s.candidate.row.name.starts_with("Babylon.5.S03E01"))
        .count();
    assert!(checked[0] >= 30, "{checked:?}");
    assert_eq!(checked[1], 2, "{checked:?}");
    assert!(checked[2] >= 10, "{checked:?}");
    assert!(checked[3] >= 5, "{checked:?}");
    // The untitled and Berlin rows never survive.
    for s in &r.candidates {
        let n = &s.candidate.row.name;
        assert!(title_matches(n, "babylon 5", None), "{n}");
    }
    Ok(())
}

// --- request kinds and TV matching ----------------------------------------------------------

fn tv_outcome(text: &str, names: &[&str]) -> Result<Ranking, Box<dyn Error>> {
    let rows = names
        .iter()
        .map(|n| row(n))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rank_with(&rows, text, &default_prefs()?))
}

#[test]
fn a_season_request_keeps_packs_and_single_episodes_of_that_season() -> TestResult {
    let kept = "Show.S02.1080p.WEB-DL.x264-GRP";
    let single = "Show.S02E03.1080p.WEB-DL.x264-GRP";
    let other = "Show.S03E01.1080p.WEB-DL.x264-GRP";
    let extras = "Show.S02.EXTRAS.1080p.WEB-DL.x264-GRP";
    let bare = "Show.1080p.WEB-DL.x264-GRP";
    let r = tv_outcome("show s02", &[kept, single, other, extras, bare])?;
    let mut names = kept_names(&r);
    names.sort_unstable();
    assert_eq!(names, [kept, single]);
    assert_eq!(dropped(&r, other)?, ["wrong season"]);
    assert_eq!(dropped(&r, bare)?, ["wrong season"]);
    assert_eq!(dropped(&r, extras)?, ["extras"]);
    Ok(())
}

#[test]
fn an_episode_request_matches_episodes_not_packs() -> TestResult {
    let exact = "Show.S02E02.1080p.WEB-DL.x264-GRP";
    let double = "Show.S02E01E02.1080p.WEB-DL.x264-GRP";
    let range = "Show.S02E01-E03.1080p.WEB-DL.x264-GRP";
    let pack = "Show.S02.1080p.WEB-DL.x264-GRP";
    let next = "Show.S02E03.1080p.WEB-DL.x264-GRP";
    let season_one = "Show.S01E02.1080p.WEB-DL.x264-GRP";
    let extras = "Show.S02.EXTRAS.1080p.WEB-DL.x264-GRP";
    let r = tv_outcome(
        "show s02e02",
        &[exact, double, range, pack, next, season_one, extras],
    )?;
    let mut names = kept_names(&r);
    names.sort_unstable();
    let mut want = [exact, double, range];
    want.sort_unstable();
    assert_eq!(names, want);
    for name in [pack, next, season_one] {
        assert_eq!(dropped(&r, name)?, ["wrong episode"], "{name}");
    }
    assert_eq!(dropped(&r, extras)?, ["extras"]);
    Ok(())
}

#[test]
fn an_episode_range_request_keeps_any_requested_episode() -> TestResult {
    let two = "Show.S02E02.1080p.WEB-DL.x264-GRP";
    let four = "Show.S02E04.1080p.WEB-DL.x264-GRP";
    let r = tv_outcome("show s02e01-e03", &[two, four])?;
    assert_eq!(kept_names(&r), [two]);
    assert_eq!(dropped(&r, four)?, ["wrong episode"]);
    Ok(())
}

#[test]
fn a_movie_request_ignores_season_and_episode() -> TestResult {
    let r = tv_outcome("show", &["Show.S02E02.1080p.WEB-DL.x264-GRP"])?;
    assert_eq!(r.candidates.len(), 1);
    Ok(())
}

// --- the hard filter ------------------------------------------------------------------------

#[test]
fn a_clean_row_passes() -> TestResult {
    assert!(movie_reasons(&row(MOVIE)?, &default_prefs()?).is_empty());
    Ok(())
}

#[test]
fn passwords_viruses_samples_and_short_runtimes_are_dropped() -> TestResult {
    let p = default_prefs()?;
    let case = |changes: &[(&str, Value)]| -> Result<Vec<String>, Box<dyn Error>> {
        Ok(movie_reasons(&row_with(MOVIE, changes)?, &p))
    };
    assert_eq!(case(&[("passwd", json!(true))])?, ["password protected"]);
    assert_eq!(case(&[("virus", json!(true))])?, ["virus"]);
    assert_eq!(case(&[("runtime", json!(599))])?, ["sample"]);
    assert!(case(&[("runtime", json!(600))])?.is_empty());
    assert!(case(&[("runtime", Value::Null)])?.is_empty());
    let sample = movie_reasons(&row("Test.Movie.2020.1080p.WEB-DL.x264-GRP.sample")?, &p);
    assert_eq!(sample, ["sample"]);
    Ok(())
}

#[test]
fn blocked_sources_are_named_in_the_reason() -> TestResult {
    let p = default_prefs()?;
    for (tag, source) in [
        ("CAM", "cam"),
        ("HDTS", "ts"),
        ("TELESYNC", "telesync"),
        ("TC", "telecine"),
        ("SCR", "screener"),
    ] {
        let r = movie_reasons(&row(&format!("Test.Movie.2020.{tag}.x264-GRP"))?, &p);
        assert_eq!(r, [format!("blocked source {source}")], "{tag}");
    }
    Ok(())
}

#[test]
fn size_limits_use_gib_and_movie_and_tv_overrides_replace_the_global_limit() -> TestResult {
    let big = row_with(MOVIE, &[("rawSize", json!(21 * GIB))])?;
    let small = row_with(MOVIE, &[("rawSize", json!(GIB / 2))])?;
    let edge = row_with(MOVIE, &[("rawSize", json!(20 * GIB))])?;
    let p = prefs("[limits]\nmin_size_gb = 1.0\nmax_size_gb = 20.0\n")?;
    assert_eq!(movie_reasons(&big, &p), ["too large"]);
    assert_eq!(movie_reasons(&small, &p), ["too small"]);
    assert!(
        movie_reasons(&edge, &p).is_empty(),
        "exactly the cap passes"
    );
    let just_under_min = row_with(MOVIE, &[("rawSize", json!(GIB - 1))])?;
    assert_eq!(movie_reasons(&just_under_min, &p), ["too small"]);
    let at_min = row_with(MOVIE, &[("rawSize", json!(GIB))])?;
    assert!(movie_reasons(&at_min, &p).is_empty());

    let p = prefs(
        "[limits]\nmax_size_gb = 20.0\n[movies]\nmax_size_gb = 5.0\n[tv]\nmax_size_gb = 30.0\n",
    )?;
    let mid = row_with(MOVIE, &[("rawSize", json!(10 * GIB))])?;
    assert_eq!(movie_reasons(&mid, &p), ["too large"]);
    let tv_name = "Show.S02E02.1080p.WEB-DL.x264-GRP";
    let tv_big = row_with(tv_name, &[("rawSize", json!(25 * GIB))])?;
    let tv_req = parse_request("show s02e02");
    assert!(reasons(&candidate(&tv_big), &tv_req, &p).is_empty());
    let tv_min = prefs("[tv]\nmin_size_gb = 3.0\n")?;
    let tv_small = row_with(tv_name, &[("rawSize", json!(2 * GIB))])?;
    assert_eq!(
        reasons(&candidate(&tv_small), &tv_req, &tv_min),
        ["too small"]
    );
    let season_req = parse_request("show s02");
    assert_eq!(
        reasons(&candidate(&tv_small), &season_req, &tv_min),
        ["too small"]
    );
    let movie_min = prefs("[movies]\nmin_size_gb = 3.0\n")?;
    assert!(reasons(&candidate(&tv_small), &tv_req, &movie_min).is_empty());
    Ok(())
}

#[test]
fn a_row_records_every_rule_it_fails_in_a_fixed_order() -> TestResult {
    let p = prefs("[limits]\nmax_size_gb = 5.0\n")?;
    let bad = row_with(
        "Other.Thing.2021.CAM.x264-GRP.sample",
        &[
            ("passwd", json!(true)),
            ("virus", json!(true)),
            ("alangs", json!(["ger"])),
        ],
    )?;
    assert_eq!(
        movie_reasons(&bad, &p),
        [
            "password protected",
            "virus",
            "sample",
            "blocked source cam",
            "too large",
            "no English audio",
            "title mismatch",
        ]
    );
    Ok(())
}

#[test]
fn the_title_must_match_the_request_and_a_different_year_only_ranks_lower() -> TestResult {
    let p = default_prefs()?;
    // The year is no longer a filter: the 2019 row passes the hard filter...
    assert_eq!(
        movie_reasons(&row("Test.Movie.2019.1080p.WEB-DL.x264-GRP")?, &p),
        Vec::<String>::new()
    );
    assert_eq!(
        movie_reasons(&row("Another.Test.Movie.2020.1080p.WEB-DL.x264-GRP")?, &p),
        ["title mismatch"]
    );
    // ... and is ranked below the row of the year asked for, whatever else they earn, with
    // `year differs` in its breakdown. A row with no year label is not marked.
    let rows = [
        row("Test.Movie.2019.2160p.BluRay.x265-GRP")?,
        row(MOVIE)?,
        row("Test.Movie.1080p.WEB-DL.x264-GRP")?,
    ];
    let ranking = rank_with(&rows, "test movie 2020", &p);
    let order: Vec<&str> = ranking
        .candidates
        .iter()
        .map(|s| s.candidate.row.name.as_str())
        .collect();
    assert_eq!(order.last(), Some(&"Test.Movie.2019.2160p.BluRay.x265-GRP"));
    let marked: Vec<bool> = ranking
        .candidates
        .iter()
        .map(|s| {
            s.parts
                .iter()
                .any(|x| x.component == "year" && x.detail == "differs")
        })
        .collect();
    assert_eq!(marked, [false, false, true]);
    Ok(())
}

#[test]
fn english_audio_rules_prefer_alangs_and_fall_back_to_dub_tags() -> TestResult {
    let p = default_prefs()?;
    let name = |tag: &str| format!("Test.Movie.2020.{tag}1080p.WEB-DL.x264-GRP");
    let with = |tag: &str, alangs: Value| -> Result<Vec<String>, Box<dyn Error>> {
        Ok(movie_reasons(
            &row_with(&name(tag), &[("alangs", alangs)])?,
            &p,
        ))
    };
    let no_english = ["no English audio"];
    // alangs present: it decides, whatever the name says.
    assert_eq!(with("", json!(["ger"]))?, no_english);
    assert_eq!(with("", json!(["fr"]))?, no_english);
    assert!(with("", json!(["en"]))?.is_empty());
    assert!(with("", json!(["ger", "eng"]))?.is_empty());
    assert!(
        with("FRENCH.", json!(["eng"]))?.is_empty(),
        "alangs wins over a dub tag"
    );
    assert_eq!(with("", json!(["fre", "spa"]))?, no_english);
    // alangs null: a dub tag without MULTI, DUAL or DL drops the row.
    assert_eq!(with("FRENCH.", Value::Null)?, no_english);
    assert_eq!(with("TRUEFRENCH.", Value::Null)?, no_english);
    assert_eq!(with("GERMAN.", Value::Null)?, no_english);
    assert!(with("FRENCH.MULTI.", Value::Null)?.is_empty());
    assert!(with("GERMAN.DUAL.", Value::Null)?.is_empty());
    assert!(with("GERMAN.DL.", Value::Null)?.is_empty());
    assert!(with("", Value::Null)?.is_empty(), "no tag, no evidence");
    assert!(with("ENGLISH.", Value::Null)?.is_empty());
    assert!(with("MULTI.", Value::Null)?.is_empty());
    // An empty alangs list is no evidence either.
    assert!(with("", json!([]))?.is_empty());
    Ok(())
}

#[test]
fn the_english_requirement_can_be_switched_off() -> TestResult {
    let p = prefs("[language]\nrequire = false\n")?;
    let r = row_with(MOVIE, &[("alangs", json!(["ger"]))])?;
    assert!(movie_reasons(&r, &p).is_empty());
    Ok(())
}

// --- candidates -----------------------------------------------------------------------------

#[test]
fn resolution_comes_from_the_name_tag_else_from_xres() -> TestResult {
    let res = |name: &str, xres: Value| -> Result<Option<u16>, Box<dyn Error>> {
        Ok(candidate(&row_with(name, &[("xres", xres)])?).resolution)
    };
    // A tag wins: a 1440-wide "1080p" is 1080p, and 3840 wide under a 720p tag is 720p.
    assert_eq!(
        res("Movie.2020.1080p.WEB-DL.x264-GRP", json!(1440))?,
        Some(1080)
    );
    assert_eq!(
        res("Movie.2020.720p.WEB-DL.x264-GRP", json!(3840))?,
        Some(720)
    );
    let bare = "Movie 2020 something";
    assert_eq!(res(bare, json!(3840))?, Some(2160));
    assert_eq!(res(bare, json!(3200))?, Some(2160));
    assert_eq!(res(bare, json!(3199))?, Some(1080));
    assert_eq!(res(bare, json!(1800))?, Some(1080));
    assert_eq!(res(bare, json!(1799))?, Some(720));
    assert_eq!(res(bare, json!(1200))?, Some(720));
    assert_eq!(res(bare, json!(1199))?, Some(480));
    assert_eq!(res(bare, json!(0))?, Some(480));
    assert_eq!(res(bare, Value::Null)?, None);
    Ok(())
}

#[test]
fn codec_comes_from_vcodec_normalised_else_from_the_name() -> TestResult {
    let codec = |name: &str, vcodec: Value| -> Result<Option<Codec>, Box<dyn Error>> {
        Ok(candidate(&row_with(name, &[("vcodec", vcodec)])?).codec)
    };
    let tagged = "Movie.2020.1080p.WEB-DL.x265-GRP";
    for v in ["H264", "h264", "AVC1", "AVC"] {
        assert_eq!(codec(tagged, json!(v))?, Some(Codec::H264), "{v}");
    }
    for v in ["HEVC", "H265", "hevc"] {
        assert_eq!(codec(tagged, json!(v))?, Some(Codec::Hevc), "{v}");
    }
    assert_eq!(codec(tagged, json!("AV1"))?, Some(Codec::Av1));
    assert_eq!(codec(tagged, json!("XVID"))?, Some(Codec::Xvid));
    // An unrecognised vcodec falls back to the name; with neither there is no codec.
    assert_eq!(codec(tagged, json!("DX50"))?, Some(Codec::Hevc));
    assert_eq!(codec(tagged, Value::Null)?, Some(Codec::Hevc));
    assert_eq!(codec("Movie 2020", json!("DX50"))?, None);
    Ok(())
}

#[test]
fn audio_languages_are_normalised_to_iso_639_2_b() -> TestResult {
    let langs = |alangs: Value| -> Result<Option<Vec<String>>, Box<dyn Error>> {
        Ok(candidate(&row_with(MOVIE, &[("alangs", alangs)])?).audio_langs)
    };
    assert_eq!(
        langs(json!(["en", "fr", "de", "it", "pl", "fra", "deu", "es"]))?,
        Some(
            ["eng", "fre", "ger", "ita", "pol", "fre", "ger", "spa"]
                .map(str::to_owned)
                .to_vec()
        )
    );
    assert_eq!(
        langs(json!(["ENG", "rus"]))?,
        Some(vec!["eng".to_owned(), "rus".to_owned()])
    );
    assert_eq!(langs(Value::Null)?, None);
    Ok(())
}

#[test]
fn name_languages_become_codes_and_multi_dual_dl_are_not_dubs() -> TestResult {
    let c = |name: &str| -> Result<Candidate, Box<dyn Error>> {
        Ok(candidate(&row_with(name, &[("alangs", Value::Null)])?))
    };
    let french = c("Movie.2020.TRUEFRENCH.1080p.WEB-DL.x264-GRP")?;
    assert_eq!(french.name_langs, ["fre"]);
    assert!(!french.multi_tag);
    let multi = c("Movie.2020.GERMAN.DL.1080p.WEB-DL.x264-GRP")?;
    assert_eq!(multi.name_langs, ["ger"]);
    assert!(multi.multi_tag);
    for tag in ["MULTI", "DUAL"] {
        let m = c(&format!("Movie.2020.{tag}.1080p.WEB-DL.x264-GRP"))?;
        assert!(m.name_langs.is_empty(), "{tag}");
        assert!(m.multi_tag, "{tag}");
    }
    let plain = c("Movie.2020.1080p.WEB-DL.x264-GRP")?;
    assert!(plain.name_langs.is_empty() && !plain.multi_tag);
    Ok(())
}

#[test]
fn runtime_and_size_come_from_the_row() -> TestResult {
    let c = candidate(&row_with(
        MOVIE,
        &[("rawSize", json!(3 * GIB)), ("runtime", json!(5400))],
    )?);
    assert_eq!(c.runtime_secs, Some(5400));
    assert!((c.size_gib - 3.0).abs() < 1e-9, "{}", c.size_gib);
    Ok(())
}

#[test]
fn exact_duplicates_by_hash_are_removed_keeping_the_first() -> TestResult {
    let a = row_with("First.Name.2020.1080p-GRP", &[("hash", json!("same"))])?;
    let b = row_with("Second.Name.2020.1080p-GRP", &[("hash", json!("same"))])?;
    let c = row("Third.Name.2020.1080p-GRP")?;
    let got = candidates(&[a, b, c]);
    let names: Vec<&str> = got.iter().map(|c| c.row.name.as_str()).collect();
    assert_eq!(
        names,
        ["First.Name.2020.1080p-GRP", "Third.Name.2020.1080p-GRP"]
    );
    Ok(())
}

#[test]
fn reposts_merge_on_lowercased_name_and_size_rounded_to_the_mib_keeping_the_newest() -> TestResult {
    let mk = |name: &str, hash: &str, size: u64, ts: Value| {
        row_with(
            name,
            &[("hash", json!(hash)), ("rawSize", json!(size)), ("ts", ts)],
        )
    };
    let base = 100 * MIB;
    // Same name modulo case, 0.4 MiB apart: one release, the newer post wins.
    let old = mk("Movie.2020.1080p-GRP", "a", base, json!(100))?;
    let new = mk("MOVIE.2020.1080p-grp", "b", base + MIB * 2 / 5, json!(200))?;
    let got = candidates(&[old.clone(), new]);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].row.hash, "b");
    // 0.6 MiB apart rounds to different MiB: two releases.
    let far = mk("Movie.2020.1080p-GRP", "c", base + MIB * 3 / 5, json!(300))?;
    assert_eq!(candidates(&[old.clone(), far]).len(), 2);
    // A different name is a different release.
    let other = mk("Movie.2020.720p-GRP", "d", base, json!(300))?;
    assert_eq!(candidates(&[old.clone(), other]).len(), 2);
    // A row with no post time loses to one with it, in either order.
    let undated = mk("Movie.2020.1080p-GRP", "e", base, Value::Null)?;
    assert_eq!(candidates(&[undated.clone(), old.clone()])[0].row.hash, "a");
    assert_eq!(candidates(&[old.clone(), undated.clone()])[0].row.hash, "a");
    // Ties keep the first seen.
    let tie = mk("Movie.2020.1080p-GRP", "f", base, json!(100))?;
    assert_eq!(candidates(&[old.clone(), tie.clone()])[0].row.hash, "a");
    assert_eq!(candidates(&[tie, old])[0].row.hash, "f");
    // Two undated reposts: the first seen.
    let undated2 = mk("Movie.2020.1080p-GRP", "g", base, Value::Null)?;
    assert_eq!(candidates(&[undated, undated2])[0].row.hash, "e");
    Ok(())
}

#[test]
fn merged_reposts_keep_the_position_of_the_first_and_do_not_reappear_as_dropped() -> TestResult {
    let a = row_with(
        "Movie.2020.1080p-GRP",
        &[("hash", json!("a")), ("ts", json!(1))],
    )?;
    let b = row("Other.2020.1080p-GRP")?;
    let c = row_with(
        "Movie.2020.1080p-GRP",
        &[("hash", json!("c")), ("ts", json!(2))],
    )?;
    let got = candidates(&[a, b, c]);
    let hashes: Vec<&str> = got.iter().map(|c| c.row.hash.as_str()).collect();
    assert_eq!(hashes, ["c", "hash-Other.2020.1080p-GRP"]);
    Ok(())
}

// --- scoring ----------------------------------------------------------------------------

#[test]
fn ladders_scale_the_weight_by_list_position() -> TestResult {
    let p = default_prefs()?;
    let at = |name: &str, changes: &[(&str, Value)]| -> Result<Vec<ScorePart>, Box<dyn Error>> {
        Ok(parts(&row_with(name, changes)?, &p))
    };
    // resolution: 2160p, 1080p, 720p of 40 points, rounded; SD is unlisted.
    let r = |name: &str, xres: u32| -> Result<i32, Box<dyn Error>> {
        Ok(points(&at(name, &[("xres", json!(xres))])?, "resolution"))
    };
    assert_eq!(r("M.2020.2160p.WEB-DL.x265-G", 3840)?, 40);
    assert_eq!(r("M.2020.1080p.WEB-DL.x265-G", 1920)?, 27);
    assert_eq!(r("M.2020.720p.WEB-DL.x265-G", 1280)?, 13);
    assert_eq!(r("M.2020.480p.WEB-DL.x265-G", 640)?, 0);
    assert_eq!(
        r("M.2020.WEB-DL.x265-G", 3840)?,
        40,
        "xres decides without a tag"
    );
    // source: five rungs of 30.
    let s = |tag: &str| -> Result<i32, Box<dyn Error>> {
        Ok(points(
            &at(&format!("M.2020.1080p.{tag}.x265-G"), &[])?,
            "source",
        ))
    };
    assert_eq!(s("REMUX")?, 30);
    assert_eq!(s("BluRay")?, 24);
    assert_eq!(s("WEB-DL")?, 18);
    assert_eq!(s("WEBRip")?, 12);
    assert_eq!(s("HDTV")?, 6);
    assert_eq!(s("DVDRip")?, 0, "unlisted");
    assert_eq!(
        points(&at("M.2020.1080p.x265-G", &[])?, "source"),
        0,
        "no source"
    );
    // codec: AV1 first, the x265 / x264 group second.
    let c = |tag: &str, vcodec: &str| -> Result<i32, Box<dyn Error>> {
        Ok(points(
            &at(
                &format!("M.2020.1080p.WEB-DL.{tag}-G"),
                &[("vcodec", json!(vcodec))],
            )?,
            "codec",
        ))
    };
    assert_eq!(c("AV1", "AV1")?, 20);
    assert_eq!(c("x265", "HEVC")?, 10);
    assert_eq!(c("x264", "H264")?, 10);
    assert_eq!(c("XviD", "XVID")?, 0, "unlisted");
    assert_eq!(
        points(
            &at("M.2020.1080p.WEB-DL-G", &[("vcodec", Value::Null)])?,
            "codec"
        ),
        0
    );
    Ok(())
}

#[test]
fn ladder_points_round_to_the_nearest_whole_number() -> TestResult {
    let p = prefs(
        "[quality]\nresolutions = [\"2160p\", \"1080p\", \"720p\", \"480p\"]\n[weights]\nresolution = 10\n",
    )?;
    let at = |name: &str, xres: u32| -> Result<i32, Box<dyn Error>> {
        let r = row_with(name, &[("xres", json!(xres))])?;
        Ok(points(&parts(&r, &p), "resolution"))
    };
    // 10 * 3/4 = 7.5 rounds up; 10 * 2/4 = 5; 10 * 1/4 = 2.5 rounds up.
    assert_eq!(at("M.2020.1080p.WEB-DL.x265-G", 1920)?, 8);
    assert_eq!(at("M.2020.720p.WEB-DL.x265-G", 1280)?, 5);
    assert_eq!(at("M.2020.480p.WEB-DL.x265-G", 640)?, 3);
    Ok(())
}

#[test]
fn the_ladders_read_the_prefs_lists_and_aliases() -> TestResult {
    let p = prefs(
        "[quality]\ncodecs = [[\"x264\", \"avc\"], \"x265\"]\n[sources]\nladder = [\"web-dl\", \"bluray\"]\n",
    )?;
    let r = |name: &str, vcodec: &str| row_with(name, &[("vcodec", json!(vcodec))]);
    let h264 = parts(&r("M.2020.1080p.BluRay.x264-G", "H264")?, &p);
    let hevc = parts(&r("M.2020.1080p.WEB-DL.x265-G", "HEVC")?, &p);
    assert_eq!(points(&h264, "codec"), 20, "first of two tiers");
    assert_eq!(points(&hevc, "codec"), 10);
    assert_eq!(points(&h264, "source"), 15, "second of two rungs");
    assert_eq!(points(&hevc, "source"), 30);
    Ok(())
}

#[test]
fn hdr_policy_is_read_from_the_prefs() -> TestResult {
    let p = prefs(
        "[hdr]\nhdr10 = 1\nhdr10_plus = 2\ndolby_vision_with_fallback = 4\ndolby_vision_only = -50\n[weights]\nhdr = 100\n",
    )?;
    let hdr = |tags: &str| -> Result<i32, Box<dyn Error>> {
        let r = row(&format!("M.2020.2160p.WEB-DL.{tags}x265-G"))?;
        Ok(points(&parts(&r, &p), "hdr"))
    };
    assert_eq!(hdr("")?, 0);
    assert_eq!(hdr("HDR10.")?, 1);
    assert_eq!(hdr("HDR.")?, 1);
    assert_eq!(hdr("HDR10+.")?, 2);
    assert_eq!(hdr("DV.HDR10.")?, 5);
    assert_eq!(hdr("DV.HDR10+.")?, 6);
    assert_eq!(hdr("DV.HDR.")?, 5);
    assert_eq!(hdr("DV.HYBRID.")?, 4);
    assert_eq!(hdr("DV.")?, -50);
    let dv_only = parts(&row("M.2020.2160p.WEB-DL.DV.x265-G")?, &p);
    assert!(
        dv_only
            .iter()
            .any(|x| x.component == "hdr" && x.detail == "DV, no fallback" && x.points == -50),
        "{dv_only:?}"
    );
    Ok(())
}

#[test]
fn weights_hdr_caps_the_positive_total_but_not_the_penalty() -> TestResult {
    let p = default_prefs()?;
    let hdr = |tags: &str| -> Result<i32, Box<dyn Error>> {
        let r = row(&format!("M.2020.2160p.WEB-DL.{tags}x265-G"))?;
        Ok(points(&parts(&r, &p), "hdr"))
    };
    assert_eq!(hdr("DV.HDR10.")?, 10, "10 + 10 capped at weights.hdr");
    assert_eq!(hdr("HDR10.")?, 10);
    assert_eq!(hdr("DV.")?, -40, "the penalty is not capped");
    let tight = prefs("[weights]\nhdr = 3\n")?;
    let r = row("M.2020.2160p.WEB-DL.HDR10.x265-G")?;
    assert_eq!(points(&parts(&r, &tight), "hdr"), 3);
    Ok(())
}

#[test]
fn atmos_is_a_bonus_capped_by_the_audio_weight() -> TestResult {
    let p = default_prefs()?;
    let atmos = row("M.2020.2160p.WEB-DL.DDP5.1.Atmos.x265-G")?;
    let plain = row("M.2020.2160p.WEB-DL.DDP5.1.x265-G")?;
    assert_eq!(points(&parts(&atmos, &p), "audio"), 3);
    assert_eq!(points(&parts(&plain, &p), "audio"), 0);
    let capped = prefs("[weights]\naudio = 2\n")?;
    assert_eq!(points(&parts(&atmos, &capped), "audio"), 2);
    let bigger = prefs("[hdr]\natmos = 7\n")?;
    assert_eq!(points(&parts(&atmos, &bigger), "audio"), 7);
    Ok(())
}

#[test]
fn dual_audio_costs_the_prefs_penalty() -> TestResult {
    let p = default_prefs()?;
    let pen = i32::try_from(p.language.dual_audio_penalty)?;
    let with = |name: &str, alangs: Value| -> Result<i32, Box<dyn Error>> {
        Ok(points(
            &parts(&row_with(name, &[("alangs", alangs)])?, &p),
            "dual-audio",
        ))
    };
    assert_eq!(with(MOVIE, json!(["eng"]))?, 0);
    assert_eq!(
        with(MOVIE, json!(["fre", "eng"]))?,
        -pen,
        "English is only the second track"
    );
    assert_eq!(with(MOVIE, json!(["eng", "ger"]))?, 0, "English leads");
    assert_eq!(
        with("Test.Movie.2020.MULTI.1080p.WEB-DL.x264-GRP", Value::Null)?,
        -pen
    );
    assert_eq!(
        with(
            "Test.Movie.2020.GERMAN.DL.1080p.WEB-DL.x264-GRP",
            Value::Null
        )?,
        -pen
    );
    assert_eq!(
        with("Test.Movie.2020.DUAL.1080p.WEB-DL.x264-GRP", Value::Null)?,
        -pen
    );
    assert_eq!(with(MOVIE, Value::Null)?, 0);
    let free = prefs("[language]\ndual_audio_penalty = 0\n")?;
    let r = row_with(MOVIE, &[("alangs", json!(["fre", "eng"]))])?;
    assert_eq!(points(&parts(&r, &free), "dual-audio"), 0);
    Ok(())
}

#[test]
fn proper_and_repack_earn_the_prefs_bonus() -> TestResult {
    let p = prefs("[releases]\nproper_bonus = 7\nrepack_bonus = 4\n")?;
    let plain = parts(&row(MOVIE)?, &p);
    let proper = parts(&row("Test.Movie.2020.PROPER.1080p.WEB-DL.x264-GRP")?, &p);
    let repack = parts(&row("Test.Movie.2020.REPACK.1080p.WEB-DL.x264-GRP")?, &p);
    assert_eq!(points(&plain, "proper") + points(&plain, "repack"), 0);
    assert_eq!(points(&proper, "proper"), 7);
    assert_eq!(total(&proper) - total(&plain), 7);
    assert_eq!(points(&repack, "repack"), 4);
    assert_eq!(total(&repack) - total(&plain), 4);
    let shipped = default_prefs()?;
    assert!(shipped.releases.proper_bonus > 0 && shipped.releases.repack_bonus > 0);
    Ok(())
}

#[test]
fn size_fit_is_per_source_tier_in_gib_per_hour() -> TestResult {
    let p = default_prefs()?;
    let size = |name: &str, gib: u64, runtime: Value| -> Result<Option<i32>, Box<dyn Error>> {
        let r = row_with(name, &[("rawSize", json!(gib * GIB)), ("runtime", runtime)])?;
        let ps = parts(&r, &p);
        Ok(ps.iter().find(|x| x.component == "size").map(|x| x.points))
    };
    let web = "M.2020.1080p.WEB-DL.x265-G";
    // web-dl band 3-10 GiB/h of weight 20: inside is full marks.
    assert_eq!(size(web, 12, json!(7200))?, Some(20)); // 6 per hour
    assert_eq!(size(web, 6, json!(7200))?, Some(20)); // 3 per hour: the edge
    assert_eq!(size(web, 20, json!(7200))?, Some(20)); // 10 per hour: the other edge
    // Below the band the points shrink in proportion, above it likewise.
    assert_eq!(size(web, 3, json!(7200))?, Some(10)); // 1.5 per hour, half of the minimum
    assert_eq!(size(web, 40, json!(7200))?, Some(10)); // 20 per hour, twice the maximum
    assert_eq!(size(web, 400, json!(7200))?, Some(1)); // 200 per hour
    // The same file is judged by its own tier: a remux wants 15-40 GiB/h.
    let remux = "M.2020.1080p.REMUX.x265-G";
    assert_eq!(size(remux, 60, json!(7200))?, Some(20)); // 30 per hour
    assert_eq!(size(remux, 12, json!(7200))?, Some(8)); // 6 per hour: 6/15 of the weight
    // No tier, no runtime, or a zero runtime: no size component at all.
    assert_eq!(size("M.2020.1080p.x265-G", 6, json!(7200))?, None);
    assert_eq!(size("M.2020.1080p.DVDRip.x265-G", 6, json!(7200))?, None);
    assert_eq!(size(web, 6, Value::Null)?, None);
    assert_eq!(size(web, 6, json!(0))?, None);
    Ok(())
}

#[test]
fn scores_are_the_sum_of_whole_number_parts_best_first_with_ties_in_input_order() -> TestResult {
    let p = default_prefs()?;
    let a = row("Test.Movie.2020.1080p.WEB-DL.x264-AAA")?;
    let b = row("Test.Movie.2020.1080p.WEB-DL.x264-BBB")?;
    let better = row("Test.Movie.2020.2160p.WEB-DL.x264-CCC")?;
    let r = rank_with(&[a, b, better], "test movie 2020", &p);
    let names = kept_names(&r);
    assert_eq!(
        names,
        [
            "Test.Movie.2020.2160p.WEB-DL.x264-CCC",
            "Test.Movie.2020.1080p.WEB-DL.x264-AAA",
            "Test.Movie.2020.1080p.WEB-DL.x264-BBB"
        ]
    );
    Ok(())
}

#[test]
fn clear_winner_uses_the_behaviour_margin() -> TestResult {
    let p = default_prefs()?;
    let rows = [
        row("Test.Movie.2020.2160p.WEB-DL.x264-AAA")?,
        row("Test.Movie.2020.1080p.WEB-DL.x264-BBB")?,
    ];
    // 40 - 27 = 13 points apart.
    let req = parse_request("test movie 2020");
    let at = |margin: f64| {
        let b = BehaviourConfig {
            clear_winner_margin: margin,
            ..BehaviourConfig::default()
        };
        rank(&rows, &req, &p, &b).clear_winner
    };
    assert!(at(13.0), "a lead exactly the margin counts");
    assert!(at(5.0));
    assert!(!at(13.5));
    // One candidate is a clear winner; none is not.
    let one = rank(&rows[..1], &req, &p, &BehaviourConfig::default());
    assert!(one.clear_winner);
    let none = rank(&[], &req, &p, &BehaviourConfig::default());
    assert!(!none.clear_winner && none.candidates.is_empty() && none.dropped.is_empty());
    Ok(())
}

#[test]
fn request_is_what_filtering_reads_not_the_search_text() -> TestResult {
    // The same rows, ranked for two requests, keep different survivors.
    let rows = [
        row("Alpha.2020.1080p.WEB-DL.x264-G")?,
        row("Beta.2020.1080p.WEB-DL.x264-G")?,
    ];
    let p = default_prefs()?;
    let alpha: Request = parse_request("alpha");
    let ranked = rank(&rows, &alpha, &p, &BehaviourConfig::default());
    assert_eq!(kept_names(&ranked), ["Alpha.2020.1080p.WEB-DL.x264-G"]);
    assert_eq!(ranked.dropped.len(), 1);
    Ok(())
}

#[test]
fn every_known_language_code_folds_to_iso_639_2_b() -> TestResult {
    let table = [
        ("en", "eng"),
        ("fr", "fre"),
        ("fra", "fre"),
        ("de", "ger"),
        ("deu", "ger"),
        ("it", "ita"),
        ("pl", "pol"),
        ("es", "spa"),
        ("pt", "por"),
        ("ru", "rus"),
        ("nl", "dut"),
        ("nld", "dut"),
        ("sv", "swe"),
        ("da", "dan"),
        ("no", "nor"),
        ("fi", "fin"),
        ("ja", "jpn"),
        ("ko", "kor"),
        ("zh", "chi"),
        ("zho", "chi"),
        ("cs", "cze"),
        ("ces", "cze"),
        ("tr", "tur"),
        ("hu", "hun"),
        ("el", "gre"),
        ("ell", "gre"),
        // Already ISO 639-2/B, or unknown: lower-cased and otherwise left alone.
        ("ENG", "eng"),
        ("fre", "fre"),
        ("ger", "ger"),
        ("xx", "xx"),
    ];
    for (code, want) in table {
        let c = candidate(&row_with(MOVIE, &[("alangs", json!([code]))])?);
        assert_eq!(c.audio_langs, Some(vec![want.to_owned()]), "{code}");
    }
    Ok(())
}

#[test]
fn every_language_word_in_a_name_becomes_a_code() -> TestResult {
    let table = [
        ("FRENCH", "fre"),
        ("ITALIAN", "ita"),
        ("GERMAN", "ger"),
        ("POLISH", "pol"),
        ("SPANISH", "spa"),
        ("Latin.Spanish", "spa"),
        ("RUS", "rus"),
        ("NORDiC", "nor"),
        ("NORWEGIAN", "nor"),
        ("ENGLISH", "eng"),
        ("DANISH", "dan"),
        ("SWEDISH", "swe"),
        ("DUTCH", "dut"),
        ("FINNISH", "fin"),
        ("PORTUGUESE", "por"),
    ];
    for (word, want) in table {
        let name = format!("Movie.2020.{word}.1080p.WEB-DL.x264-GRP");
        let c = candidate(&row_with(&name, &[("alangs", Value::Null)])?);
        assert_eq!(c.name_langs, [want], "{word}");
    }
    Ok(())
}

#[test]
fn the_missing_audio_reason_names_the_wanted_languages() -> TestResult {
    let reason = |audio: &str, alangs: Value| -> Result<Vec<String>, Box<dyn Error>> {
        let p = prefs(&format!("[language]\naudio = {audio}\n"))?;
        Ok(movie_reasons(&row_with(MOVIE, &[("alangs", alangs)])?, &p))
    };
    let table = [
        ("fre", "French"),
        ("ger", "German"),
        ("ita", "Italian"),
        ("spa", "Spanish"),
        ("por", "Portuguese"),
        ("rus", "Russian"),
        ("pol", "Polish"),
        ("eng", "English"),
        ("jpn", "jpn"),
    ];
    for (code, name) in table {
        // The release carries a language that is not the wanted one.
        let other = if code == "eng" { "ger" } else { "eng" };
        assert_eq!(
            reason(&format!("[\"{code}\"]"), json!([other]))?,
            [format!("no {name} audio")],
            "{code}"
        );
    }
    assert_eq!(
        reason("[\"en\", \"fr\"]", json!(["ger"]))?,
        ["no English or French audio"]
    );
    assert!(reason("[\"en\", \"fr\"]", json!(["fre"]))?.is_empty());
    // No wanted language means nothing to require.
    assert!(reason("[]", json!(["ger"]))?.is_empty());
    Ok(())
}

#[test]
fn only_a_positive_total_is_capped() -> TestResult {
    // A zero bonus is not capped, even by a negative weight.
    let p = prefs("[hdr]\nhdr10 = 0\natmos = 0\n[weights]\nhdr = -5\naudio = -5\n")?;
    let r = row("M.2020.2160p.WEB-DL.HDR10.DDP5.1.Atmos.x265-G")?;
    let ps = parts(&r, &p);
    assert_eq!(points(&ps, "hdr"), 0);
    assert_eq!(points(&ps, "audio"), 0);
    Ok(())
}

#[test]
fn with_no_alangs_a_wanted_language_tag_is_not_lacking_and_a_dub_plus_it_is_secondary() -> TestResult
{
    let p = default_prefs()?;
    let pen = i32::try_from(p.language.dual_audio_penalty)?;
    let case = |tag: &str| -> Result<(Vec<String>, i32), Box<dyn Error>> {
        let r = row_with(
            &format!("Test.Movie.2020.{tag}.1080p.WEB-DL.x264-GRP"),
            &[("alangs", Value::Null)],
        )?;
        Ok((movie_reasons(&r, &p), points(&parts(&r, &p), "dual-audio")))
    };
    for tag in ["RUS.ENG", "GERMAN.ENGLISH"] {
        assert_eq!(case(tag)?, (vec![], -pen), "{tag}");
    }
    let novafilm = row_with(
        "babylon5.s05e18.proper.dvdrip.rus_tv3.eng.novafilm_tv",
        &[("alangs", Value::Null)],
    )?;
    let req = parse_request("babylon 5 s05");
    assert!(reasons(&candidate(&novafilm), &req, &p).is_empty());
    assert_eq!(points(&parts(&novafilm, &p), "dual-audio"), -pen);
    // English alone is neither lacking nor secondary; a dub alone is still dropped.
    assert_eq!(case("ENGLISH")?, (vec![], 0));
    assert_eq!(case("GERMAN")?, (vec!["no English audio".to_owned()], 0));
    Ok(())
}

#[test]
fn the_minimum_runtime_is_a_prefs_limit() -> TestResult {
    let seven_minutes = row_with(MOVIE, &[("runtime", json!(420))])?;
    assert_eq!(movie_reasons(&seven_minutes, &default_prefs()?), ["sample"]);
    let p = prefs("[limits]\nmin_runtime_mins = 5\n")?;
    assert!(movie_reasons(&seven_minutes, &p).is_empty());
    let four = row_with(MOVIE, &[("runtime", json!(240))])?;
    assert_eq!(movie_reasons(&four, &p), ["sample"]);
    let exact = row_with(MOVIE, &[("runtime", json!(300))])?;
    assert!(movie_reasons(&exact, &p).is_empty());
    assert_eq!(default_prefs()?.limits.min_runtime_mins, 10);
    Ok(())
}

/// `rank_for_movie` of one Dune row whose runtime is `secs`, against a film of `mins`.
fn survives_runtime(secs: u64, mins: Option<u32>) -> Result<bool, Box<dyn Error>> {
    let rows = [row_with(
        "Dune.Part.Two.2024.1080p.WEB-DL.x264-GRP",
        &[("runtime", json!(secs))],
    )?];
    let ranking = rank_for_movie(
        &rows,
        &parse_request("dune part two"),
        &default_prefs()?,
        &BehaviourConfig::default(),
        mins,
    );
    let dropped_for_it = ranking
        .dropped
        .iter()
        .any(|d| d.reasons.iter().any(|r| r == "runtime mismatch"));
    assert_eq!(ranking.candidates.len() + ranking.dropped.len(), 1);
    Ok(!dropped_for_it && ranking.candidates.len() == 1)
}

#[test]
fn a_movie_row_more_than_a_quarter_off_the_runtime_is_a_runtime_mismatch() -> TestResult {
    // 48 min is 2880 s: a quarter either way is 3600 s and 2160 s.
    assert!(survives_runtime(3600, Some(48))?, "exactly +25% stays");
    assert!(!survives_runtime(3601, Some(48))?, "just over +25% goes");
    assert!(survives_runtime(2160, Some(48))?, "exactly -25% stays");
    assert!(!survives_runtime(2159, Some(48))?, "just under -25% goes");
    assert!(survives_runtime(2880, Some(48))?);
    assert!(survives_runtime(3600, None)?, "no film runtime, no check");
    Ok(())
}

// ---------------------------------------------------------------------------------------
// TP-02: the spam flag on the near-tie call

/// Three near-ties (scores 50, 48, 46: rows A, B, C) and one row outside them (20: D).
fn three_ties_and_one_outside() -> Result<Ranking, Box<dyn Error>> {
    let mut candidates = Vec::new();
    for (name, score) in [("A", 50), ("B", 48), ("C", 46), ("D", 20)] {
        candidates.push(Scored {
            candidate: candidate(&row(&format!("Dune.Part.Two.2160p.WEB-DL.x265-{name}"))?),
            score,
            parts: vec![ScorePart {
                component: "resolution".to_owned(),
                points: score,
                detail: "stub".to_owned(),
            }],
        });
    }
    Ok(Ranking {
        candidates,
        dropped: Vec::new(),
        clear_winner: false,
    })
}

fn advice(order: &[usize], flagged: &[usize]) -> Advice {
    Advice {
        source: AdviceSource::Llm,
        order: order.to_vec(),
        reasons: order.iter().map(|i| format!("reason {i}")).collect(),
        suspicious: order
            .iter()
            .map(|i| flagged.contains(i).then(|| format!("flag {i}")))
            .collect(),
    }
}

fn tail(name: &str) -> String {
    name.rsplit('-').next().unwrap_or_default().to_owned()
}

fn order_of(r: &Ranking) -> Vec<String> {
    r.candidates
        .iter()
        .map(|s| tail(&s.candidate.row.name))
        .collect()
}

fn scores_of(r: &Ranking) -> Vec<i32> {
    r.candidates.iter().map(|s| s.score).collect()
}

#[test]
fn a_flagged_near_tie_loses_the_penalty_and_moves_below_the_unflagged_ones() -> TestResult {
    let (got, kept) = apply_advice(three_ties_and_one_outside()?, &advice(&[0, 1, 2], &[0]), 15);
    assert_eq!(order_of(&got), ["B", "C", "A", "D"]);
    assert_eq!(scores_of(&got), [48, 46, 35, 20]);
    let a = &got.candidates[2];
    let part = a
        .parts
        .iter()
        .find(|p| p.component == "suspicious")
        .ok_or("no suspicious part")?;
    assert_eq!(part.points, -15);
    assert_eq!(part.detail, "flag 0");
    assert_eq!(a.parts.iter().map(|p| p.points).sum::<i32>(), a.score);
    assert_eq!(got.candidates.len(), 4, "nothing is dropped");
    assert!(
        got.candidates[..2]
            .iter()
            .all(|s| s.parts.iter().all(|p| p.component != "suspicious"))
    );
    // The reordered advice describes the row now at each rank.
    assert_eq!(kept.reason_for(0), Some("reason 1"));
    assert_eq!(kept.reason_for(1), Some("reason 2"));
    assert_eq!(kept.reason_for(2), Some("reason 0"));
    assert_eq!(kept.suspicious_for(0), None);
    assert_eq!(kept.suspicious_for(1), None);
    assert_eq!(kept.suspicious_for(2), Some("flag 0"));
    assert_eq!(kept.suspicious_for(3), None);
    Ok(())
}

#[test]
fn flagged_rows_keep_their_advised_order_among_themselves_and_rows_follow_the_advice() -> TestResult
{
    // Advised: C, A, B. A and C are flagged: B first, then C and A in advised order.
    let (got, kept) = apply_advice(
        three_ties_and_one_outside()?,
        &advice(&[2, 0, 1], &[0, 2]),
        15,
    );
    assert_eq!(order_of(&got), ["B", "C", "A", "D"]);
    assert_eq!(scores_of(&got), [48, 31, 35, 20]);
    assert_eq!(kept.reason_for(0), Some("reason 1"));
    assert_eq!(kept.reason_for(1), Some("reason 2"));
    assert_eq!(kept.reason_for(2), Some("reason 0"));
    assert_eq!(kept.suspicious_for(0), None);
    assert_eq!(kept.suspicious_for(1), Some("flag 2"));
    assert_eq!(kept.suspicious_for(2), Some("flag 0"));
    Ok(())
}

#[test]
fn a_zero_penalty_keeps_the_flag_and_changes_neither_scores_nor_order() -> TestResult {
    let (plain, _) = apply_advice(three_ties_and_one_outside()?, &advice(&[2, 0, 1], &[]), 0);
    let (zero, kept) = apply_advice(three_ties_and_one_outside()?, &advice(&[2, 0, 1], &[0]), 0);
    assert_eq!(order_of(&zero), order_of(&plain));
    assert_eq!(scores_of(&zero), scores_of(&plain));
    assert_eq!(order_of(&zero), ["C", "A", "B", "D"]);
    assert_eq!(kept.suspicious_for(1), Some("flag 0"));
    assert_eq!(kept.reason_for(1), Some("reason 0"));
    Ok(())
}

#[test]
fn rules_only_advice_changes_nothing_and_keeps_no_flags() -> TestResult {
    let before = three_ties_and_one_outside()?;
    let (got, kept) = apply_advice(
        before.clone(),
        &Advice::rules_only(usenaut_core::llm::RulesOnlyReason::Unreachable),
        15,
    );
    assert_eq!(order_of(&got), order_of(&before));
    assert_eq!(scores_of(&got), scores_of(&before));
    assert_eq!(kept.suspicious_for(0), None);
    Ok(())
}

#[test]
fn the_suspicious_penalty_is_a_weight_defaulting_to_15_and_merged_like_the_others() -> TestResult {
    assert_eq!(default_prefs()?.weights.suspicious, 15);
    let tuned = prefs("[weights]\nsuspicious = 4\n")?;
    assert_eq!(tuned.weights.suspicious, 4);
    assert_eq!(
        tuned.weights.resolution,
        default_prefs()?.weights.resolution
    );
    Ok(())
}
