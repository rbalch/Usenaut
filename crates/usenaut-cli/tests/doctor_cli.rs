//! Acceptance tests for G-09: `usenaut doctor`, driving `run` in-process.

use std::error::Error;
use std::os::unix::fs::PermissionsExt;

type TestResult = Result<(), Box<dyn Error>>;

struct Outcome {
    code: i32,
    out: String,
    err: String,
}

fn closed_port() -> Result<u16, Box<dyn Error>> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(l.local_addr()?.port())
}

/// Run `usenaut doctor` against a temp setup. `secrets_mode` writes a secrets file with
/// that mode; `env_creds` sets the credential env vars.
fn doctor(
    args: &[&str],
    secrets_mode: Option<u32>,
    env_creds: bool,
    make_dirs: bool,
) -> Result<Outcome, Box<dyn Error>> {
    doctor_keyed(args, secrets_mode, env_creds, make_dirs, None)
}

const INDEXER_KEY: &str = "indexer-key-SENTINEL";

/// As `doctor`, also setting `USENAUT_INDEXER_API_KEY` to `indexer_key`.
fn doctor_keyed(
    args: &[&str],
    secrets_mode: Option<u32>,
    env_creds: bool,
    make_dirs: bool,
    indexer_key: Option<&str>,
) -> Result<Outcome, Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let cfg = root.path().join("cfg/usenaut");
    std::fs::create_dir_all(&cfg)?;
    let dl = root.path().join("dl");
    if make_dirs {
        for d in ["tv", "movies", "music"] {
            std::fs::create_dir_all(dl.join(d))?;
        }
    }
    let port = closed_port()?;
    std::fs::write(
        cfg.join("config.toml"),
        format!(
            "[easynews]\nbase_url = \"http://127.0.0.1:{port}\"\n[llm]\nbase_url = \"http://127.0.0.1:{port}/v1\"\n\
             [indexer]\nbase_url = \"http://127.0.0.1:{port}\"\n\
             [downloads]\ntv = \"{0}/tv\"\nmovies = \"{0}/movies\"\nmusic = \"{0}/music\"\n",
            dl.display()
        ),
    )?;
    if let Some(mode) = secrets_mode {
        let p = cfg.join("secrets.toml");
        std::fs::write(&p, "[easynews]\nusername=\"u\"\npassword=\"p\"\n")?;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode))?;
    }
    let xdg = root.path().join("cfg").to_string_lossy().into_owned();
    let indexer_key = indexer_key.map(str::to_owned);
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "USENAUT_INDEXER_API_KEY" => indexer_key.clone(),
        "USENAUT_EASYNEWS_USER" if env_creds => Some("tryit".to_owned()),
        "USENAUT_EASYNEWS_PASS" if env_creds => Some("tryit".to_owned()),
        _ => None,
    };
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run(&args, &env, &mut out, &mut err);
    Ok(Outcome {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
    })
}

#[test]
fn a_healthy_setup_exits_0_with_one_line_per_check() -> TestResult {
    let o = doctor(&["doctor"], None, true, true)?;
    assert_eq!(o.code, 0, "out: {}\nerr: {}", o.out, o.err);
    assert!(!o.out.contains("FAIL"), "{}", o.out);
    let line = |name: &str| o.out.lines().find(|l| l.contains(name));
    assert!(
        line("secrets").is_some_and(|l| l.starts_with("ok")),
        "{}",
        o.out
    );
    assert!(
        line("config").is_some_and(|l| l.starts_with("ok")),
        "{}",
        o.out
    );
    assert!(
        line("tmdb key").is_some_and(|l| l.starts_with("warn")),
        "{}",
        o.out
    );
    assert!(
        !o.out.contains("easynews"),
        "offline run must not check easynews: {}",
        o.out
    );
    Ok(())
}

#[test]
fn a_0644_secrets_file_exits_1_and_prints_fail_with_the_hint_indented() -> TestResult {
    let o = doctor(&["doctor"], Some(0o644), false, true)?;
    assert_eq!(o.code, 1, "out: {}", o.out);
    let lines: Vec<&str> = o.out.lines().collect();
    let i = lines
        .iter()
        .position(|l| l.starts_with("FAIL") && l.contains("secrets"))
        .ok_or_else(|| format!("no FAIL secrets line: {}", o.out))?;
    assert!(lines[i].contains("0644"), "{}", lines[i]);
    assert!(lines[i + 1].starts_with("    "), "{:?}", lines[i + 1]);
    assert!(lines[i + 1].contains("chmod 600"), "{:?}", lines[i + 1]);
    assert!(lines[i + 1].contains("secrets.toml"), "{:?}", lines[i + 1]);
    Ok(())
}

#[test]
fn a_missing_download_dir_exits_1() -> TestResult {
    let o = doctor(&["doctor"], None, true, false)?;
    assert_eq!(o.code, 1, "{}", o.out);
    assert!(o.out.contains("FAIL"), "{}", o.out);
    assert!(o.out.contains("mkdir -p"), "{}", o.out);
    Ok(())
}

#[test]
fn live_with_nothing_listening_fails_easynews_and_warns_llm() -> TestResult {
    let o = doctor(&["doctor", "--live"], None, true, true)?;
    assert_eq!(o.code, 1, "{}", o.out);
    let line = |name: &str| o.out.lines().find(|l| l.contains(name));
    assert!(
        line("easynews").is_some_and(|l| l.starts_with("FAIL")),
        "{}",
        o.out
    );
    assert!(
        line("llm").is_some_and(|l| l.starts_with("warn") && l.contains("unreachable")),
        "{}",
        o.out
    );
    assert!(!o.out.contains("127.0.0.1"), "{}", o.out);
    Ok(())
}

#[test]
fn offline_the_nzbgeek_line_is_configured_with_a_key_and_a_warning_without() -> TestResult {
    let o = doctor_keyed(&["doctor"], None, true, true, Some(INDEXER_KEY))?;
    assert_eq!(o.code, 0, "{}", o.out);
    let line = o.out.lines().find(|l| l.contains("nzbgeek"));
    assert!(
        line.is_some_and(|l| l.starts_with("ok")
            && l.ends_with("configured")
            && !l.contains("not configured")),
        "{}",
        o.out
    );
    assert!(!o.out.contains(INDEXER_KEY), "{}", o.out);

    let o = doctor(&["doctor"], None, true, true)?;
    assert_eq!(o.code, 0, "a missing key is not a failure: {}", o.out);
    let line = o.out.lines().find(|l| l.contains("nzbgeek"));
    assert!(
        line.is_some_and(|l| l.starts_with("warn") && l.contains("not configured")),
        "{}",
        o.out
    );
    Ok(())
}

#[test]
fn live_with_a_key_and_nothing_listening_fails_nzbgeek_without_leaking() -> TestResult {
    let o = doctor_keyed(&["doctor", "--live"], None, true, true, Some(INDEXER_KEY))?;
    assert_eq!(o.code, 1, "{}", o.out);
    let line = o.out.lines().find(|l| l.contains("nzbgeek"));
    assert!(line.is_some_and(|l| l.starts_with("FAIL")), "{}", o.out);
    assert!(!o.out.contains(INDEXER_KEY), "{}", o.out);
    assert!(!o.out.contains("apikey"), "{}", o.out);
    assert!(!o.out.contains("127.0.0.1"), "{}", o.out);
    Ok(())
}
