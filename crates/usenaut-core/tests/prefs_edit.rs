//! Acceptance tests for TP-03's edit engine: typed operations over temporary config folders.

use std::error::Error;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use toml_edit::Value;
use usenaut_core::config::Config;
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::prefs_edit::{EditError, EditOp, Target, apply, propose, target_of};

type TestResult = Result<(), Box<dyn Error>>;

const EXAMPLE: &str = include_str!("../../../docs/examples/prefs/video.toml");

const VIDEO: &str = r#"# My taste. Keep this comment.
[quality]
# resolutions, best first
resolutions = ["2160p", "1080p", "720p"]
# AV1 first, then the tied group
codecs = ["av1", ["x265", "hevc", "x264", "h264"]]

[bar]
movies = "1080p"
"#;

const CONFIG: &str = r#"# plumbing
[llm]
base_url = "http://private.invalid:8000/v1"
model = "m"

[downloads]
movies = "/tmp/m"

[behaviour]
# how many to show
max_choices = 5

[indexer]
base_url = "http://idx.invalid"
"#;

fn val(text: &str) -> Result<Value, Box<dyn Error>> {
    Ok(text.parse::<Value>()?)
}

fn write(dir: &Path, rel: &str, text: &str) -> TestResult {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)?;
    Ok(())
}

fn remove_op(key: &str, item: &str) -> Result<EditOp, Box<dyn Error>> {
    Ok(EditOp::Remove {
        key: key.to_owned(),
        item: val(item)?,
    })
}

fn set_op(key: &str, value: &str) -> Result<EditOp, Box<dyn Error>> {
    Ok(EditOp::Set {
        key: key.to_owned(),
        value: val(value)?,
    })
}

#[test]
fn target_of_names_the_file_a_key_edits() -> TestResult {
    assert_eq!(target_of("quality.codecs")?, Target::Video);
    assert_eq!(target_of("bar.movies")?, Target::Video);
    assert_eq!(target_of("music.quality.formats")?, Target::Music);
    assert_eq!(target_of("behaviour.max_choices")?, Target::Behaviour);
    Ok(())
}

#[test]
fn plumbing_keys_are_not_editable_and_say_so() {
    for key in [
        "llm.base_url",
        "downloads.movies",
        "easynews.base_url",
        "secrets.easynews",
    ] {
        match target_of(key) {
            Err(EditError::NotEditable(k)) => assert_eq!(k, key),
            other => panic!("{key}: {other:?}"),
        }
    }
    assert_eq!(
        EditError::NotEditable("llm.base_url".to_owned()).to_string(),
        "llm.base_url is not editable by Usenaut: edit the file by hand"
    );
}

#[test]
fn propose_refuses_a_plumbing_key_before_reading_any_file() -> TestResult {
    let tmp = tempfile::tempdir()?;
    // A folder that does not exist: reading anything would be an Io error, not NotEditable.
    let missing = tmp.path().join("nope");
    let op = set_op("llm.base_url", "\"http://x\"")?;
    assert!(matches!(
        propose(&missing, &[op]),
        Err(EditError::NotEditable(_))
    ));
    Ok(())
}

#[test]
fn remove_drops_the_item_and_keeps_every_comment() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let proposals = propose(
        tmp.path(),
        &[remove_op("quality.resolutions", "\"2160p\"")?],
    )?;
    assert_eq!(proposals.len(), 1);
    let p = &proposals[0];
    assert_eq!(p.target, Target::Video);
    assert!(!p.new_file);
    assert_eq!(p.before, VIDEO);
    let line = p
        .after
        .lines()
        .find(|l| l.starts_with("resolutions"))
        .ok_or("no resolutions line")?;
    assert_eq!(line, r#"resolutions = ["1080p", "720p"]"#);
    for comment in VIDEO.lines().filter(|l| l.trim_start().starts_with('#')) {
        assert!(p.after.lines().any(|l| l == comment), "lost {comment:?}");
    }
    VideoPrefs::from_toml_str(&p.after)?;
    Ok(())
}

#[test]
fn set_on_a_missing_video_file_starts_from_the_example_and_apply_creates_it() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let proposals = propose(tmp.path(), &[set_op("bar.movies", "\"2160p\"")?])?;
    assert_eq!(proposals.len(), 1);
    let p = &proposals[0];
    assert!(p.new_file);
    assert_eq!(p.before, EXAMPLE);
    let prefs = VideoPrefs::from_toml_str(&p.after)?;
    assert_eq!(prefs.bar.movies, "2160p".parse()?);
    assert!(!tmp.path().join("prefs").exists(), "propose wrote");

    apply(&proposals)?;
    let written = std::fs::read_to_string(tmp.path().join("prefs/video.toml"))?;
    assert_eq!(written, p.after);
    assert!(!tmp.path().join("prefs/video.toml.bak").exists());
    let mode = std::fs::metadata(tmp.path().join("prefs/video.toml"))?
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o644);
    Ok(())
}

#[test]
fn set_in_behaviour_changes_only_that_table() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "config.toml", CONFIG)?;
    let proposals = propose(tmp.path(), &[set_op("behaviour.max_choices", "7")?])?;
    assert_eq!(proposals.len(), 1);
    let p = &proposals[0];
    assert_eq!(p.target, Target::Behaviour);
    assert!(p.path.ends_with("config.toml"));
    assert!(p.after.contains("max_choices = 7"), "{}", p.after);
    let config = Config::from_toml_str(&p.after)?;
    assert_eq!(config.behaviour.max_choices, 7);
    // Every line but the changed one is byte-identical, in order.
    let before: Vec<_> = CONFIG
        .lines()
        .filter(|l| !l.starts_with("max_choices"))
        .collect();
    let after: Vec<_> = p
        .after
        .lines()
        .filter(|l| !l.starts_with("max_choices"))
        .collect();
    assert_eq!(before, after);
    Ok(())
}

#[test]
fn rejections_are_typed() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    assert!(matches!(
        propose(tmp.path(), &[set_op("quality.nonsense", "1")?]),
        Err(EditError::UnknownKey(k)) if k == "quality.nonsense"
    ));
    assert!(matches!(
        propose(tmp.path(), &[set_op("bar.movies", "\"999p\"")?]),
        Err(EditError::Invalid(_))
    ));
    assert!(matches!(
        propose(tmp.path(), &[remove_op("quality.resolutions", "\"480p\"")?]),
        Err(EditError::NotInList { .. })
    ));
    Ok(())
}

#[test]
fn move_puts_the_tied_group_first() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let op = EditOp::Move {
        key: "quality.codecs".to_owned(),
        item: val(r#"["x265","hevc","x264","h264"]"#)?,
        to: 0,
    };
    let proposals = propose(tmp.path(), &[op])?;
    let p = &proposals[0];
    let line = p
        .after
        .lines()
        .find(|l| l.starts_with("codecs"))
        .ok_or("no codecs line")?;
    assert_eq!(
        line,
        r#"codecs = [["x265", "hevc", "x264", "h264"], "av1"]"#
    );
    VideoPrefs::from_toml_str(&p.after)?;
    Ok(())
}

#[test]
fn insert_appends_or_places_an_item() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let at = |at| -> Result<String, Box<dyn Error>> {
        let op = EditOp::Insert {
            key: "quality.resolutions".to_owned(),
            item: val("\"480p\"")?,
            at,
        };
        let p = propose(tmp.path(), &[op])?;
        Ok(p[0]
            .after
            .lines()
            .find(|l| l.starts_with("resolutions"))
            .ok_or("no line")?
            .to_owned())
    };
    assert_eq!(
        at(None)?,
        r#"resolutions = ["2160p", "1080p", "720p", "480p"]"#
    );
    assert_eq!(
        at(Some(1))?,
        r#"resolutions = ["2160p", "480p", "1080p", "720p"]"#
    );
    Ok(())
}

#[test]
fn an_edit_that_changes_nothing_gives_no_proposal() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let proposals = propose(tmp.path(), &[set_op("bar.movies", "\"1080p\"")?])?;
    assert!(proposals.is_empty());
    Ok(())
}

#[test]
fn music_keys_edit_the_music_file_with_the_prefix_stripped() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let proposals = propose(
        tmp.path(),
        &[set_op("music.quality.formats", r#"["flac", "mp3"]"#)?],
    )?;
    let p = &proposals[0];
    assert_eq!(p.target, Target::Music);
    assert!(p.new_file);
    assert_eq!(p.before, "");
    assert!(p.path.ends_with("prefs/music.toml"));
    assert_eq!(p.after, "[quality]\nformats = [\"flac\", \"mp3\"]\n");
    Ok(())
}

#[test]
fn propose_writes_nothing_and_apply_keeps_a_bak_and_the_mode() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let file = tmp.path().join("prefs/video.toml");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))?;

    let proposals = propose(
        tmp.path(),
        &[remove_op("quality.resolutions", "\"2160p\"")?],
    )?;
    assert_eq!(std::fs::read_to_string(&file)?, VIDEO);
    assert!(!tmp.path().join("prefs/video.toml.bak").exists());

    apply(&proposals)?;
    assert_eq!(std::fs::read_to_string(&file)?, proposals[0].after);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("prefs/video.toml.bak"))?,
        VIDEO
    );
    assert_eq!(
        std::fs::metadata(&file)?.permissions().mode() & 0o777,
        0o600
    );
    Ok(())
}

#[test]
fn apply_refuses_a_file_changed_after_propose() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let file = tmp.path().join("prefs/video.toml");
    let proposals = propose(
        tmp.path(),
        &[remove_op("quality.resolutions", "\"2160p\"")?],
    )?;
    let outside = format!("{VIDEO}# edited elsewhere\n");
    std::fs::write(&file, &outside)?;

    match apply(&proposals) {
        Err(EditError::ChangedOnDisk(p)) => assert_eq!(p, file),
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_to_string(&file)?, outside);
    assert!(!tmp.path().join("prefs/video.toml.bak").exists());
    Ok(())
}

#[test]
fn apply_refuses_a_new_file_that_appeared_after_propose() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let proposals = propose(tmp.path(), &[set_op("bar.movies", "\"2160p\"")?])?;
    write(tmp.path(), "prefs/video.toml", "# someone was faster\n")?;
    assert!(matches!(
        apply(&proposals),
        Err(EditError::ChangedOnDisk(_))
    ));
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("prefs/video.toml"))?,
        "# someone was faster\n"
    );
    Ok(())
}

#[test]
fn the_diff_is_unified_and_names_the_path() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let proposals = propose(
        tmp.path(),
        &[remove_op("quality.resolutions", "\"2160p\"")?],
    )?;
    let p = &proposals[0];
    let diff = p.diff();
    let path = p.path.display().to_string();
    assert!(diff.starts_with(&format!("--- {path}")), "{diff}");
    assert!(diff.contains(&format!("\n+++ {path}")), "{diff}");
    assert!(
        diff.contains("\n-resolutions = [\"2160p\", \"1080p\", \"720p\"]\n"),
        "{diff}"
    );
    assert!(
        diff.contains("\n+resolutions = [\"1080p\", \"720p\"]\n"),
        "{diff}"
    );
    assert!(diff.contains("\n@@ "), "{diff}");
    Ok(())
}

#[test]
fn set_keeps_the_trailing_comment_and_normalises_an_array() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        tmp.path(),
        "prefs/video.toml",
        "[quality]\nresolutions = [\"2160p\"] # keep me\n",
    )?;
    let p = propose(
        tmp.path(),
        &[set_op("quality.resolutions", r#"["1080p","720p"]"#)?],
    )?;
    assert_eq!(
        p[0].after,
        "[quality]\nresolutions = [\"1080p\", \"720p\"] # keep me\n"
    );
    Ok(())
}

#[test]
fn an_item_matches_whatever_its_formatting() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        tmp.path(),
        "prefs/video.toml",
        "[quality]\nresolutions = [ \"2160p\",\"1080p\" ]\ncodecs = [\"av1\", [ \"x265\",\"hevc\" ]]\n",
    )?;
    let p = propose(
        tmp.path(),
        &[
            remove_op("quality.resolutions", "\"2160p\"")?,
            remove_op("quality.codecs", r#"["x265", "hevc"]"#)?,
        ],
    )?;
    assert!(
        p[0].after.contains("resolutions = [\"1080p\"]\n"),
        "{}",
        p[0].after
    );
    assert!(
        p[0].after.contains("codecs = [\"av1\"]\n"),
        "{}",
        p[0].after
    );
    Ok(())
}

#[test]
fn the_diff_has_three_lines_of_context() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let p = propose(
        tmp.path(),
        &[remove_op("quality.resolutions", "\"2160p\"")?],
    )?;
    let diff = p[0].diff();
    // Three lines of context each side: the comment above is in, `[bar]` four lines below is out.
    assert!(diff.contains("\n # resolutions, best first\n"), "{diff}");
    assert!(
        diff.contains("\n # AV1 first, then the tied group\n"),
        "{diff}"
    );
    assert!(!diff.contains("[bar]"), "{diff}");
    Ok(())
}

const PRIVATE: &str = "http://private-host.invalid:9000/v1";

#[test]
fn a_behaviour_diff_shows_only_the_behaviour_table() -> TestResult {
    let tmp = tempfile::tempdir()?;
    // No [behaviour] table, and [llm] is the last table: the new table lands next to it.
    write(
        tmp.path(),
        "config.toml",
        &format!("[downloads]\nmovies = \"/tmp/m\"\n\n[llm]\nbase_url = \"{PRIVATE}\"\n"),
    )?;
    let p = propose(
        tmp.path(),
        &[set_op("behaviour.on_clear_winner", "\"auto\"")?],
    )?;
    let diff = p[0].diff();
    assert!(diff.contains("+on_clear_winner = \"auto\""), "{diff}");
    assert!(!diff.contains("private-host"), "{diff}");
    assert!(
        !diff.contains("[llm]") && !diff.contains("[downloads]"),
        "{diff}"
    );
    // The file itself keeps its plumbing.
    assert!(p[0].after.contains(PRIVATE));

    write(
        tmp.path(),
        "config.toml",
        &format!("[behaviour]\nmax_choices = 5\n[llm]\nbase_url = \"{PRIVATE}\"\n"),
    )?;
    let p = propose(tmp.path(), &[set_op("behaviour.max_choices", "7")?])?;
    let diff = p[0].diff();
    assert!(
        diff.contains("-max_choices = 5") && diff.contains("+max_choices = 7"),
        "{diff}"
    );
    assert!(
        !diff.contains("private-host") && !diff.contains("[llm]"),
        "{diff}"
    );
    Ok(())
}

#[test]
fn a_malformed_config_error_never_quotes_the_source_line() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        tmp.path(),
        "config.toml",
        &format!("[llm]\nbase_url = {PRIVATE}\n"),
    )?;
    let e = match propose(tmp.path(), &[set_op("behaviour.max_choices", "7")?]) {
        Err(e) => e.to_string(),
        Ok(p) => panic!("{p:?}"),
    };
    assert!(!e.contains("private-host"), "{e}");
    assert!(e.contains("config.toml") && e.contains("line 2"), "{e}");
    let shown = usenaut_core::prefs_edit::show(tmp.path(), Target::Behaviour);
    match shown {
        Err(e) => {
            let e = e.to_string();
            assert!(
                !e.contains("private-host") && e.contains("config.toml"),
                "{e}"
            );
        }
        Ok(s) => panic!("{s:?}"),
    }
    Ok(())
}

#[test]
fn list_ops_on_a_key_the_file_omits_start_from_the_default_list() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", "[bar]\nmovies = \"720p\"\n")?;
    let insert = EditOp::Insert {
        key: "quality.resolutions".to_owned(),
        item: val("\"480p\"")?,
        at: None,
    };
    let p = propose(tmp.path(), &[insert])?;
    assert!(
        p[0].after
            .contains("resolutions = [\"2160p\", \"1080p\", \"720p\", \"480p\"]"),
        "{}",
        p[0].after
    );
    let p = propose(
        tmp.path(),
        &[remove_op("quality.resolutions", "\"2160p\"")?],
    )?;
    assert!(
        p[0].after.contains("resolutions = [\"1080p\", \"720p\"]"),
        "{}",
        p[0].after
    );
    VideoPrefs::from_toml_str(&p[0].after)?;

    let insert = EditOp::Insert {
        key: "music.quality.formats".to_owned(),
        item: val("\"flac\"")?,
        at: Some(0),
    };
    let p = propose(tmp.path(), &[insert])?;
    assert_eq!(p[0].after, "[quality]\nformats = [\"flac\", \"mp3\"]\n");
    Ok(())
}

#[test]
fn a_symlinked_file_is_written_through_and_stays_a_link() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let store = tmp.path().join("store");
    std::fs::create_dir_all(&store)?;
    std::fs::write(store.join("video.toml"), VIDEO)?;
    std::fs::create_dir_all(tmp.path().join("cfg/prefs"))?;
    let link = tmp.path().join("cfg/prefs/video.toml");
    std::os::unix::fs::symlink(store.join("video.toml"), &link)?;

    let p = propose(
        &tmp.path().join("cfg"),
        &[remove_op("quality.resolutions", "\"2160p\"")?],
    )?;
    apply(&p)?;
    assert!(std::fs::symlink_metadata(&link)?.file_type().is_symlink());
    assert_eq!(
        std::fs::read_to_string(store.join("video.toml"))?,
        p[0].after
    );
    assert_eq!(
        std::fs::read_to_string(store.join("video.toml.bak"))?,
        VIDEO
    );
    assert!(!tmp.path().join("cfg/prefs/video.toml.bak").exists());
    Ok(())
}

#[test]
fn a_write_error_names_the_path() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let p = propose(
        tmp.path(),
        &[remove_op("quality.resolutions", "\"2160p\"")?],
    )?;
    let dir = tmp.path().join("prefs");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555))?;
    let result = apply(&p);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755))?;
    match result {
        Err(e @ EditError::Io(_)) => {
            let e = e.to_string();
            assert!(
                e.starts_with(&format!("cannot write {}", p[0].path.display())),
                "{e}"
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_to_string(&p[0].path)?, VIDEO);
    Ok(())
}

#[test]
fn a_music_rejection_does_not_echo_the_value() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let e = match propose(
        tmp.path(),
        &[set_op("music.quality.formats", "\"hunter2-sentinel\"")?],
    ) {
        Err(EditError::Invalid(m)) => m,
        other => panic!("{other:?}"),
    };
    assert!(!e.contains("hunter2-sentinel"), "{e}");
    Ok(())
}

#[test]
fn move_past_the_end_clamps_to_the_end() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let op = EditOp::Move {
        key: "quality.resolutions".to_owned(),
        item: val("\"2160p\"")?,
        to: 99,
    };
    let p = propose(tmp.path(), &[op])?;
    assert!(
        p[0].after
            .contains("resolutions = [\"1080p\", \"720p\", \"2160p\"]"),
        "{}",
        p[0].after
    );
    Ok(())
}

#[test]
fn an_unknown_key_error_names_the_unknown_op_not_the_first() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(tmp.path(), "prefs/video.toml", VIDEO)?;
    let ops = [
        set_op("bar.movies", "\"720p\"")?,
        set_op("quality.nonsense", "1")?,
    ];
    assert!(matches!(
        propose(tmp.path(), &ops),
        Err(EditError::UnknownKey(k)) if k == "quality.nonsense"
    ));
    Ok(())
}

#[test]
fn indexer_and_metadata_are_plumbing_too() {
    for key in ["indexer.base_url", "metadata.tmdb_base_url"] {
        assert!(
            matches!(target_of(key), Err(EditError::NotEditable(_))),
            "{key}"
        );
    }
}

#[test]
fn an_empty_music_file_that_appeared_after_propose_is_refused() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let p = propose(
        tmp.path(),
        &[set_op("music.quality.formats", r#"["flac"]"#)?],
    )?;
    assert_eq!(p[0].before, "");
    write(tmp.path(), "prefs/music.toml", "")?;
    assert!(matches!(apply(&p), Err(EditError::ChangedOnDisk(_))));
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("prefs/music.toml"))?,
        ""
    );
    Ok(())
}

#[test]
fn the_omitted_music_default_is_the_loaders_own() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let defaults = usenaut_core::prefs::MusicPrefs::default().quality.formats;
    let insert = EditOp::Insert {
        key: "music.quality.formats".to_owned(),
        item: val("\"zzz\"")?,
        at: None,
    };
    let p = propose(tmp.path(), &[insert])?;
    let parsed: toml::Table = toml::from_str(&p[0].after)?;
    let got: Vec<String> = parsed["quality"]["formats"]
        .as_array()
        .ok_or("not an array")?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let mut want = defaults;
    want.push("zzz".to_owned());
    assert_eq!(got, want);
    Ok(())
}

#[test]
fn a_behaviour_diff_numbers_its_hunks_by_the_files_lines_and_starts_at_the_header() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        tmp.path(),
        "config.toml",
        "# top\n\n[llm]\nmodel = \"m\"\n\n[behaviour]\nmax_choices = 5\n",
    )?;
    let p = propose(tmp.path(), &[set_op("behaviour.max_choices", "7")?])?;
    let diff = p[0].diff();
    assert!(diff.contains("\n@@ -6,2 +6,2 @@\n"), "{diff}");
    assert!(
        diff.contains("\n-max_choices = 5\n+max_choices = 7\n"),
        "{diff}"
    );

    write(tmp.path(), "config.toml", "[llm]\nmodel = \"m\"\n")?;
    let p = propose(tmp.path(), &[set_op("behaviour.max_choices", "7")?])?;
    let diff = p[0].diff();
    assert!(
        diff.contains("\n+[behaviour]\n+max_choices = 7\n"),
        "{diff}"
    );
    assert!(!diff.contains("\n+\n"), "{diff}");
    Ok(())
}
