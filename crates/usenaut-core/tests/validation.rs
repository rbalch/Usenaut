//! Tests for load-time validation, strict secrets, embedded prefs defaults and error
//! redaction (T-01 fix round 1). Same rules as `config.rs`: temp dirs, injected env.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use usenaut_core::config::Config;
use usenaut_core::prefs::VideoPrefs;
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
    format!("[easynews]\nusername = \"fake-user\"\npassword = \"{FAKE_PASS}\"\n")
}

#[test]
fn embedded_example_parses_and_is_what_a_missing_file_yields() -> TestResult {
    let defaults = VideoPrefs::defaults()?;
    assert_eq!(defaults, VideoPrefs::from_toml_str("")?);

    let example = include_str!("../../../docs/examples/prefs/video.toml");
    assert_eq!(defaults, VideoPrefs::from_toml_str(example)?);

    let tmp = tempfile::tempdir()?;
    assert_eq!(VideoPrefs::load(tmp.path())?, defaults);
    Ok(())
}

#[test]
fn partial_size_bands_merge_per_tier_over_the_defaults() -> TestResult {
    let defaults = VideoPrefs::defaults()?;
    let user = "[size_bands.remux]\nmin_gb_per_hour = 20.0\n\n[size_bands.uhd-extra]\nmin_gb_per_hour = 1.0\nmax_gb_per_hour = 2.0\n";
    let prefs = VideoPrefs::from_toml_str(user)?;

    let remux = prefs.size_bands.get("remux").ok_or("remux missing")?;
    let default_remux = defaults.size_bands.get("remux").ok_or("remux missing")?;
    assert_eq!(remux.min_gb_per_hour, 20.0);
    assert_eq!(remux.max_gb_per_hour, default_remux.max_gb_per_hour);
    for tier in ["bluray", "web-dl", "webrip", "hdtv"] {
        assert_eq!(prefs.size_bands.get(tier), defaults.size_bands.get(tier));
    }
    assert!(prefs.size_bands.contains_key("uhd-extra"));
    Ok(())
}

#[test]
fn bandwidth_limit_is_typed_and_validated() -> TestResult {
    let config = Config::from_toml_str("[downloads]\nbandwidth_limit = \"20MB/s\"\n")?;
    assert_eq!(
        config.downloads.bandwidth_limit_bytes_per_sec()?,
        Some(20_000_000)
    );
    let config = Config::from_toml_str("[downloads]\nbandwidth_limit = \"512 KiB/s\"\n")?;
    assert_eq!(
        config.downloads.bandwidth_limit_bytes_per_sec()?,
        Some(524_288)
    );
    assert_eq!(
        Config::from_toml_str("")?
            .downloads
            .bandwidth_limit_bytes_per_sec()?,
        None
    );

    for bad in ["", "fast", "20", "0MB/s", "MB/s", "-5MB/s"] {
        let err = Config::from_toml_str(&format!("[downloads]\nbandwidth_limit = \"{bad}\"\n"))
            .err()
            .ok_or_else(|| format!("{bad:?} should be rejected"))?;
        assert!(
            err.to_string().contains("bandwidth_limit"),
            "{bad:?}: {err}"
        );
    }
    Ok(())
}

#[test]
fn zero_segments_or_concurrent_files_are_rejected() -> TestResult {
    for key in ["segments", "concurrent_files"] {
        let err = Config::from_toml_str(&format!("[downloads]\n{key} = 0\n"))
            .err()
            .ok_or("expected rejection")?;
        assert!(err.to_string().contains(key), "{err}");
    }
    Ok(())
}

#[test]
fn unknown_secrets_key_is_an_error_without_leaking_values() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let body = format!("[easynews]\nusername = \"u\"\npassword = \"{FAKE_PASS}\"\nextra = 1\n");
    write(&tmp.path().join("secrets.toml"), &body, 0o600)?;
    let err = Secrets::load(tmp.path(), &env_of(&[]))
        .err()
        .ok_or("expected an error")?;
    let msg = format!("{err} / {err:?}");
    assert!(msg.contains("secrets.toml"), "{msg}");
    assert!(!msg.contains(FAKE_PASS), "{msg}");
    Ok(())
}

#[test]
fn empty_secret_values_count_as_missing() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        &tmp.path().join("secrets.toml"),
        "[easynews]\nusername = \"u\"\npassword = \"\"\n",
        0o600,
    )?;
    let err = Secrets::load(tmp.path(), &env_of(&[]))
        .err()
        .ok_or("empty password must be missing")?;
    assert!(err.to_string().contains("password"), "{err}");

    // An empty tmdb key is simply absent.
    write(
        &tmp.path().join("secrets.toml"),
        "[easynews]\nusername = \"u\"\npassword = \"p\"\n[tmdb]\napi_key = \"\"\n",
        0o600,
    )?;
    assert!(
        Secrets::load(tmp.path(), &env_of(&[]))?
            .tmdb_api_key
            .is_none()
    );
    Ok(())
}

#[test]
fn empty_env_vars_count_as_unset() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(&tmp.path().join("secrets.toml"), &secrets_body(), 0o600)?;
    let env = env_of(&[("USENAUT_EASYNEWS_USER", ""), ("USENAUT_EASYNEWS_PASS", "")]);
    let secrets = Secrets::load(tmp.path(), &env)?;
    assert_eq!(secrets.easynews.username, "fake-user");

    let empty_dir = tempfile::tempdir()?;
    assert!(Secrets::load(empty_dir.path(), &env).is_err());
    Ok(())
}

#[test]
fn type_errors_name_the_key_but_do_not_echo_the_value() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write(
        &tmp.path().join("config.toml"),
        "[llm]\nmax_tokens = \"sekrit-value\"\n",
        0o644,
    )?;
    let err = Config::load(tmp.path())
        .err()
        .ok_or("expected a type error")?;
    let msg = err.to_string();
    assert!(msg.contains("max_tokens"), "{msg}");
    assert!(msg.contains("config.toml"), "{msg}");
    assert!(msg.contains("line 2"), "{msg}");
    assert!(!msg.contains("sekrit-value"), "{msg}");

    write(
        &tmp.path().join("prefs/video.toml"),
        "[weights]\nresolution = \"sekrit-value\"\n",
        0o644,
    )?;
    let err = VideoPrefs::load(tmp.path())
        .err()
        .ok_or("expected a type error")?;
    let msg = err.to_string();
    assert!(msg.contains("resolution"), "{msg}");
    assert!(!msg.contains("sekrit-value"), "{msg}");
    Ok(())
}

#[test]
fn unreadable_secrets_file_is_an_io_error_naming_the_path() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("secrets.toml");
    write(&path, &secrets_body(), 0o000)?;
    let err = Secrets::load(tmp.path(), &env_of(&[]))
        .err()
        .ok_or("expected an error")?;
    let msg = err.to_string();
    assert!(msg.contains(path.to_str().ok_or("utf8")?), "{msg}");
    assert!(!msg.contains("not found"), "{msg}");
    Ok(())
}

#[test]
fn semantic_validation_names_the_key() -> TestResult {
    let cases = [
        ("[llm]\nbase_url = \"\"\n", "base_url"),
        (
            "[behaviour]\nclear_winner_margin = -1.0\n",
            "clear_winner_margin",
        ),
    ];
    for (body, key) in cases {
        let err = Config::from_toml_str(body)
            .err()
            .ok_or_else(|| format!("{key} should be rejected"))?;
        assert!(err.to_string().contains(key), "{err}");
    }

    let err = VideoPrefs::from_toml_str(
        "[size_bands.remux]\nmin_gb_per_hour = 50.0\nmax_gb_per_hour = 10.0\n",
    )
    .err()
    .ok_or("min > max should be rejected")?;
    assert!(err.to_string().contains("size_bands.remux"), "{err}");
    Ok(())
}

#[test]
fn unknown_keys_in_nested_tables_are_errors() -> TestResult {
    let err = Config::from_toml_str("[downloads.templates]\nmovies = \"x\"\n")
        .err()
        .ok_or("expected an error")?;
    assert!(err.to_string().contains("movies"), "{err}");

    for (body, key) in [
        ("[hdr]\ndolby = 1\n", "dolby"),
        ("[weights]\nbitrate = 1\n", "bitrate"),
    ] {
        let err = VideoPrefs::from_toml_str(body)
            .err()
            .ok_or("expected an error")?;
        assert!(err.to_string().contains(key), "{err}");
    }
    Ok(())
}

#[test]
fn a_directly_built_config_with_a_bad_bandwidth_limit_fails_closed() -> TestResult {
    let mut config = Config::default();
    assert_eq!(config.downloads.bandwidth_limit_bytes_per_sec()?, None);
    config.downloads.bandwidth_limit = Some("fast".to_owned());
    let err = config
        .downloads
        .bandwidth_limit_bytes_per_sec()
        .err()
        .ok_or("a malformed limit must not read as unlimited")?;
    assert!(
        err.to_string().contains("downloads.bandwidth_limit"),
        "{err}"
    );
    Ok(())
}

#[test]
fn the_release_bonus_keys_have_shipped_defaults_can_be_set_and_reject_unknown_keys() -> TestResult {
    let defaults = VideoPrefs::defaults()?;
    assert!(defaults.releases.proper_bonus > 0);
    assert!(defaults.releases.repack_bonus > 0);
    let set = VideoPrefs::from_toml_str("[releases]\nproper_bonus = 7\n")?;
    assert_eq!(set.releases.proper_bonus, 7);
    assert_eq!(set.releases.repack_bonus, defaults.releases.repack_bonus);
    let err = VideoPrefs::from_toml_str("[releases]\nproper_bonuss = 7\n")
        .err()
        .ok_or("a misspelt key should be rejected")?;
    assert!(err.to_string().contains("proper_bonuss"), "{err}");
    Ok(())
}

#[test]
fn a_bad_bar_in_the_prefs_names_the_key() -> TestResult {
    for (text, key) in [
        ("[bar]\nmovies = \"4k\"\n", "bar.movies"),
        ("[bar]\ntv = \"480p\"\n", "bar.tv"),
    ] {
        let err = VideoPrefs::from_toml_str(text)
            .err()
            .ok_or("a bad bar should be rejected")?;
        assert!(err.to_string().contains(key), "{key}: {err}");
    }
    let ok = VideoPrefs::from_toml_str("[bar]\nmovies = \"2160p\"\ntv = \"720p\"\n")?;
    assert_eq!(ok.bar.movies.to_string(), "2160p");
    assert_eq!(ok.bar.tv.to_string(), "720p");
    Ok(())
}
