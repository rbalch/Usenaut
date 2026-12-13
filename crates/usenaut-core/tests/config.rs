//! Acceptance tests for T-01: config, secrets and prefs loading.
//!
//! Every test uses a temp config dir and an injected environment lookup; nothing touches
//! the real `~/.config/usenaut`, the process environment, or the network.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use usenaut_core::config::{Config, OnClearWinner};
use usenaut_core::paths;
use usenaut_core::prefs::{MusicPrefs, VideoPrefs};
use usenaut_core::secrets::Secrets;

type TestResult = Result<(), Box<dyn Error>>;

const FAKE_PASS: &str = "hunter2-fake-pass";

fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |k| map.get(k).cloned()
}

fn write(path: &Path, body: &str, mode: u32) -> TestResult {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, body)?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

fn secrets_body() -> String {
    format!(
        "[easynews]\nusername = \"fake-user\"\npassword = \"{FAKE_PASS}\"\n\n[tmdb]\napi_key = \"fake-tmdb\"\n"
    )
}

const DRAFT_CONFIG: &str = r#"
[llm]
base_url = "http://llm.example.invalid:8000/v1"
model = "inkling-2-mini"
max_tokens = 4000
timeout_secs = 120

[downloads]
tv = "~/Downloads/tv"
movies = "~/Downloads/movies"
music = "~/Downloads/music"

[behaviour]
on_clear_winner = "ask"
max_choices = 5
"#;

const DRAFT_VIDEO: &str = r#"
[quality]
strategy = "highest"
resolutions = ["2160p", "1080p", "720p"]
codecs = ["av1", ["x265", "hevc", "x264", "h264"]]
codec_fallback = "deprioritise"

[language]
audio = ["en"]
require = true

[limits]
# max_size_gb = 0.0

[sources]
# block = ["cam", "telesync", "ts", "screener"]

[movies]

[tv]
match_sister_episodes = true
"#;

#[test]
fn loads_everything_from_a_temp_xdg_config_home() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let xdg = tmp.path().to_str().ok_or("utf8")?;
    let env = env_of(&[("XDG_CONFIG_HOME", xdg), ("HOME", "/nonexistent-home")]);

    let dir = paths::config_dir(&env)?;
    assert_eq!(dir, tmp.path().join("usenaut"));

    write(&dir.join("config.toml"), DRAFT_CONFIG, 0o644)?;
    write(&dir.join("prefs/video.toml"), DRAFT_VIDEO, 0o644)?;
    write(&dir.join("secrets.toml"), &secrets_body(), 0o600)?;

    let config = Config::load(&dir)?;
    let prefs = VideoPrefs::load(&dir)?;
    let secrets = Secrets::load(&dir, &env)?;

    assert_eq!(config.llm.model, "inkling-2-mini");
    assert_eq!(prefs.quality.resolutions, ["2160p", "1080p", "720p"]);
    assert_eq!(secrets.easynews.username, "fake-user");
    assert_eq!(secrets.easynews.password.expose(), FAKE_PASS);
    Ok(())
}

#[test]
fn config_and_data_dirs_fall_back_to_home() -> TestResult {
    let env = env_of(&[("HOME", "/home/someone")]);
    assert_eq!(
        paths::config_dir(&env)?,
        PathBuf::from("/home/someone/.config/usenaut")
    );
    assert_eq!(
        paths::data_dir(&env)?,
        PathBuf::from("/home/someone/.local/share/usenaut")
    );

    let env = env_of(&[
        ("HOME", "/home/someone"),
        ("XDG_DATA_HOME", "/srv/data"),
        ("XDG_CONFIG_HOME", "/srv/cfg"),
    ]);
    assert_eq!(paths::data_dir(&env)?, PathBuf::from("/srv/data/usenaut"));
    assert_eq!(paths::config_dir(&env)?, PathBuf::from("/srv/cfg/usenaut"));
    Ok(())
}

#[test]
fn tilde_is_expanded_in_configured_paths() {
    let home = Path::new("/home/someone");
    assert_eq!(
        paths::expand_tilde("~/Downloads/tv", home),
        PathBuf::from("/home/someone/Downloads/tv")
    );
    assert_eq!(
        paths::expand_tilde("/abs/path", home),
        PathBuf::from("/abs/path")
    );
}

#[test]
fn secrets_file_with_loose_mode_is_refused_and_names_the_path() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("secrets.toml");
    write(&path, &secrets_body(), 0o644)?;

    let err = Secrets::load(tmp.path(), &env_of(&[]))
        .err()
        .ok_or("expected a permission error")?;
    let msg = err.to_string();
    assert!(msg.contains(path.to_str().ok_or("utf8")?), "{msg}");
    assert!(msg.contains("0644"), "{msg}");
    assert!(!msg.contains(FAKE_PASS), "{msg}");
    Ok(())
}

#[test]
fn env_vars_override_the_secrets_file() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(&tmp.path().join("secrets.toml"), &secrets_body(), 0o600)?;
    let env = env_of(&[
        ("USENAUT_EASYNEWS_USER", "env-user"),
        ("USENAUT_EASYNEWS_PASS", "env-pass"),
    ]);

    let secrets = Secrets::load(tmp.path(), &env)?;
    assert_eq!(secrets.easynews.username, "env-user");
    assert_eq!(secrets.easynews.password.expose(), "env-pass");
    Ok(())
}

#[test]
fn both_env_vars_make_a_missing_file_fine() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let env = env_of(&[
        ("USENAUT_EASYNEWS_USER", "env-user"),
        ("USENAUT_EASYNEWS_PASS", "env-pass"),
    ]);
    let secrets = Secrets::load(tmp.path(), &env)?;
    assert_eq!(secrets.easynews.username, "env-user");
    assert!(secrets.tmdb_api_key.is_none());

    // One variable alone is not enough without the file.
    let one = env_of(&[("USENAUT_EASYNEWS_USER", "env-user")]);
    assert!(Secrets::load(tmp.path(), &one).is_err());
    Ok(())
}

#[test]
fn debug_and_display_never_show_secret_values() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(&tmp.path().join("secrets.toml"), &secrets_body(), 0o600)?;
    let secrets = Secrets::load(tmp.path(), &env_of(&[]))?;

    let debug = format!("{secrets:?}");
    assert!(!debug.contains(FAKE_PASS), "{debug}");
    assert!(!debug.contains("fake-tmdb"), "{debug}");
    assert!(debug.contains("[redacted]"), "{debug}");
    assert_eq!(format!("{}", secrets.easynews.password), "[redacted]");
    assert_eq!(format!("{:?}", secrets.easynews.password), "[redacted]");
    Ok(())
}

#[test]
fn malformed_secrets_error_does_not_leak_values() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let body = format!("[easynews]\nusername = \"u\"\npassword = {FAKE_PASS}\n");
    write(&tmp.path().join("secrets.toml"), &body, 0o600)?;
    let err = Secrets::load(tmp.path(), &env_of(&[]))
        .err()
        .ok_or("expected a parse error")?;
    let msg = format!("{err} / {err:?}");
    assert!(msg.contains("secrets.toml"), "{msg}");
    assert!(!msg.contains(FAKE_PASS), "{msg}");
    Ok(())
}

#[test]
fn unknown_config_key_errors_and_names_the_key() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        &tmp.path().join("config.toml"),
        "[llm]\nmodle = \"typo\"\n",
        0o644,
    )?;
    let err = Config::load(tmp.path())
        .err()
        .ok_or("expected an unknown-key error")?;
    let msg = err.to_string();
    assert!(msg.contains("modle"), "{msg}");
    assert!(msg.contains("config.toml"), "{msg}");
    Ok(())
}

#[test]
fn unknown_prefs_key_errors_and_names_the_key() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        &tmp.path().join("prefs/video.toml"),
        "[quality]\nstrateg = \"x\"\n",
        0o644,
    )?;
    let err = VideoPrefs::load(tmp.path())
        .err()
        .ok_or("expected an unknown-key error")?;
    assert!(err.to_string().contains("strateg"), "{err}");
    Ok(())
}

#[test]
fn missing_files_and_sections_get_defaults() -> TestResult {
    let tmp = tempfile::tempdir()?;

    // No file at all.
    let config = Config::load(tmp.path())?;
    assert_eq!(config.downloads.segments, 4);
    assert_eq!(config.downloads.concurrent_files, 2);
    assert!(config.downloads.bandwidth_limit.is_none());
    assert!(config.downloads.templates.movie.contains("{title}"));
    assert!(config.downloads.templates.tv.contains("{show}"));
    assert_eq!(config.behaviour.on_clear_winner, OnClearWinner::Ask);
    assert!(config.behaviour.max_choices > 0);
    assert!(config.behaviour.clear_winner_margin > 0.0);

    // A file with only one section.
    write(
        &tmp.path().join("config.toml"),
        "[behaviour]\nmax_choices = 9\n",
        0o644,
    )?;
    let config = Config::load(tmp.path())?;
    assert_eq!(config.behaviour.max_choices, 9);
    assert_eq!(config.downloads.segments, 4);
    assert!(!config.llm.model.is_empty());

    // Prefs with no file still carry the documented defaults.
    let prefs = VideoPrefs::load(tmp.path())?;
    assert!(!prefs.quality.resolutions.is_empty());
    assert!(!prefs.sources.ladder.is_empty());
    Ok(())
}

#[test]
fn optional_download_knobs_parse() -> TestResult {
    let body = r#"
[downloads]
segments = 8
concurrent_files = 1
bandwidth_limit = "20MB/s"

[downloads.templates]
movie = "{title}.{ext}"
tv = "{show}/{ext}"

[behaviour]
on_clear_winner = "auto"
clear_winner_margin = 12.5
"#;
    let config = Config::from_toml_str(body)?;
    assert_eq!(config.downloads.segments, 8);
    assert_eq!(config.downloads.concurrent_files, 1);
    assert_eq!(config.downloads.bandwidth_limit.as_deref(), Some("20MB/s"));
    assert_eq!(config.downloads.templates.movie, "{title}.{ext}");
    assert_eq!(config.behaviour.on_clear_winner, OnClearWinner::Auto);
    assert_eq!(config.behaviour.clear_winner_margin, 12.5);
    Ok(())
}

#[test]
fn the_users_draft_config_shape_parses() -> TestResult {
    let config = Config::from_toml_str(DRAFT_CONFIG)?;
    assert_eq!(config.llm.base_url, "http://llm.example.invalid:8000/v1");
    assert_eq!(config.llm.max_tokens, 4000);
    assert_eq!(config.llm.timeout_secs, 120);
    assert_eq!(config.downloads.tv, "~/Downloads/tv");
    assert_eq!(config.downloads.movies, "~/Downloads/movies");
    assert_eq!(config.downloads.music, "~/Downloads/music");
    assert_eq!(config.behaviour.max_choices, 5);
    assert_eq!(config.behaviour.on_clear_winner, OnClearWinner::Ask);
    Ok(())
}

#[test]
fn the_users_draft_video_prefs_shape_parses() -> TestResult {
    let prefs = VideoPrefs::from_toml_str(DRAFT_VIDEO)?;
    assert_eq!(prefs.quality.strategy, "highest");
    assert_eq!(prefs.quality.resolutions, ["2160p", "1080p", "720p"]);
    assert_eq!(prefs.quality.codecs.len(), 2);
    assert_eq!(prefs.quality.codec_fallback, "deprioritise");
    assert_eq!(prefs.language.audio, ["en"]);
    assert!(prefs.language.require);
    assert!(prefs.limits.max_size_gb.is_none());
    assert!(prefs.tv.match_sister_episodes);
    // Fields the draft does not mention still have defaults.
    assert!(!prefs.sources.ladder.is_empty());
    assert!(!prefs.size_bands.is_empty());
    Ok(())
}

#[test]
fn the_shipped_example_prefs_file_parses_with_the_spec_defaults() -> TestResult {
    let body = include_str!("../../../docs/examples/prefs/video.toml");
    let prefs = VideoPrefs::from_toml_str(body)?;
    assert_eq!(
        prefs.sources.ladder,
        ["remux", "bluray", "web-dl", "webrip", "hdtv"]
    );
    for blocked in ["cam", "ts", "screener", "telecine"] {
        assert!(
            prefs.sources.block.iter().any(|b| b == blocked),
            "{blocked}"
        );
    }
    assert!(prefs.size_bands.contains_key("remux"));
    assert!(prefs.hdr.dolby_vision_only < 0);
    assert!(prefs.language.dual_audio_penalty > 0);
    Ok(())
}

#[test]
fn music_prefs_parse() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        &tmp.path().join("prefs/music.toml"),
        "[quality]\nformats = [\"mp3\"]\n# bitrate = [\"320\", \"v0\"]\n",
        0o644,
    )?;
    let music = MusicPrefs::load(tmp.path())?;
    assert_eq!(music.quality.formats, ["mp3"]);
    Ok(())
}

#[test]
fn easynews_base_url_defaults_to_the_members_site() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let config = Config::load(tmp.path())?;
    assert_eq!(config.easynews.base_url, "https://members.easynews.com");
    Ok(())
}

#[test]
fn easynews_base_url_is_read_when_configured() -> TestResult {
    let config = Config::from_toml_str("[easynews]\nbase_url = \"http://127.0.0.1:8765\"\n")?;
    assert_eq!(config.easynews.base_url, "http://127.0.0.1:8765");
    Ok(())
}

#[test]
fn empty_easynews_base_url_is_rejected_naming_the_key() {
    let err = Config::from_toml_str("[easynews]\nbase_url = \"  \"\n")
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(err.contains("easynews.base_url"), "{err}");
}

#[test]
fn unknown_key_under_easynews_is_rejected() {
    let err = Config::from_toml_str("[easynews]\nbase_ulr = \"x\"\n")
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(err.contains("base_ulr"), "{err}");
}

#[test]
fn tvmaze_base_url_defaults_to_the_public_api() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let config = Config::load(tmp.path())?;
    assert_eq!(config.metadata.tvmaze_base_url, "https://api.tvmaze.com");
    let config = Config::from_toml_str("[metadata]\n")?;
    assert_eq!(config.metadata.tvmaze_base_url, "https://api.tvmaze.com");
    Ok(())
}

#[test]
fn tvmaze_base_url_is_read_when_configured() -> TestResult {
    let config =
        Config::from_toml_str("[metadata]\ntvmaze_base_url = \"http://127.0.0.1:8765\"\n")?;
    assert_eq!(config.metadata.tvmaze_base_url, "http://127.0.0.1:8765");
    Ok(())
}

#[test]
fn an_empty_or_malformed_tvmaze_base_url_is_invalid_naming_the_key() {
    for bad in ["", "not a url", "ftp://x"] {
        let err =
            Config::from_toml_str(&format!("[metadata]\ntvmaze_base_url = \"{bad}\"\n")).err();
        assert!(
            matches!(&err, Some(usenaut_core::error::Error::Invalid { key, .. })
                if key == "metadata.tvmaze_base_url"),
            "{bad:?}: {err:?}"
        );
    }
}

#[test]
fn an_unknown_key_under_metadata_is_rejected() {
    let err = Config::from_toml_str("[metadata]\ntvmaze_url = \"x\"\n")
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(err.contains("tvmaze_url"), "{err}");
}

#[test]
fn easynews_base_url_must_be_an_http_url() {
    for bad in ["ftp://x", "not a url", "file:///tmp"] {
        let err = Config::from_toml_str(&format!("[easynews]\nbase_url = \"{bad}\"\n"))
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(err.contains("easynews.base_url"), "{bad}: {err}");
        assert!(err.contains("config.toml"), "{bad}: {err}");
    }
}

#[test]
fn tmdb_base_url_defaults_to_the_public_api_and_is_read_when_configured() -> TestResult {
    let config = Config::from_toml_str("[metadata]\n")?;
    assert_eq!(
        config.metadata.tmdb_base_url,
        "https://api.themoviedb.org/3"
    );
    let config =
        Config::from_toml_str("[metadata]\ntmdb_base_url = \"http://127.0.0.1:8765/3\"\n")?;
    assert_eq!(config.metadata.tmdb_base_url, "http://127.0.0.1:8765/3");
    Ok(())
}

#[test]
fn a_malformed_tmdb_base_url_is_invalid_naming_the_key() {
    for bad in ["", "not a url", "ftp://x"] {
        let err = Config::from_toml_str(&format!("[metadata]\ntmdb_base_url = \"{bad}\"\n")).err();
        assert!(
            matches!(&err, Some(usenaut_core::error::Error::Invalid { key, .. })
                if key == "metadata.tmdb_base_url"),
            "{bad:?}: {err:?}"
        );
    }
}

#[test]
fn the_tmdb_env_var_gives_a_key_with_no_tmdb_section_and_wins_over_the_file() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let no_tmdb = "[easynews]\nusername = \"u\"\npassword = \"p\"\n";
    write(&tmp.path().join("secrets.toml"), no_tmdb, 0o600)?;
    let env = env_of(&[("USENAUT_TMDB_API_KEY", "env-tmdb")]);
    let secrets = Secrets::load(tmp.path(), &env)?;
    assert_eq!(
        secrets.tmdb_api_key.as_ref().map(|k| k.expose()),
        Some("env-tmdb")
    );

    write(&tmp.path().join("secrets.toml"), &secrets_body(), 0o600)?;
    let secrets = Secrets::load(tmp.path(), &env)?;
    assert_eq!(
        secrets.tmdb_api_key.as_ref().map(|k| k.expose()),
        Some("env-tmdb"),
        "the environment wins over the file's fake-tmdb"
    );
    let from_file = Secrets::load(tmp.path(), &env_of(&[]))?;
    assert_eq!(
        from_file.tmdb_api_key.as_ref().map(|k| k.expose()),
        Some("fake-tmdb")
    );
    Ok(())
}

#[test]
fn an_empty_tmdb_env_var_is_not_a_key() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let no_tmdb = "[easynews]\nusername = \"u\"\npassword = \"p\"\n";
    write(&tmp.path().join("secrets.toml"), no_tmdb, 0o600)?;
    let secrets = Secrets::load(tmp.path(), &env_of(&[("USENAUT_TMDB_API_KEY", "")]))?;
    assert!(secrets.tmdb_api_key.is_none());
    Ok(())
}

// HTF-05: the `[indexer]` table in secrets.toml and config.toml.

#[test]
fn a_secrets_file_with_an_indexer_table_loads_and_gives_the_key() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let body = format!(
        "{}\n[indexer]\napi_key = \"file-indexer\"\n",
        secrets_body()
    );
    write(&tmp.path().join("secrets.toml"), &body, 0o600)?;
    let secrets = Secrets::load(tmp.path(), &env_of(&[]))?;
    assert_eq!(
        secrets.indexer_api_key.as_ref().map(|k| k.expose()),
        Some("file-indexer")
    );
    assert!(!format!("{secrets:?}").contains("file-indexer"));
    Ok(())
}

#[test]
fn the_indexer_env_var_gives_a_key_and_wins_over_the_file() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let body = format!(
        "{}\n[indexer]\napi_key = \"file-indexer\"\n",
        secrets_body()
    );
    write(&tmp.path().join("secrets.toml"), &body, 0o600)?;
    let env = env_of(&[("USENAUT_INDEXER_API_KEY", "env-indexer")]);
    write(&tmp.path().join("secrets.toml"), &secrets_body(), 0o600)?;
    assert!(
        Secrets::load(tmp.path(), &env_of(&[]))?
            .indexer_api_key
            .is_none(),
        "no table and no variable: no key"
    );
    write(&tmp.path().join("secrets.toml"), &body, 0o600)?;
    let secrets = Secrets::load(tmp.path(), &env)?;
    assert_eq!(
        secrets.indexer_api_key.as_ref().map(|k| k.expose()),
        Some("env-indexer")
    );
    write(&tmp.path().join("secrets.toml"), &secrets_body(), 0o600)?;
    let secrets = Secrets::load(tmp.path(), &env)?;
    assert_eq!(
        secrets.indexer_api_key.as_ref().map(|k| k.expose()),
        Some("env-indexer"),
        "the variable gives a key when the file has no indexer table"
    );
    Ok(())
}

#[test]
fn an_empty_indexer_key_or_env_var_is_not_a_key() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let body = format!("{}\n[indexer]\napi_key = \"\"\n", secrets_body());
    write(&tmp.path().join("secrets.toml"), &body, 0o600)?;
    let secrets = Secrets::load(tmp.path(), &env_of(&[("USENAUT_INDEXER_API_KEY", "")]))?;
    assert!(secrets.indexer_api_key.is_none());
    Ok(())
}

#[test]
fn an_unknown_key_inside_the_secrets_indexer_table_is_still_an_error() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let ok = format!("{}\n[indexer]\napi_key = \"k\"\n", secrets_body());
    write(&tmp.path().join("secrets.toml"), &ok, 0o600)?;
    assert!(Secrets::load(tmp.path(), &env_of(&[])).is_ok());
    let body = format!("{ok}host = \"x\"\n");
    write(&tmp.path().join("secrets.toml"), &body, 0o600)?;
    let err = Secrets::load(tmp.path(), &env_of(&[])).err();
    assert!(
        matches!(&err, Some(usenaut_core::error::Error::Parse { .. })),
        "{err:?}"
    );
    // An unknown table is an error too: only `[indexer]` was added.
    let body = format!("{}\n[indexr]\napi_key = \"k\"\n", secrets_body());
    write(&tmp.path().join("secrets.toml"), &body, 0o600)?;
    assert!(Secrets::load(tmp.path(), &env_of(&[])).is_err());
    Ok(())
}

#[test]
fn indexer_base_url_defaults_to_nzbgeek_and_is_read_when_configured() -> TestResult {
    assert_eq!(
        Config::default().indexer.base_url,
        "https://api.nzbgeek.info"
    );
    let config = Config::from_toml_str("[indexer]\n")?;
    assert_eq!(config.indexer.base_url, "https://api.nzbgeek.info");
    let config = Config::from_toml_str("[indexer]\nbase_url = \"http://127.0.0.1:8765\"\n")?;
    assert_eq!(config.indexer.base_url, "http://127.0.0.1:8765");
    Ok(())
}

#[test]
fn an_unknown_key_inside_the_config_indexer_table_is_an_error() -> TestResult {
    Config::from_toml_str("[indexer]\nbase_url = \"https://x.example\"\n")?;
    let err = Config::from_toml_str("[indexer]\napi_key = \"x\"\n")
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(err.contains("api_key"), "{err}");
    Ok(())
}

#[test]
fn a_malformed_indexer_base_url_is_invalid_naming_the_key() {
    for bad in ["", "not a url", "ftp://x"] {
        let err = Config::from_toml_str(&format!("[indexer]\nbase_url = \"{bad}\"\n")).err();
        assert!(
            matches!(&err, Some(usenaut_core::error::Error::Invalid { key, .. })
                if key == "indexer.base_url"),
            "{bad:?}: {err:?}"
        );
    }
}
