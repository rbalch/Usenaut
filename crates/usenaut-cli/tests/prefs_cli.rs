//! Acceptance tests for TP-03, `usenaut prefs show` and `prefs set`: `run_with_input`
//! in-process against a temporary `XDG_CONFIG_HOME`.

use std::error::Error;
use std::io::Cursor;
use std::path::Path;

type TestResult = Result<(), Box<dyn Error>>;

const SECRET_URL: &str = "http://private-host.invalid:9000/v1";

const CONFIG: &str = r#"[llm]
base_url = "http://private-host.invalid:9000/v1"

[behaviour]
max_choices = 5
"#;

struct Outcome {
    code: i32,
    out: String,
    err: String,
}

fn prefs(home: &Path, args: &[&str], input: &str, is_tty: bool) -> Result<Outcome, Box<dyn Error>> {
    let home = home.to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(home.clone()),
        "HOME" => Some("/nonexistent-home".to_owned()),
        _ => None,
    };
    let args: Vec<String> = std::iter::once("prefs")
        .chain(args.iter().copied())
        .map(str::to_owned)
        .collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut stdin = Cursor::new(input.as_bytes().to_vec());
    let code = usenaut_cli::run_with_input(&args, &env, &mut stdin, is_tty, &mut out, &mut err);
    Ok(Outcome {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
    })
}

fn config_home() -> Result<tempfile::TempDir, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("usenaut");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("config.toml"), CONFIG)?;
    Ok(tmp)
}

fn video_path(home: &Path) -> std::path::PathBuf {
    home.join("usenaut/prefs/video.toml")
}

#[test]
fn show_prints_the_three_headers_and_says_a_missing_file_uses_defaults() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(tmp.path(), &["show"], "", false)?;
    assert_eq!(o.code, 0, "{}", o.err);
    let base = tmp.path().join("usenaut");
    let video = base.join("prefs/video.toml").display().to_string();
    let music = base.join("prefs/music.toml").display().to_string();
    let config = base.join("config.toml").display().to_string();
    assert!(
        o.out
            .contains(&format!("# {video} (missing: the defaults apply)")),
        "{}",
        o.out
    );
    assert!(o.out.contains(&format!("# {music}")), "{}", o.out);
    assert!(o.out.contains(&format!("# {config}")), "{}", o.out);
    assert!(!o.out.contains(SECRET_URL), "{}", o.out);
    Ok(())
}

#[test]
fn show_behaviour_prints_that_table_and_no_llm_line() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(tmp.path(), &["show", "behaviour"], "", false)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("[behaviour]"), "{}", o.out);
    assert!(o.out.contains("max_choices = 5"), "{}", o.out);
    assert!(!o.out.contains("[llm]"), "{}", o.out);
    assert!(!o.out.contains("base_url"), "{}", o.out);
    Ok(())
}

#[test]
fn show_prints_a_file_as_written() -> TestResult {
    let tmp = config_home()?;
    let path = video_path(tmp.path());
    std::fs::create_dir_all(path.parent().ok_or("no parent")?)?;
    std::fs::write(&path, "# mine\n[bar]\nmovies = \"720p\"\n")?;
    let o = prefs(tmp.path(), &["show", "video"], "", false)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(
        o.out.starts_with(&format!("# {}\n", path.display())),
        "{}",
        o.out
    );
    assert!(
        o.out.contains("# mine\n[bar]\nmovies = \"720p\"\n"),
        "{}",
        o.out
    );
    Ok(())
}

#[test]
fn set_with_y_writes_the_file_and_exits_0() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(tmp.path(), &["set", "bar.movies", "2160p"], "y\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    let text = std::fs::read_to_string(video_path(tmp.path()))?;
    assert!(text.contains("movies = \"2160p\""), "{text}");
    assert!(o.out.contains("+movies = \"2160p\""), "{}", o.out);
    assert!(
        o.out.contains(&format!(
            "Write {}? [y/N] ",
            video_path(tmp.path()).display()
        )),
        "{}",
        o.out
    );
    assert!(!o.out.contains(SECRET_URL), "{}", o.out);
    Ok(())
}

#[test]
fn set_with_n_prints_not_written_and_leaves_the_file_alone() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(tmp.path(), &["set", "bar.movies", "2160p"], "n\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("not written"), "{}", o.out);
    assert!(!video_path(tmp.path()).exists());
    Ok(())
}

#[test]
fn set_without_a_terminal_refuses_unless_yes() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(tmp.path(), &["set", "bar.movies", "2160p"], "y\n", false)?;
    assert_eq!(o.code, 2);
    assert!(
        o.err
            .contains("refusing to write without a terminal: pass --yes"),
        "{}",
        o.err
    );
    assert!(!video_path(tmp.path()).exists());

    let o = prefs(
        tmp.path(),
        &["set", "--yes", "bar.movies", "2160p"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    let text = std::fs::read_to_string(video_path(tmp.path()))?;
    assert!(text.contains("movies = \"2160p\""), "{text}");
    Ok(())
}

#[test]
fn set_reads_a_toml_value_and_edits_behaviour() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(
        tmp.path(),
        &["set", "--yes", "behaviour.max_choices", "7"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    let text = std::fs::read_to_string(tmp.path().join("usenaut/config.toml"))?;
    assert!(text.contains("max_choices = 7"), "{text}");
    assert!(text.contains(SECRET_URL), "plumbing must survive: {text}");
    assert!(tmp.path().join("usenaut/config.toml.bak").exists());
    Ok(())
}

#[test]
fn plumbing_keys_exit_2_with_not_editable_and_no_diff() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(
        tmp.path(),
        &["set", "llm.base_url", "http://x"],
        "y\n",
        true,
    )?;
    assert_eq!(o.code, 2);
    assert!(o.err.contains("not editable"), "{}", o.err);
    assert!(
        !o.out.contains("---") && !o.out.contains("+++"),
        "{}",
        o.out
    );
    assert!(!format!("{}{}", o.out, o.err).contains(SECRET_URL));
    let config = std::fs::read_to_string(tmp.path().join("usenaut/config.toml"))?;
    assert_eq!(config, CONFIG);
    Ok(())
}

#[test]
fn unknown_and_invalid_keys_exit_2() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(
        tmp.path(),
        &["set", "--yes", "quality.nonsense", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(o.err.contains("quality.nonsense"), "{}", o.err);
    let o = prefs(
        tmp.path(),
        &["set", "--yes", "bar.movies", "999p"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(!video_path(tmp.path()).exists());
    Ok(())
}

#[test]
fn only_y_or_yes_writes_whatever_the_case() -> TestResult {
    for (answer, writes) in [
        ("y\n", true),
        ("Y\n", true),
        ("yes\n", true),
        ("YES\n", true),
        ("\n", false),
        ("", false),
        ("maybe\n", false),
        ("n\n", false),
        ("no\n", false),
    ] {
        let tmp = config_home()?;
        let o = prefs(tmp.path(), &["set", "bar.movies", "2160p"], answer, true)?;
        assert_eq!(o.code, 0, "{answer:?}: {}", o.err);
        assert_eq!(video_path(tmp.path()).exists(), writes, "{answer:?}");
        assert_eq!(
            o.out.contains("not written"),
            !writes,
            "{answer:?}: {}",
            o.out
        );
    }
    Ok(())
}

#[test]
fn show_behaviour_on_a_broken_config_fails_with_the_path_and_no_source() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("usenaut");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("config.toml"),
        format!("[llm]\nbase_url = {SECRET_URL}\n"),
    )?;
    let o = prefs(tmp.path(), &["show", "behaviour"], "", false)?;
    assert_eq!(o.code, 2, "{}", o.out);
    assert!(o.err.contains("config.toml"), "{}", o.err);
    assert!(!format!("{}{}", o.out, o.err).contains("private-host"));
    Ok(())
}

#[test]
fn a_behaviour_edit_never_prints_the_llm_url_even_beside_it() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("usenaut");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("config.toml"),
        format!("[llm]\nbase_url = \"{SECRET_URL}\"\n"),
    )?;
    let o = prefs(
        tmp.path(),
        &["set", "--yes", "behaviour.on_clear_winner", "auto"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("+on_clear_winner = \"auto\""), "{}", o.out);
    assert!(!format!("{}{}", o.out, o.err).contains("private-host"));
    Ok(())
}

#[test]
fn a_set_that_changes_nothing_says_so_and_exits_0() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(
        tmp.path(),
        &["set", "--yes", "bar.movies", "1080p"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("nothing to change"), "{}", o.out);
    assert!(!video_path(tmp.path()).exists());
    Ok(())
}

#[test]
fn show_rejects_an_unknown_file_name() -> TestResult {
    let tmp = config_home()?;
    let o = prefs(tmp.path(), &["show", "secrets"], "", false)?;
    assert_eq!(o.code, 2);
    assert!(o.out.is_empty(), "{}", o.out);
    Ok(())
}
