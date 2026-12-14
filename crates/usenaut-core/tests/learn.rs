//! Acceptance tests for TP-09, learning from overrides, on a temporary history.

use std::error::Error;

use usenaut_core::config::OnClearWinner;
use usenaut_core::get::Authorisation;
use usenaut_core::history::{ChoiceRecord, History, PickedBy, ShownRow, Verdict};
use usenaut_core::learn::{self, Suggestion};
use usenaut_core::prefs::{CodecTier, VideoPrefs};
use usenaut_core::prefs_edit::EditOp;

type TestResult = Result<(), Box<dyn Error>>;

const X264: &str = "Movie.2024.1080p.WEB-DL.x264-GRP";
const AV1: &str = "Movie.2024.1080p.WEB-DL.AV1-GRP";

/// A history holding the overrides, oldest first, as `(picked, top)` names.
struct Rig {
    _tmp: tempfile::TempDir,
    history: History,
    n: usize,
}

fn rig() -> Result<Rig, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let history = History::open(&tmp.path().join("history.sqlite"))?;
    Ok(Rig {
        _tmp: tmp,
        history,
        n: 0,
    })
}

impl Rig {
    fn override_with(&mut self, picked: &str, top: &str) -> TestResult {
        self.n += 1;
        let row = |name: &str, score| ShownRow {
            name: name.to_owned(),
            score,
        };
        self.history.record_choice(&ChoiceRecord {
            at: format!("2026-12-{:02} 10:00", self.n),
            request: format!("request {}", self.n),
            shown: vec![row(top, 90), row(picked, 80)],
            picked_rank: 1,
            overrode: true,
            top: row(top, 90),
            margin: Some(10),
            clear_winner: false,
            on_clear_winner: OnClearWinner::Ask,
            authorisation: Authorisation::Asked,
            picked_by: PickedBy::Typed,
        })?;
        Ok(())
    }

    fn times(&mut self, n: usize, picked: &str, top: &str) -> TestResult {
        for _ in 0..n {
            self.override_with(picked, top)?;
        }
        Ok(())
    }
}

fn one(r: &Rig, prefs: &VideoPrefs) -> Result<Suggestion, Box<dyn Error>> {
    learn::suggest(&r.history, prefs)?.ok_or_else(|| "no suggestion".into())
}

#[test]
fn three_overrides_to_x264_over_av1_make_a_codec_suggestion() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    let s = one(&r, &VideoPrefs::defaults()?)?;
    assert_eq!(s.key, "codec:h264>av1");
    assert_eq!(s.evidence.len(), 3);
    // Newest first.
    let requests: Vec<&str> = s.evidence.iter().map(|e| e.request.as_str()).collect();
    assert_eq!(requests, ["request 3", "request 2", "request 1"]);
    assert_eq!(s.evidence[0].at, "2026-12-03 10:00");
    assert_eq!(s.evidence[0].picked, X264);
    assert_eq!(s.evidence[0].top, AV1);
    assert_eq!(s.ops.len(), 1);
    assert!(
        matches!(&s.ops[0], EditOp::Move { key, to: 0, .. } if key == "quality.codecs"),
        "{:?}",
        s.ops
    );
    assert_eq!(
        s.summary,
        "3 times you picked h264 over a higher-ranked av1"
    );
    Ok(())
}

#[test]
fn the_tied_group_moves_as_a_unit() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    let s = one(&r, &VideoPrefs::defaults()?)?;
    let EditOp::Move { item, .. } = &s.ops[0] else {
        return Err("not a Move".into());
    };
    let array = item.as_array().ok_or("the item is not the group")?;
    let members: Vec<&str> = array.iter().filter_map(|v| v.as_str()).collect();
    assert_eq!(members, ["x265", "hevc", "x264", "h264"]);
    Ok(())
}

#[test]
fn more_agreeing_overrides_are_all_counted_and_shown() -> TestResult {
    let mut r = rig()?;
    r.times(4, X264, AV1)?;
    let s = one(&r, &VideoPrefs::defaults()?)?;
    assert_eq!(s.evidence.len(), 4);
    assert!(s.summary.starts_with("4 times"), "{}", s.summary);
    Ok(())
}

#[test]
fn two_overrides_are_not_a_pattern() -> TestResult {
    let mut r = rig()?;
    r.times(2, X264, AV1)?;
    assert!(learn::suggest(&r.history, &VideoPrefs::defaults()?)?.is_none());
    Ok(())
}

#[test]
fn a_newer_override_the_other_way_cancels_the_pattern() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    r.override_with(AV1, X264)?;
    assert!(learn::suggest(&r.history, &VideoPrefs::defaults()?)?.is_none());
    Ok(())
}

#[test]
fn an_old_contradiction_beyond_the_newest_three_does_not_cancel_it() -> TestResult {
    let mut r = rig()?;
    r.override_with(AV1, X264)?;
    r.times(3, X264, AV1)?;
    let s = one(&r, &VideoPrefs::defaults()?)?;
    assert_eq!(s.key, "codec:h264>av1");
    assert_eq!(s.evidence.len(), 3);
    Ok(())
}

#[test]
fn names_without_a_codec_do_not_count() -> TestResult {
    let mut r = rig()?;
    r.times(3, "Movie.2024.1080p.WEB-DL-GRP", AV1)?;
    r.times(3, X264, "Movie.2024.1080p.WEB-DL-GRP")?;
    assert!(learn::suggest(&r.history, &VideoPrefs::defaults()?)?.is_none());
    Ok(())
}

#[test]
fn prefs_that_already_rank_the_group_ahead_give_nothing() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    let mut prefs = VideoPrefs::defaults()?;
    prefs.quality.codecs = vec![
        CodecTier::Group(["x265", "hevc", "x264", "h264"].map(str::to_owned).to_vec()),
        CodecTier::One("av1".to_owned()),
    ];
    assert!(learn::suggest(&r.history, &prefs)?.is_none());
    Ok(())
}

#[test]
fn a_rejected_key_is_never_suggested_again_and_nor_nudged() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    let prefs = VideoPrefs::defaults()?;
    let s = one(&r, &prefs)?;
    r.history.record_verdict(&s.key, Verdict::Rejected)?;
    assert!(learn::suggest(&r.history, &prefs)?.is_none());
    assert!(learn::nudge(&r.history, &prefs).is_none());
    Ok(())
}

#[test]
fn an_accepted_key_is_not_suggested_again_either() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    let prefs = VideoPrefs::defaults()?;
    let s = one(&r, &prefs)?;
    r.history.record_verdict(&s.key, Verdict::Accepted)?;
    assert!(learn::suggest(&r.history, &prefs)?.is_none());
    Ok(())
}

#[test]
fn an_answered_newest_pattern_leaves_an_older_one_to_suggest() -> TestResult {
    let mut r = rig()?;
    r.times(
        3,
        "Movie.2024.720p.WEB-DL-GRP",
        "Movie.2024.1080p.WEB-DL-GRP",
    )?;
    r.times(3, X264, AV1)?;
    let prefs = VideoPrefs::defaults()?;
    assert_eq!(one(&r, &prefs)?.key, "codec:h264>av1");
    r.history
        .record_verdict("codec:h264>av1", Verdict::Rejected)?;
    assert_eq!(one(&r, &prefs)?.key, "resolution:720p>1080p");
    Ok(())
}

#[test]
fn the_nudge_is_one_line_naming_the_command() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    assert_eq!(
        learn::nudge(&r.history, &VideoPrefs::defaults()?).as_deref(),
        Some(
            "Usenaut noticed: 3 times you picked h264 over a higher-ranked av1. \
             See: usenaut prefs suggest"
        )
    );
    Ok(())
}

#[test]
fn no_pattern_means_no_nudge() -> TestResult {
    let mut r = rig()?;
    r.times(2, X264, AV1)?;
    assert_eq!(learn::nudge(&r.history, &VideoPrefs::defaults()?), None);
    Ok(())
}

#[test]
fn x265_over_x264_changes_nothing_because_they_are_tied() -> TestResult {
    let mut r = rig()?;
    r.times(
        3,
        "Movie.2024.1080p.WEB-DL.x265-GRP",
        "Movie.2024.1080p.WEB-DL.x264-GRP",
    )?;
    assert!(learn::suggest(&r.history, &VideoPrefs::defaults()?)?.is_none());
    Ok(())
}

#[test]
fn a_codec_missing_from_the_prefs_list_gives_nothing() -> TestResult {
    let mut r = rig()?;
    r.times(3, "Movie.2024.1080p.DVDRip.XviD-GRP", AV1)?;
    assert!(learn::suggest(&r.history, &VideoPrefs::defaults()?)?.is_none());
    Ok(())
}

#[test]
fn a_resolution_pattern_moves_it_ahead_in_the_resolution_list() -> TestResult {
    let mut r = rig()?;
    r.times(
        3,
        "Movie.2024.720p.WEB-DL-GRP",
        "Movie.2024.1080p.WEB-DL-GRP",
    )?;
    let s = one(&r, &VideoPrefs::defaults()?)?;
    assert_eq!(s.key, "resolution:720p>1080p");
    assert_eq!(
        s.summary,
        "3 times you picked 720p over a higher-ranked 1080p"
    );
    assert!(
        matches!(&s.ops[..], [EditOp::Move { key, item, to: 1 }]
            if key == "quality.resolutions" && item.as_str() == Some("720p")),
        "{:?}",
        s.ops
    );
    Ok(())
}

#[test]
fn a_resolution_already_ranked_ahead_gives_nothing() -> TestResult {
    let mut r = rig()?;
    r.times(
        3,
        "Movie.2024.2160p.WEB-DL-GRP",
        "Movie.2024.1080p.WEB-DL-GRP",
    )?;
    assert!(learn::suggest(&r.history, &VideoPrefs::defaults()?)?.is_none());
    Ok(())
}

#[test]
fn the_newest_qualifying_pattern_wins() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    r.times(
        3,
        "Movie.2024.720p.WEB-DL-GRP",
        "Movie.2024.1080p.WEB-DL-GRP",
    )?;
    assert_eq!(
        one(&r, &VideoPrefs::defaults()?)?.key,
        "resolution:720p>1080p"
    );
    // The other way round: the codec pattern is the newest.
    let mut r = rig()?;
    r.times(
        3,
        "Movie.2024.720p.WEB-DL-GRP",
        "Movie.2024.1080p.WEB-DL-GRP",
    )?;
    r.times(3, X264, AV1)?;
    assert_eq!(one(&r, &VideoPrefs::defaults()?)?.key, "codec:h264>av1");
    Ok(())
}

#[test]
fn on_the_same_newest_override_resolution_comes_before_codec() -> TestResult {
    let mut r = rig()?;
    r.times(
        3,
        "Movie.2024.1080p.WEB-DL.x264-GRP",
        "Movie.2024.2160p.WEB-DL.AV1-GRP",
    )?;
    // 1080p ahead of 2160p is a resolution suggestion; codec h264 over av1 qualifies too.
    let s = one(&r, &VideoPrefs::defaults()?)?;
    assert_eq!(s.key, "resolution:1080p>2160p");
    Ok(())
}

fn with_codecs(tiers: &[&str]) -> Result<VideoPrefs, Box<dyn Error>> {
    let mut prefs = VideoPrefs::defaults()?;
    prefs.quality.codecs = tiers
        .iter()
        .map(|t| CodecTier::One((*t).to_owned()))
        .collect();
    Ok(prefs)
}

#[test]
fn prefs_spelling_codecs_as_the_ranker_reads_them_get_the_suggestion() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    for tiers in [["av1", "x264", "x265"], ["av1", "avc", "x265"]] {
        let s = one(&r, &with_codecs(&tiers)?)?;
        assert_eq!(s.key, "codec:h264>av1", "{tiers:?}");
        assert!(
            matches!(&s.ops[..], [EditOp::Move { item, to: 0, .. }] if item.as_str() == Some(tiers[1])),
            "{:?}",
            s.ops
        );
    }
    Ok(())
}

#[test]
fn a_prefs_member_the_ranker_does_not_recognise_matches_nothing() -> TestResult {
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    // The ranker treats `h.264` as unlisted, so the prefs hold no h264 to move.
    assert!(learn::suggest(&r.history, &with_codecs(&["av1", "h.264"])?)?.is_none());
    Ok(())
}

const HEVC: &str = "Movie.2024.1080p.WEB-DL.x265-GRP";

#[test]
fn only_an_override_of_exactly_the_reverse_pair_contradicts() -> TestResult {
    // A newer pick of the beaten codec (av1) over something else is not a contradiction.
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    r.override_with(AV1, HEVC)?;
    assert_eq!(one(&r, &VideoPrefs::defaults()?)?.key, "codec:h264>av1");
    // Nor is a newer pick of something else over the preferred codec (h264).
    let mut r = rig()?;
    r.times(3, X264, AV1)?;
    r.override_with(HEVC, X264)?;
    assert_eq!(one(&r, &VideoPrefs::defaults()?)?.key, "codec:h264>av1");
    Ok(())
}
