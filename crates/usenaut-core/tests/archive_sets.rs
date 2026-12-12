//! Acceptance tests for HTF-03: RAR sets. `group_sets` and `rank_sets` over the captured
//! archive fixtures and over synthetic rows. Nothing here reaches Easynews.

use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;

use serde_json::json;
use usenaut_core::config::BehaviourConfig;
use usenaut_core::easynews::{Row, SearchPage};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::rank::{ArchiveSet, Ranking, group_sets, rank_sets};
use usenaut_core::request::parse_request;

type TestResult = Result<(), Box<dyn Error>>;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const BACKSTREET: &str = "boys@areback.com (Backstreet)";

fn fixture_rows() -> Result<Vec<Row>, Box<dyn Error>> {
    let mut rows = Vec::new();
    for n in 1..=3 {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/specs/hard-to-find/fixtures")
            .join(format!("archive-transformers-2-2009-p{n}.json"));
        let page: SearchPage = serde_json::from_str(&std::fs::read_to_string(p)?)?;
        rows.extend(page.rows);
    }
    Ok(rows)
}

/// One archive-shaped row: `xres` 0, `runtime` 0, no languages.
fn vol(name: &str, ext: &str, poster: &str, gib: f64, passwd: bool) -> Result<Row, Box<dyn Error>> {
    Ok(serde_json::from_value(json!({
        "hash": format!("hash-{name}{ext}-{poster}"),
        "fn": name,
        "extension": ext,
        "rawSize": (gib * GIB) as u64,
        "runtime": 0,
        "xres": 0,
        "yres": 0,
        "vcodec": "NONE",
        "alangs": null,
        "passwd": passwd,
        "virus": false,
        "poster": poster,
        "subject": format!("\"{name}{ext}\" yEnc"),
        "ts": 1_700_000_000,
        "type": "ARCHIVE",
        "sig": "sig",
    }))?)
}

/// A video row Easynews unpacked, whose subject names `volume` first.
fn unpacked(inner: &str, poster: &str, volume: &str) -> Result<Row, Box<dyn Error>> {
    Ok(serde_json::from_value(json!({
        "hash": format!("hash-video-{inner}-{volume}"),
        "fn": inner,
        "extension": ".mp4",
        "rawSize": 4_000_000_000_u64,
        "runtime": 8000,
        "xres": 1920,
        "yres": 800,
        "vcodec": "H264",
        "alangs": ["eng"],
        "passwd": false,
        "virus": false,
        "poster": poster,
        "subject": format!("am-i-original-[210/381] - \"{volume}\" yEnc (0001/2458) ({inner}.mp4 AutoUnRAR)"),
        "ts": 1_700_000_000,
        "type": "VIDEO",
        "sig": "sig",
    }))?)
}

fn rank(sets: &[ArchiveSet], video: &[Row], text: &str) -> Result<Ranking, Box<dyn Error>> {
    Ok(rank_sets(
        sets,
        video,
        &parse_request(text),
        &VideoPrefs::defaults()?,
        &BehaviourConfig::default(),
        &HashMap::new(),
    ))
}

fn set_named<'a>(sets: &'a [ArchiveSet], name: &str) -> Result<&'a ArchiveSet, Box<dyn Error>> {
    let found: Vec<&ArchiveSet> = sets.iter().filter(|s| s.name == name).collect();
    match found.as_slice() {
        [one] => Ok(one),
        other => Err(format!("{} sets named {name}", other.len()).into()),
    }
}

fn gib(set: &ArchiveSet) -> String {
    format!("{:.2}", set.size_bytes as f64 / GIB)
}

fn reasons_of(ranking: &Ranking, name: &str) -> Option<Vec<String>> {
    ranking
        .dropped
        .iter()
        .find(|d| d.candidate.archive.as_ref().is_some_and(|a| a.name == name))
        .map(|d| d.reasons.clone())
}

#[test]
fn the_fixtures_group_into_the_known_sets() -> TestResult {
    let grouped = group_sets(&fixture_rows()?);
    let bdr = set_named(&grouped.sets, "bdr-transformers2")?;
    assert_eq!(bdr.volumes.len(), 94);
    assert_eq!(gib(bdr), "22.93");

    let es = set_named(&grouped.sets, "Transformer2_1080_2009")?;
    assert_eq!(es.volumes.len(), 174);
    assert_eq!(gib(es), "16.99");
    let exts: Vec<&str> = es.volumes.iter().map(|v| v.extension.as_str()).collect();
    assert_eq!(exts[0], ".rar");
    assert_eq!(exts[1], ".r00");
    // 94 of `.r00`-`.r99` exist (the last is `.r99`), then the `.sNN` volumes.
    let r: Vec<&&str> = exts
        .iter()
        .filter(|e| e.starts_with(".r") && e.len() == 4 && **e != ".rar")
        .collect();
    assert_eq!(r.len(), 94);
    assert_eq!(r.last().copied().copied(), Some(".r99"));
    assert_eq!(exts[95], ".s00");
    assert_eq!(exts.iter().filter(|e| e.starts_with(".s")).count(), 79);

    // `.partNNN.rar` volumes are one set named without the part.
    let parts = set_named(&grouped.sets, "transformers 2")?;
    assert_eq!(parts.volumes.len(), 114);
    assert_eq!(parts.volumes[0].name, "transformers 2.part001");
    assert_eq!(parts.volumes[113].name, "transformers 2.part308");
    Ok(())
}

#[test]
fn a_name_and_poster_pair_is_one_set_and_non_rar_rows_are_skipped() -> TestResult {
    let grouped = group_sets(&fixture_rows()?);
    let mut pairs: Vec<(&str, &str)> = grouped
        .sets
        .iter()
        .map(|s| (s.name.as_str(), s.poster.as_str()))
        .collect();
    let all = pairs.len();
    pairs.sort_unstable();
    pairs.dedup();
    assert_eq!(pairs.len(), all, "a (name, poster) pair repeats");

    let skipped_ext = |ext: &str| {
        grouped
            .skipped
            .iter()
            .filter(|(r, why)| r.extension == ext && why == "not a RAR volume")
            .count()
    };
    assert_eq!(skipped_ext(".zip"), 30);
    assert!(skipped_ext(".cbr") >= 1);
    assert!(
        grouped
            .skipped
            .iter()
            .all(|(_, why)| why == "not a RAR volume")
    );
    Ok(())
}

#[test]
fn the_same_volume_seen_twice_counts_once_and_two_posters_are_two_sets() -> TestResult {
    let rows = vec![
        vol("Set.part1", ".rar", "a@x (A)", 1.0, false)?,
        vol("Set.part2", ".rar", "a@x (A)", 1.0, false)?,
        // A repost under another hash: same (fn, extension).
        {
            let mut r = vol("Set.part2", ".rar", "a@x (A)", 1.0, false)?;
            r.hash = "other-hash".to_owned();
            r
        },
        vol("Set.part1", ".rar", "b@x (B)", 2.0, false)?,
    ];
    let grouped = group_sets(&rows);
    assert_eq!(grouped.sets.len(), 2);
    let a = &grouped.sets[0];
    assert_eq!((a.name.as_str(), a.poster.as_str()), ("Set", "a@x (A)"));
    assert_eq!(a.volumes.len(), 2);
    assert_eq!(a.size_bytes, 2 * GIB as u64);
    assert_eq!(grouped.sets[1].volumes.len(), 1);
    assert_eq!(grouped.sets[1].size_bytes, 2 * GIB as u64);
    Ok(())
}

#[test]
fn volumes_come_in_volume_order_and_names_compare_case_sensitively() -> TestResult {
    let rows = vec![
        vol("Show", ".s00", "p", 1.0, false)?,
        vol("Show", ".r99", "p", 1.0, false)?,
        vol("Show", ".r00", "p", 1.0, false)?,
        vol("Show", ".rar", "p", 1.0, false)?,
        vol("SHOW", ".rar", "p", 1.0, false)?,
        vol("Big.part10", ".rar", "p", 1.0, false)?,
        vol("Big.part2", ".rar", "p", 1.0, false)?,
        vol("Split", ".002", "p", 1.0, false)?,
        vol("Split", ".001", "p", 1.0, false)?,
    ];
    let grouped = group_sets(&rows);
    let order = |name: &str| -> Result<Vec<String>, Box<dyn Error>> {
        Ok(set_named(&grouped.sets, name)?
            .volumes
            .iter()
            .map(|v| format!("{}{}", v.name, v.extension))
            .collect())
    };
    assert_eq!(
        order("Show")?,
        ["Show.rar", "Show.r00", "Show.r99", "Show.s00"]
    );
    assert_eq!(order("SHOW")?, ["SHOW.rar"]);
    assert_eq!(order("Big")?, ["Big.part2.rar", "Big.part10.rar"]);
    assert_eq!(order("Split")?, ["Split.001", "Split.002"]);
    Ok(())
}

#[test]
fn a_passworded_set_is_dropped_with_that_one_reason() -> TestResult {
    let name = "Transformers 2 (2009) 1080p BluRay x264";
    for flagged_first in [true, false] {
        let rows = vec![
            vol(name, ".rar", "p", 2.0, flagged_first)?,
            vol(name, ".r00", "p", 2.0, !flagged_first)?,
            vol(name, ".r01", "p", 2.0, false)?,
        ];
        let sets = group_sets(&rows).sets;
        assert!(sets[0].passworded);
        let ranking = rank(&sets, &[], "transformers 2 2009")?;
        assert!(ranking.candidates.is_empty());
        assert_eq!(
            reasons_of(&ranking, name),
            Some(vec!["passworded".to_owned()])
        );
    }
    Ok(())
}

#[test]
fn a_set_named_before_the_autounrar_mark_is_dropped_as_unpacked() -> TestResult {
    let inner = "Transformers - Revenge of the Fallen (USA)";
    let rows = vec![
        vol("Media.part209", ".rar", BACKSTREET, 1.0, false)?,
        vol("Media.part210", ".rar", BACKSTREET, 1.0, false)?,
        // The same name under another poster is another set, and Easynews did not unpack it.
        vol("Media.part209", ".rar", "other@x (Other)", 1.0, false)?,
        // A name that only resembles the unpacked file's.
        vol(
            &format!("{inner} 1080p BluRay x264"),
            ".rar",
            BACKSTREET,
            5.0,
            false,
        )?,
        // Case differs from the subject's `Media`.
        vol("media.part209", ".rar", BACKSTREET, 1.0, false)?,
    ];
    let video = vec![unpacked(inner, BACKSTREET, "Media.part209.rar")?];
    let sets = group_sets(&rows).sets;
    let ranking = rank(&sets, &video, "transformers revenge of the fallen")?;

    let reasons = |name: &str, poster: &str| {
        ranking
            .dropped
            .iter()
            .find(|d| {
                d.candidate
                    .archive
                    .as_ref()
                    .is_some_and(|a| a.name == name && a.poster == poster)
            })
            .map(|d| d.reasons.clone())
            .unwrap_or_default()
    };
    let unpacked_reason = "unpacked by Easynews".to_owned();
    assert!(reasons("Media", BACKSTREET).contains(&unpacked_reason));
    assert!(!reasons("Media", "other@x (Other)").contains(&unpacked_reason));
    assert!(!reasons("media", BACKSTREET).contains(&unpacked_reason));
    assert!(
        ranking.candidates.iter().any(|s| s
            .candidate
            .archive
            .as_ref()
            .is_some_and(|a| a.name.starts_with(inner))),
        "a set that only resembles the inner file's name is kept"
    );
    Ok(())
}

#[test]
fn a_bare_volume_name_in_the_subject_also_names_the_set() -> TestResult {
    let rows = vec![vol("trtfmase", ".rar", "p", 1.0, false)?];
    let mut video = unpacked("0 - transformers revenge of the fallen", "p", "x")?;
    video.subject =
        "trtfmase.part150.rar (01/31) (0 - transformers revenge of the fallen.mpg AutoUnRAR)"
            .to_owned();
    let mut rows = rows;
    rows.push(vol("trtfmase.part150", ".rar", "p", 1.0, false)?);
    let sets = group_sets(&rows).sets;
    let ranking = rank(&sets, &[video], "transformers revenge of the fallen")?;
    let why = reasons_of(&ranking, "trtfmase").ok_or("dropped")?;
    assert!(why.contains(&"unpacked by Easynews".to_owned()), "{why:?}");
    Ok(())
}

#[test]
fn the_fixture_sets_meet_the_filter_as_the_human_chose() -> TestResult {
    let sets = group_sets(&fixture_rows()?).sets;
    let ranking = rank(&sets, &[], "transformers 2 2009")?;

    let kept = ranking
        .candidates
        .iter()
        .find(|s| {
            s.candidate
                .archive
                .as_ref()
                .is_some_and(|a| a.name == "bdr-transformers2")
        })
        .ok_or("bdr-transformers2 survives")?;
    let set = kept.candidate.archive.as_ref().ok_or("a set")?;
    assert_eq!(set.volumes.len(), 94);
    assert_eq!(kept.candidate.row.raw_size, set.size_bytes);
    assert_eq!(kept.candidate.runtime_secs, None);
    assert_eq!(kept.candidate.row.runtime_secs, None);

    let es = reasons_of(&ranking, "Transformer2_1080_2009").ok_or("dropped")?;
    assert!(es.contains(&"no English audio".to_owned()), "{es:?}");

    let windows =
        reasons_of(&ranking, "Windows Se7en Transformation Pack 2009").ok_or("dropped")?;
    assert!(
        windows.contains(&"title mismatch".to_owned()),
        "{windows:?}"
    );
    Ok(())
}

#[test]
fn a_set_with_no_resolution_in_its_name_has_none_and_an_unknown_runtime() -> TestResult {
    let sets = group_sets(&fixture_rows()?).sets;
    let ranking = rank(&sets, &[], "transformers 2 2009")?;
    let kept = ranking
        .candidates
        .iter()
        .find(|s| {
            s.candidate
                .archive
                .as_ref()
                .is_some_and(|a| a.name == "bdr-transformers2")
        })
        .ok_or("bdr-transformers2 survives")?;
    // The rows say `xres: 0`; that is not 480p.
    assert_eq!(kept.candidate.resolution, None);
    assert_eq!(kept.candidate.row.xres, None);
    Ok(())
}

#[test]
fn the_title_check_is_loose_for_sets() -> TestResult {
    let rows = vec![
        // Found in the name once non-alphanumerics go.
        vol("bdr-transformers2", ".rar", "p", 5.0, false)?,
        // Not in the name, but in the first volume's quoted file name.
        {
            let mut r = vol("zz9", ".rar", "p", 5.0, false)?;
            r.subject = "x \"Transformers.2.2009.1080p.rar\" yEnc".to_owned();
            r
        },
        vol("Something Else Entirely", ".rar", "p", 5.0, false)?,
    ];
    let sets = group_sets(&rows).sets;
    let ranking = rank(&sets, &[], "transformers 2")?;
    let kept: Vec<String> = ranking
        .candidates
        .iter()
        .filter_map(|s| s.candidate.archive.as_ref().map(|a| a.name.clone()))
        .collect();
    assert!(kept.contains(&"bdr-transformers2".to_owned()), "{kept:?}");
    assert!(kept.contains(&"zz9".to_owned()), "{kept:?}");
    assert!(
        !kept.contains(&"Something Else Entirely".to_owned()),
        "{kept:?}"
    );
    Ok(())
}

#[test]
fn a_quoted_name_with_spaces_and_a_trailing_blank_still_names_the_set() -> TestResult {
    let rows = vec![
        vol("My Big Set.part03", ".rar", BACKSTREET, 1.0, false)?,
        vol("My Big Set.part04", ".rar", BACKSTREET, 1.0, false)?,
    ];
    let mut video = unpacked("My Big Film", BACKSTREET, "My Big Set.part03.rar")?;
    video.subject.push_str("  ");
    let sets = group_sets(&rows).sets;
    let ranking = rank(&sets, &[video], "my big set")?;
    let why = reasons_of(&ranking, "My Big Set").ok_or("dropped")?;
    assert!(why.contains(&"unpacked by Easynews".to_owned()), "{why:?}");
    Ok(())
}

#[test]
fn a_subject_that_does_not_end_in_the_mark_unpacks_nothing() -> TestResult {
    let rows = vec![vol("Media.part209", ".rar", BACKSTREET, 5.0, false)?];
    let mut video = unpacked("Media Film", BACKSTREET, "Media.part209.rar")?;
    video.subject = "\"Media.part209.rar\" yEnc (1/9) AutoUnRAR and more".to_owned();
    let sets = group_sets(&rows).sets;
    let ranking = rank(&sets, &[video], "media")?;
    assert!(ranking.dropped.is_empty(), "{:?}", ranking.dropped.len());
    Ok(())
}

#[test]
fn extensions_that_are_not_rar_volumes_are_skipped() -> TestResult {
    let rows = vec![
        vol("A", ".r1", "p", 1.0, false)?,
        vol("A", ".s1", "p", 1.0, false)?,
        vol("A", ".12", "p", 1.0, false)?,
        vol("A", ".par2", "p", 1.0, false)?,
        vol("A", "", "p", 1.0, false)?,
        vol("A", ".rx1", "p", 1.0, false)?,
        vol("A", ".7z", "p", 1.0, false)?,
        vol("A", ".012", "p", 1.0, false)?,
    ];
    let grouped = group_sets(&rows);
    assert_eq!(grouped.skipped.len(), 7);
    assert_eq!(grouped.sets.len(), 1);
    assert_eq!(grouped.sets[0].volumes[0].extension, ".012");
    Ok(())
}

// --- fix round 1 ---

/// `vol` with a `subject` of the caller's choosing.
fn vol_subject(name: &str, ext: &str, subject: &str) -> Result<Row, Box<dyn Error>> {
    let mut r = vol(name, ext, "p", 5.0, false)?;
    r.subject = subject.to_owned();
    Ok(r)
}

fn ranked<'a>(ranking: &'a Ranking, name: &str) -> Option<&'a usenaut_core::rank::Scored> {
    ranking
        .candidates
        .iter()
        .find(|s| s.candidate.archive.as_ref().is_some_and(|a| a.name == name))
}

#[test]
fn a_virus_on_any_volume_drops_the_set_as_a_video_row_would_be() -> TestResult {
    let name = "Transformers 2 (2009) 1080p BluRay x264";
    for bad in 0..3 {
        let mut rows = vec![
            vol(name, ".rar", "p", 2.0, false)?,
            vol(name, ".r00", "p", 2.0, false)?,
            vol(name, ".r01", "p", 2.0, false)?,
        ];
        rows[bad].virus = true;
        let ranking = rank(&group_sets(&rows).sets, &[], "transformers 2 2009")?;
        assert_eq!(reasons_of(&ranking, name), Some(vec!["virus".to_owned()]));
    }
    Ok(())
}

#[test]
fn release_facts_come_from_the_name_and_else_from_the_first_volumes_quoted_file() -> TestResult {
    let rows = vec![
        // Nothing in the name; the quoted file name carries the tags.
        vol_subject(
            "zz9",
            ".rar",
            "pre \"Movie.2160p.BluRay.x265-GRP.rar\" yEnc",
        )?,
        // The name has tags, so it wins over the quoted file name.
        vol_subject(
            "Movie 1080p x264",
            ".rar",
            "pre \"Movie.2160p.BluRay.x265-GRP.rar\" yEnc",
        )?,
        // Neither says anything.
        vol_subject("mystery movie", ".rar", "pre \"mystery movie.rar\" yEnc")?,
    ];
    let ranking = rank(&group_sets(&rows).sets, &[], "movie")?;
    let facts = |name: &str| -> Result<_, Box<dyn Error>> {
        let c = &ranked(&ranking, name).ok_or("ranked")?.candidate;
        Ok((c.resolution, c.codec))
    };
    use usenaut_core::release::Codec;
    assert_eq!(facts("zz9")?, (Some(2160), Some(Codec::Hevc)));
    assert_eq!(facts("Movie 1080p x264")?, (Some(1080), Some(Codec::H264)));
    assert_eq!(facts("mystery movie")?, (None, None));
    Ok(())
}

#[test]
fn part_numbers_are_stripped_from_rar_volumes_in_any_case_and_from_nothing_else() -> TestResult {
    let rows = vec![
        vol("Film.part1", ".r00", "p", 1.0, false)?,
        vol("Film.part2", ".r00", "p", 1.0, false)?,
        vol("Film.Part1", ".rar", "p", 1.0, false)?,
        vol("Film.PART02", ".rar", "p", 1.0, false)?,
        vol("Film.part3", ".rar", "p", 1.0, false)?,
    ];
    let sets = group_sets(&rows).sets;
    let mut names: Vec<(&str, usize)> = sets
        .iter()
        .map(|s| (s.name.as_str(), s.volumes.len()))
        .collect();
    names.sort_unstable();
    assert_eq!(names, [("Film", 3), ("Film.part1", 1), ("Film.part2", 1)]);
    Ok(())
}

#[test]
fn only_the_text_before_the_autounrar_parenthetical_names_volumes() -> TestResult {
    let rows = vec![
        vol("Media", ".rar", "p", 5.0, false)?,
        vol("Other", ".rar", "p", 5.0, false)?,
    ];
    let mut video = unpacked("Film", "p", "Other.rar")?;
    // The inner file is itself called like a volume; only `Other` is a volume of the subject.
    video.subject = "\"Other.rar\" yEnc (cut Media.rar (v2).mp4 AutoUnRAR)".to_owned();
    let ranking = rank(&group_sets(&rows).sets, &[video], "other")?;
    assert!(
        reasons_of(&ranking, "Other")
            .is_some_and(|r| r.contains(&"unpacked by Easynews".to_owned()))
    );
    assert!(
        reasons_of(&ranking, "Media")
            .is_none_or(|r| !r.contains(&"unpacked by Easynews".to_owned()))
    );
    Ok(())
}

#[test]
fn a_set_without_volumes_is_ignored_not_a_panic() -> TestResult {
    let mut set = group_sets(&[vol("A Film", ".rar", "p", 5.0, false)?])
        .sets
        .remove(0);
    set.volumes.clear();
    let ranking = rank(&[set], &[], "a film")?;
    assert!(ranking.candidates.is_empty() && ranking.dropped.is_empty());
    Ok(())
}

#[test]
fn rank_archive_rows_lists_non_volumes_after_the_dropped_sets() -> TestResult {
    let ranking = usenaut_core::rank::rank_archive_rows(
        &fixture_rows()?,
        &[],
        &parse_request("transformers 2 2009"),
        &VideoPrefs::defaults()?,
        &BehaviourConfig::default(),
    );
    let first_skipped = ranking
        .dropped
        .iter()
        .position(|d| d.reasons == ["not a RAR volume"])
        .ok_or("skipped rows")?;
    assert!(
        ranking.dropped[first_skipped..]
            .iter()
            .all(|d| d.reasons == ["not a RAR volume"])
    );
    assert!(
        ranking.dropped[..first_skipped]
            .iter()
            .all(|d| d.candidate.archive.is_some())
    );
    assert_eq!(ranking.dropped.len() - first_skipped, 32);
    assert!(ranked(&ranking, "bdr-transformers2").is_some());
    Ok(())
}

#[test]
fn the_year_and_the_good_4k_list_use_the_set_name() -> TestResult {
    let rows = vec![
        vol(
            "Film Title 2010 2160p BluRay x265.part001",
            ".rar",
            "p",
            60.0,
            false,
        )?,
        vol(
            "Film Title 2010 2160p BluRay x265.part002",
            ".rar",
            "p",
            60.0,
            false,
        )?,
    ];
    let ranking = rank(&group_sets(&rows).sets, &[], "film title 2020")?;
    let set = ranked(&ranking, "Film Title 2010 2160p BluRay x265").ok_or("ranked")?;
    assert!(
        set.parts.iter().any(|p| p.component == "year"),
        "{:?}",
        set.parts
    );
    let prefs = VideoPrefs::defaults()?;
    let report = usenaut_core::rank::bar_report(
        &ranking,
        usenaut_core::prefs::Bar::P1080,
        &prefs,
        Some(150),
    );
    assert_eq!(report.good_4k, ["Film Title 2010 2160p BluRay x265"]);
    Ok(())
}

#[test]
fn a_language_tag_in_the_posters_prefix_counts_as_the_audio() -> TestResult {
    let rows = vec![
        vol_subject(
            "Movie 1080p",
            ".rar",
            "HD_esp[001/193] - \"Movie 1080p.rar\" yEnc",
        )?,
        vol_subject(
            "Movie 720p",
            ".rar",
            "HD[001/193] - \"Movie 720p.rar\" yEnc",
        )?,
    ];
    let ranking = rank(&group_sets(&rows).sets, &[], "movie")?;
    assert!(
        reasons_of(&ranking, "Movie 1080p")
            .is_some_and(|r| r.contains(&"no English audio".to_owned()))
    );
    assert!(ranked(&ranking, "Movie 720p").is_some());
    Ok(())
}

#[test]
fn a_multi_tag_in_the_posters_prefix_keeps_a_dub_from_being_dropped() -> TestResult {
    let rows = vec![
        vol_subject(
            "Movie 1080p",
            ".rar",
            "HD_esp_MULTI[001/193] - \"Movie 1080p.rar\" yEnc",
        )?,
        vol_subject(
            "Movie 720p",
            ".rar",
            "HD_esp[001/193] - \"Movie 720p.rar\" yEnc",
        )?,
    ];
    let ranking = rank(&group_sets(&rows).sets, &[], "movie")?;
    assert!(
        ranked(&ranking, "Movie 1080p").is_some(),
        "{:?}",
        reasons_of(&ranking, "Movie 1080p")
    );
    assert!(
        reasons_of(&ranking, "Movie 720p")
            .is_some_and(|r| r.contains(&"no English audio".to_owned()))
    );
    Ok(())
}

// ---- HTF-07: a set may be named by the query that found it ----

/// The first-volume hash of the set named `name`.
fn first_hash(sets: &[ArchiveSet], name: &str) -> Result<String, Box<dyn Error>> {
    Ok(set_named(sets, name)?
        .volumes
        .first()
        .ok_or("a set with no volume")?
        .hash
        .clone())
}

#[test]
fn a_set_passes_the_title_check_by_an_alias_of_its_own_and_only_then() -> TestResult {
    let rows = vec![
        vol("bdr-transformers2", ".rar", "p@x", 3.0, false)?,
        vol("bdr-transformers2", ".r00", "p@x", 3.0, false)?,
        vol("bdr-other-film", ".rar", "p@x", 3.0, false)?,
    ];
    let sets = group_sets(&rows).sets;
    let text = "transformers revenge of the fallen";
    let hash = first_hash(&sets, "bdr-transformers2")?;
    let other = first_hash(&sets, "bdr-other-film")?;

    // No alias: the film's own title is not in the name.
    let plain = rank(&sets, &[], text)?;
    assert_eq!(
        reasons_of(&plain, "bdr-transformers2"),
        Some(vec!["title mismatch".to_owned()])
    );

    // The query `transformers 2 2009` found it: `transformers 2` is in `bdrtransformers2`.
    let mut aliases = HashMap::new();
    aliases.insert(hash.clone(), vec!["transformers 2".to_owned()]);
    let got = rank_sets(
        &sets,
        &[],
        &parse_request(text),
        &VideoPrefs::defaults()?,
        &BehaviourConfig::default(),
        &aliases,
    );
    let kept: Vec<&str> = got
        .candidates
        .iter()
        .filter_map(|s| s.candidate.archive.as_ref().map(|a| a.name.as_str()))
        .collect();
    assert_eq!(kept, ["bdr-transformers2"]);
    assert!(
        reasons_of(&got, "bdr-other-film").is_some_and(|r| r == ["title mismatch"]),
        "an alias is one set's own"
    );

    // An alias that is not in the name changes nothing; neither does one keyed to another set.
    aliases.insert(hash, vec!["revenge fallen".to_owned()]);
    aliases.insert(other, vec!["transformers 2".to_owned()]);
    let got = rank_sets(
        &sets,
        &[],
        &parse_request(text),
        &VideoPrefs::defaults()?,
        &BehaviourConfig::default(),
        &aliases,
    );
    assert!(got.candidates.is_empty(), "{:?}", got.candidates.len());
    Ok(())
}

#[test]
fn an_alias_only_loosens_the_title_check_every_other_rule_still_applies() -> TestResult {
    let rows = vec![vol("bdr-transformers2", ".rar", "p@x", 3.0, true)?];
    let sets = group_sets(&rows).sets;
    let hash = first_hash(&sets, "bdr-transformers2")?;
    let aliases = HashMap::from([(hash, vec!["transformers 2".to_owned()])]);
    let got = rank_sets(
        &sets,
        &[],
        &parse_request("transformers revenge of the fallen"),
        &VideoPrefs::defaults()?,
        &BehaviourConfig::default(),
        &aliases,
    );
    assert!(got.candidates.is_empty());
    assert_eq!(
        reasons_of(&got, "bdr-transformers2"),
        Some(vec!["passworded".to_owned()]),
        "the alias removed the title reason and only that"
    );
    Ok(())
}
