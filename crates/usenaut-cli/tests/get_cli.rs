//! Acceptance tests for G-04, `usenaut get`: `run_with_input` in-process against wiremock
//! standing in for Easynews (search, the first-hop redirect, and the farm). The fixture rows'
//! `rawSize` is divided by 1000 so a body can be served, which moves rows across the size
//! bands: these tests check what `get` does, not which row the ranking puts first.

mod support;

use std::collections::HashMap;
use std::error::Error;
use std::io::Cursor;
use std::path::PathBuf;

use usenaut_core::history::{DownloadRecord, History, MediaKind};
use wiremock::matchers::{method, path, path_regex, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;

const PASS: &str = "pw-SENTINEL";
const USER: &str = "user-SENTINEL";
const SIG: &str = "SIGSENTINEL-farm";
const SCALE: u64 = 1000;
const PROMPT_TAIL: &str = ", x N to explain, m for more, s to skip: ";

#[derive(Clone, Copy, PartialEq)]
enum Farm {
    Serves,
    Refuses,
}

/// What a run's `[llm]` is.
#[derive(Clone)]
enum Llm {
    /// Not what the test is about: `--no-llm` is added, so nothing asks one.
    Off,
    /// `[llm] base_url` names a port nothing listens on.
    Closed,
    /// A canned LLM on the mock server: the answers to a `request` and an `advice` call
    /// (`None` answers 500).
    Serves {
        request: Option<serde_json::Value>,
        advice: Option<serde_json::Value>,
    },
}

struct Outcome {
    code: i32,
    out: String,
    err: String,
    movies: PathBuf,
    /// Requests that reached the first-hop `/dl/` path.
    dl_requests: usize,
    /// Requests that reached the LLM's `/v1/chat/completions`.
    llm_requests: usize,
    /// Where the history database lives (it may not exist).
    db: PathBuf,
    _tmp: tempfile::TempDir,
}

/// What a run is set up with besides its arguments and input.
struct Setup<'a> {
    extra: &'a str,
    farm: Farm,
    home: Option<&'a str>,
    /// The host in `easynews.base_url`; the mock server itself listens on 127.0.0.1.
    base_host: &'a str,
    output_is_tty: bool,
    seed: Seed,
    llm: Llm,
    /// A TMDB stand-in is served and a key is set: it knows `dune part two` and nothing else.
    tmdb: bool,
    /// When set, the fixture keeps its real sizes and its Kebab group is renamed to this.
    kebab_as: Option<&'a str>,
    /// `prefs/video.toml`, when the run needs one.
    prefs: Option<&'a str>,
}

/// Prefs under which the scaled fixture's rows meet the quality bar: no band has a minimum, so
/// a row 1000 times too small still counts as the size its resolution says.
const NO_SIZE_MINIMUMS: &str = "[size_bands.remux]\nmin_gb_per_hour = 0.0\nmax_gb_per_hour = 40.0\n\
    [size_bands.bluray]\nmin_gb_per_hour = 0.0\nmax_gb_per_hour = 15.0\n\
    [size_bands.web-dl]\nmin_gb_per_hour = 0.0\nmax_gb_per_hour = 10.0\n\
    [size_bands.webrip]\nmin_gb_per_hour = 0.0\nmax_gb_per_hour = 8.0\n\
    [size_bands.hdtv]\nmin_gb_per_hour = 0.0\nmax_gb_per_hour = 6.0\n";

impl Outcome {
    /// Every file under the movies directory, relative to it.
    fn files(&self) -> Vec<String> {
        fn walk(dir: &std::path::Path, base: &std::path::Path, into: &mut Vec<String>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, base, into);
                } else if let Ok(rel) = p.strip_prefix(base) {
                    into.push(rel.to_string_lossy().into_owned());
                }
            }
        }
        let mut v = Vec::new();
        walk(&self.movies, &self.movies, &mut v);
        v.sort();
        v
    }

    fn saved_line(&self) -> Option<&str> {
        self.out.lines().rev().find(|l| l.starts_with("saved "))
    }
}

fn scaled_fixture(uri: &str) -> Result<(String, HashMap<String, u64>), Box<dyn Error>> {
    fixture_with(uri, SCALE, None)
}

fn fixture_with(
    uri: &str,
    scale: u64,
    kebab_as: Option<&str>,
) -> Result<(String, HashMap<String, u64>), Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures/movie-dune-part-two.json");
    let mut text = std::fs::read_to_string(p)?;
    if let Some(name) = kebab_as {
        text = text.replace("-Kebab", name);
    }
    let mut json: serde_json::Value = serde_json::from_str(&text)?;
    json["downURL"] = format!("{uri}/dl").into();
    let mut sizes = HashMap::new();
    for row in json["data"].as_array_mut().ok_or("no rows")? {
        let size = row["rawSize"].as_u64().ok_or("no size")? / scale;
        row["rawSize"] = size.into();
        sizes.insert(row["hash"].as_str().ok_or("no hash")?.to_owned(), size);
    }
    Ok((json.to_string(), sizes))
}

fn tmdb_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../usenaut-core/tests/fixtures/tmdb")
        .join(name)
}

fn body(n: u64) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

fn auth_present(r: &Request) -> bool {
    r.headers.contains_key("authorization")
}

fn go(
    extra_config: &str,
    farm: Farm,
    args: &[&str],
    input: &str,
    tty: bool,
) -> Result<Outcome, Box<dyn Error>> {
    go_with_home(
        extra_config,
        farm,
        args,
        input,
        tty,
        Some("/nonexistent-home"),
    )
}

fn go_with_home(
    extra_config: &str,
    farm: Farm,
    args: &[&str],
    input: &str,
    tty: bool,
    home: Option<&str>,
) -> Result<Outcome, Box<dyn Error>> {
    let setup = Setup {
        extra: extra_config,
        farm,
        home,
        base_host: "127.0.0.1",
        output_is_tty: false,
        seed: Seed::None,
        llm: Llm::Off,
        tmdb: false,
        kebab_as: None,
        prefs: None,
    };
    run_setup(&setup, args, input, tty)
}

fn run_setup(
    setup: &Setup<'_>,
    args: &[&str],
    input: &str,
    tty: bool,
) -> Result<Outcome, Box<dyn Error>> {
    let (extra_config, farm) = (setup.extra, setup.farm);
    let home = setup.home.map(str::to_owned);
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(MockServer::start());
    let uri = server.uri();
    let (page, sizes) = fixture_with(
        &uri,
        if setup.kebab_as.is_some() { 1 } else { SCALE },
        setup.kebab_as,
    )?;
    let farm_base = uri.clone();
    let (tmdb_search, tmdb_movie) = if setup.tmdb {
        (
            std::fs::read_to_string(tmdb_fixture("search-dune-part-two.json"))?,
            std::fs::read_to_string(tmdb_fixture("movie-693134.json"))?,
        )
    } else {
        (String::new(), String::new())
    };
    rt.block_on(async {
        Mock::given(method("GET"))
            .and(path("/2.0/search/solr-search/advanced"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html"))
            .mount(&server)
            .await;
        if let Llm::Serves { request, advice } = setup.llm.clone() {
            Mock::given(method("POST"))
                .and(path("/v1/chat/completions"))
                .respond_with(move |r: &Request| {
                    let sent: serde_json::Value =
                        serde_json::from_slice(&r.body).unwrap_or_default();
                    let canned = match sent["response_format"]["json_schema"]["name"].as_str() {
                        Some("request") => request.clone(),
                        Some("advice") => advice.clone(),
                        Some("did_you_mean") => Some(serde_json::json!({"titles": ["dune part two"]})),
                        // A bare name in the results (the avi) makes the ladder ask to read it.
                        Some("name_rescue") => Some(serde_json::json!({"names": []})),
                        Some("next_move") => Some(serde_json::json!({"move":"stop","reason":"fixture ends here","question":"","options":[]})),
                        _ => None,
                    };
                    match canned {
                        Some(content) => ResponseTemplate::new(200).set_body_json(
                            serde_json::json!({"choices": [{"finish_reason": "stop",
                                "message": {"role": "assistant", "content": content.to_string()}}]}),
                        ),
                        None => ResponseTemplate::new(500),
                    }
                })
                .mount(&server)
                .await;
        }
        if setup.tmdb {
            Mock::given(method("GET"))
                .and(path("/3/search/movie"))
                .and(query_param("query", "dune part two"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(tmdb_search, "application/json"))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/3/search/movie"))
                .respond_with(ResponseTemplate::new(200).set_body_json(
                    serde_json::json!({"page": 1, "results": [], "total_results": 0}),
                ))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/3/movie/693134"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(tmdb_movie, "application/json"))
                .mount(&server)
                .await;
        }
        // First hop: needs Basic auth, answers 302 to the "farm" path.
        Mock::given(method("GET"))
            .and(path_regex("^/dl/"))
            .respond_with(move |r: &Request| {
                if !auth_present(r) {
                    return ResponseTemplate::new(401);
                }
                let rest = r.url.path().trim_start_matches("/dl");
                ResponseTemplate::new(302).insert_header(
                    "Location",
                    format!("{farm_base}/farm{rest}?sig={SIG}").as_str(),
                )
            })
            .mount(&server)
            .await;
        // The farm: no auth wanted, and an Authorization header is a leak.
        Mock::given(method("GET"))
            .and(path_regex("^/farm/"))
            .respond_with(move |r: &Request| {
                if auth_present(r) || farm == Farm::Refuses {
                    return ResponseTemplate::new(401);
                }
                let size = r
                    .url
                    .path_segments()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.split('.').next())
                    .find_map(|h| sizes.get(h))
                    .copied();
                match size {
                    Some(n) => ResponseTemplate::new(200).set_body_bytes(body(n)),
                    None => ResponseTemplate::new(404),
                }
            })
            .mount(&server)
            .await;
    });

    rt.block_on(async {
        Mock::given(method("GET"))
            .and(path("/search/shows"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&server)
            .await;
    });
    let llm_url = match &setup.llm {
        Llm::Serves { .. } => format!("{uri}/v1"),
        Llm::Off | Llm::Closed => {
            let closed = std::net::TcpListener::bind("127.0.0.1:0")?;
            format!("http://127.0.0.1:{}/v1", closed.local_addr()?.port())
        }
    };
    let cfg = tempfile::tempdir()?;
    let movies = cfg.path().join("movies");
    std::fs::create_dir_all(cfg.path().join("usenaut"))?;
    std::fs::write(
        cfg.path().join("usenaut/config.toml"),
        format!(
            "[easynews]\nbase_url = \"{}\"\n[llm]\nbase_url = \"{llm_url}\"\n[downloads]\n{}{}{extra_config}",
            uri.replace("127.0.0.1", setup.base_host),
            // Likewise `tv`: a `~` default would need HOME for every run.
            if extra_config.starts_with("tv") {
                String::new()
            } else {
                format!("tv = \"{}/tv\"\n", cfg.path().display())
            },
            // An `extra_config` that sets `movies` itself replaces the temp directory.
            if extra_config.starts_with("movies") {
                String::new()
            } else {
                format!("movies = \"{}\"\n", movies.display())
            }
        ) + &if setup.tmdb {
            format!("\n[metadata]\ntvmaze_base_url = \"{uri}\"\ntmdb_base_url = \"{uri}/3\"\n")
        } else {
            format!("\n[metadata]\ntvmaze_base_url = \"{uri}\"\n")
        },
    )?;
    if let Some(prefs) = setup.prefs {
        std::fs::create_dir_all(cfg.path().join("usenaut/prefs"))?;
        std::fs::write(cfg.path().join("usenaut/prefs/video.toml"), prefs)?;
    }
    let xdg = cfg.path().to_string_lossy().into_owned();
    let data_home = cfg.path().join("data");
    let db = data_home.join("usenaut/history.sqlite");
    let data_home = seed_history(setup.seed, cfg.path(), &data_home, &movies)?;
    let tmdb = setup.tmdb;
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "XDG_DATA_HOME" => Some(data_home.clone()),
        "HOME" => home.clone(),
        "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
        "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
        "USENAUT_TMDB_API_KEY" if tmdb => Some("tmdb-key-SENTINEL".to_owned()),
        _ => None,
    };
    let mut args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    if matches!(setup.llm, Llm::Off) {
        args.push("--no-llm".to_owned());
    }
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = Cursor::new(input.as_bytes().to_vec());
    // A test has no terminal to take over, so `screen` is set only for the runs that prove
    // `--plain` and `--pick` beat it.
    let screen = args.iter().any(|a| a == "--plain" || a == "--pick");
    let code = usenaut_cli::run_with_cancel(
        &args,
        &env,
        usenaut_cli::Console {
            input: &mut input,
            terminals: usenaut_cli::Terminals {
                input: tty,
                output: setup.output_is_tty,
                error: false,
                error_columns: || None,
                screen,
            },
            out: &mut out,
            err: &mut err,
        },
        usenaut_core::download::CancelHandle::new(),
    );
    let received = rt.block_on(server.received_requests()).unwrap_or_default();
    let dl_requests = received
        .iter()
        .filter(|r| r.url.path().starts_with("/dl/"))
        .count();
    let llm_requests = received
        .iter()
        .filter(|r| r.url.path().ends_with("/chat/completions"))
        .count();
    drop(server);
    drop(rt);
    // The ladder's step lines are progress, which the tests of this harness are not about.
    let err: String = String::from_utf8(err)?
        .lines()
        .filter(|l| !l.starts_with("step "))
        .map(|l| format!("{l}\n"))
        .collect();
    Ok(Outcome {
        code,
        out: String::from_utf8(out)?,
        err,
        movies,
        dl_requests,
        llm_requests,
        db,
        _tmp: cfg,
    })
}

const CLEAR: &str = "[behaviour]\nclear_winner_margin = 0.0\n";
const UNCLEAR: &str = "[behaviour]\nclear_winner_margin = 1000000.0\n";
const AUTO_CLEAR: &str = "[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 0.0\n";

fn assert_saved_the_movie(o: &Outcome) -> TestResult {
    let line = o
        .saved_line()
        .ok_or_else(|| format!("no saved line in {:?}", o.out))?;
    let rest = line.strip_prefix("saved ").ok_or("prefix")?;
    let (file, tail) = rest.rsplit_once(" (").ok_or("no size in the saved line")?;
    assert!(
        file.ends_with("/movies/Dune Part Two (2024)/Dune Part Two (2024).mkv"),
        "{file}"
    );
    let n: u64 = tail.strip_suffix(" bytes)").ok_or("tail")?.parse()?;
    assert_eq!(std::fs::metadata(file)?.len(), n);
    assert_eq!(std::fs::read(file)?, body(n));
    assert_eq!(
        o.files(),
        vec!["Dune Part Two (2024)/Dune Part Two (2024).mkv".to_owned()]
    );
    Ok(())
}

#[test]
fn without_a_terminal_and_without_pick_it_refuses_and_downloads_nothing() -> TestResult {
    let o = go("", Farm::Serves, &["get", "dune part two"], "", false)?;
    assert_eq!(o.code, 2);
    assert!(
        o.err
            .contains("refusing to choose without a terminal: pass --pick N"),
        "{}",
        o.err
    );
    assert!(o.files().is_empty());
    assert!(
        o.out.contains("Dune"),
        "the shortlist is shown first: {}",
        o.out
    );
    assert!(!o.out.contains("saved"));
    Ok(())
}

#[test]
fn yes_with_ask_and_no_terminal_changes_nothing() -> TestResult {
    let o = go(
        "",
        Farm::Serves,
        &["get", "dune part two", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2);
    assert!(
        o.err.contains("refusing to choose without a terminal"),
        "{}",
        o.err
    );
    assert!(
        o.err.contains("--yes"),
        "a note says --yes was ignored: {}",
        o.err
    );
    assert!(o.files().is_empty());

    // The same with an explicit "ask" and a clear winner.
    let ask = "[behaviour]\non_clear_winner = \"ask\"\nclear_winner_margin = 0.0\n";
    let o = go(
        ask,
        Farm::Serves,
        &["get", "dune part two", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2);
    assert!(o.files().is_empty());
    Ok(())
}

#[test]
fn pick_1_downloads_and_prints_saved_with_the_plex_path_and_size() -> TestResult {
    let o = go(
        "",
        Farm::Serves,
        &["get", "dune part two", "--pick", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_saved_the_movie(&o)?;
    assert!(
        !o.out.contains("Pick 1-"),
        "--pick never prompts: {}",
        o.out
    );
    assert!(o.err.is_empty(), "{}", o.err);
    // Stdout here is not a terminal: one plain final progress line, no in-place redraws.
    assert!(
        !o.out.contains('\r') && !o.out.contains('\x1b'),
        "control characters: {:?}",
        o.out
    );
    assert_eq!(
        o.out.lines().filter(|l| l.contains("(100%)")).count(),
        1,
        "{:?}",
        o.out
    );
    Ok(())
}

#[test]
fn run_delegates_with_empty_non_terminal_input() -> TestResult {
    // Same setup as `go`, through `run`: a refusal, not a hang on stdin.
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(MockServer::start());
    let (page, _) = scaled_fixture(&server.uri())?;
    rt.block_on(
        Mock::given(method("GET"))
            .and(path("/2.0/search/solr-search/advanced"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html"))
            .mount(&server),
    );
    let cfg = tempfile::tempdir()?;
    std::fs::create_dir_all(cfg.path().join("usenaut"))?;
    std::fs::write(
        cfg.path().join("usenaut/config.toml"),
        format!(
            "[easynews]\nbase_url = \"{0}\"\n[metadata]\ntvmaze_base_url = \"{0}\"\n",
            server.uri()
        ),
    )?;
    let xdg = cfg.path().to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "XDG_DATA_HOME" => Some(format!("{xdg}/data")),
        "HOME" => Some("/nonexistent-home".to_owned()),
        "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
        "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
        _ => None,
    };
    let args: Vec<String> = ["get", "dune part two", "--no-llm"]
        .map(str::to_owned)
        .to_vec();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run(&args, &env, &mut out, &mut err);
    let err = String::from_utf8(err)?;
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("refusing to choose without a terminal"),
        "{err}"
    );
    assert!(String::from_utf8(out)?.contains("Dune"));
    drop(server);
    drop(rt);
    Ok(())
}

#[test]
fn yes_with_auto_and_a_clear_winner_downloads_without_asking() -> TestResult {
    // The scaled fixture's rows are a thousandth of the size their resolution says, so they meet
    // no bar unless the prefs have no size minimum (`--yes` never takes a pick below the bar).
    let o = seeded_with(
        AUTO_CLEAR,
        Seed::None,
        Some(NO_SIZE_MINIMUMS),
        &["get", "dune part two", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_saved_the_movie(&o)?;
    Ok(())
}

#[test]
fn auto_without_yes_still_asks() -> TestResult {
    let o = go(
        AUTO_CLEAR,
        Farm::Serves,
        &["get", "dune part two"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2);
    assert!(o.files().is_empty());
    Ok(())
}

#[test]
fn yes_with_auto_but_no_clear_winner_changes_nothing() -> TestResult {
    let cfg = "[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 1000000.0\n";
    let o = go(
        cfg,
        Farm::Serves,
        &["get", "dune part two", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2);
    assert!(o.files().is_empty());
    assert!(o.err.contains("--yes"), "{}", o.err);
    Ok(())
}

#[test]
fn a_download_failure_exits_1_with_one_stderr_line_and_no_secrets() -> TestResult {
    let o = go(
        "",
        Farm::Refuses,
        &["get", "dune part two", "--pick", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 1);
    assert_eq!(o.err.lines().count(), 1, "{}", o.err);
    assert!(
        o.err.contains("login was rejected or has expired"),
        "{}",
        o.err
    );
    for secret in ["SIGSENTINEL", PASS, USER, "/farm/"] {
        assert!(
            !o.err.contains(secret) && !o.out.contains(secret),
            "{secret} leaked"
        );
    }
    assert!(!o.out.contains("saved"));
    assert!(o.files().iter().all(|f| !f.ends_with(".mkv")));
    Ok(())
}

#[test]
fn pick_out_of_range_is_a_usage_error() -> TestResult {
    for n in ["0", "99"] {
        let o = go(
            "",
            Farm::Serves,
            &["get", "dune part two", "--pick", n],
            "",
            false,
        )?;
        assert_eq!(o.code, 2, "--pick {n}");
        assert!(o.err.contains("--pick"), "{}", o.err);
        assert!(o.files().is_empty());
    }
    Ok(())
}

#[test]
fn at_a_terminal_enter_takes_the_preselected_row() -> TestResult {
    let o = go(CLEAR, Farm::Serves, &["get", "dune part two"], "\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(
        o.out.contains('▶'),
        "the preselected row is marked: {}",
        o.out
    );
    let at = o.out.find("Pick 1-").ok_or("no prompt")?;
    let prompt = &o.out[at..];
    let (head, tail) = prompt.split_once(" (Enter = 1)").ok_or("no Enter hint")?;
    assert!(
        head.trim_start_matches("Pick 1-")
            .bytes()
            .all(|b| b.is_ascii_digit()),
        "{head}"
    );
    assert!(tail.starts_with(PROMPT_TAIL), "{tail}");
    assert_saved_the_movie(&o)?;
    Ok(())
}

#[test]
fn at_a_terminal_s_skips_and_so_does_the_end_of_input() -> TestResult {
    for input in ["s\n", ""] {
        let o = go(CLEAR, Farm::Serves, &["get", "dune part two"], input, true)?;
        assert_eq!(o.code, 0, "{input:?}: {}", o.err);
        assert!(o.out.ends_with("skipped\n"), "{input:?}: {}", o.out);
        assert!(o.files().is_empty());
    }
    Ok(())
}

#[test]
fn without_a_preselected_row_enter_alone_asks_again() -> TestResult {
    let o = go(
        UNCLEAR,
        Farm::Serves,
        &["get", "dune part two"],
        "\n1\n",
        true,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(!o.out.contains('▶'));
    assert!(!o.out.contains("(Enter = 1)"), "{}", o.out);
    assert_eq!(o.out.matches("Pick 1-").count(), 2, "{}", o.out);
    assert!(
        o.out.contains(&format!("Pick 1-3{PROMPT_TAIL}")) || o.out.contains(PROMPT_TAIL),
        "{}",
        o.out
    );
    assert_saved_the_movie(&o)?;
    Ok(())
}

#[test]
fn x_n_explains_and_garbage_is_refused_then_the_prompt_returns() -> TestResult {
    let o = go(
        CLEAR,
        Farm::Serves,
        &["get", "dune part two"],
        "x 1\nabc\n1\n",
        true,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("total"), "{}", o.out);
    assert!(o.out.contains("nearest dropped:"), "{}", o.out);
    assert!(o.err.contains("not a choice"), "{}", o.err);
    assert_eq!(o.out.matches("Pick 1-").count(), 3, "{}", o.out);
    assert_saved_the_movie(&o)?;
    Ok(())
}

#[test]
fn m_shows_the_next_page_of_the_shortlist() -> TestResult {
    let cfg = "[behaviour]\nmax_choices = 1\nclear_winner_margin = 0.0\n";
    let o = go(cfg, Farm::Serves, &["get", "dune part two"], "m\n1\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(o.out.matches("Pick 1-1").count(), 2, "{}", o.out);
    assert_eq!(
        o.out.matches('▶').count(),
        1,
        "only the first page preselects: {}",
        o.out
    );
    assert!(o.saved_line().is_some());
    assert_eq!(o.files().len(), 1);
    Ok(())
}

#[test]
fn pick_skips_the_prompt_even_at_a_terminal() -> TestResult {
    let o = go(
        CLEAR,
        Farm::Serves,
        &["get", "dune part two", "--pick", "1"],
        "s\n",
        true,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(!o.out.contains("Pick 1-"));
    assert_saved_the_movie(&o)?;
    Ok(())
}

/// Every fixture row's `<name><ext>` as printed, with its scaled size.
fn printed_sizes() -> Result<Vec<(String, u64)>, Box<dyn Error>> {
    let (page, _) = scaled_fixture("http://unused")?;
    let json: serde_json::Value = serde_json::from_str(&page)?;
    let mut rows = Vec::new();
    for row in json["data"].as_array().ok_or("no rows")? {
        let name = format!(
            "{}{}",
            row["fn"].as_str().ok_or("no name")?,
            row["extension"].as_str().ok_or("no extension")?
        );
        rows.push((name, row["rawSize"].as_u64().ok_or("no size")?));
    }
    Ok(rows)
}

/// The shortlist rows in `out`: (rank, score, printed name, scaled size).
type PrintedRow = (usize, i32, String, u64);

fn printed_rows(out: &str) -> Result<Vec<PrintedRow>, Box<dyn Error>> {
    let known = printed_sizes()?;
    let mut rows = Vec::new();
    // At a real terminal the user's Enter ends the prompt line; the scripted input does not.
    let out = out.replace("s to skip: ", "s to skip: \n");
    for line in out.lines() {
        let mut words = line.split_whitespace();
        let Some(rank) = words.next().and_then(|w| w.parse::<usize>().ok()) else {
            continue;
        };
        let score = words
            .find(|w| *w != "▶")
            .and_then(|w| w.parse::<i32>().ok());
        let found = known
            .iter()
            .filter(|(name, _)| line.contains(name.as_str()))
            .max_by_key(|(name, _)| name.len());
        if let (Some(score), Some((name, size))) = (score, found) {
            rows.push((rank, score, name.clone(), *size));
        }
    }
    Ok(rows)
}

#[test]
fn pick_n_downloads_the_nth_printed_row() -> TestResult {
    for n in 1..=3_usize {
        let o = go(
            "",
            Farm::Serves,
            &["get", "dune part two", "--pick", &n.to_string()],
            "",
            false,
        )?;
        assert_eq!(o.code, 0, "--pick {n}: {}", o.err);
        let rows = printed_rows(&o.out)?;
        assert_eq!(rows.len(), 3, "{}", o.out);
        let (_, _, name, size) = &rows[n - 1];
        let line = o.saved_line().ok_or("no saved line")?;
        let ext = &name[name.rfind('.').ok_or("no extension")?..];
        assert!(
            line.contains(&format!("Dune Part Two (2024){ext} ({size} bytes)")),
            "--pick {n} should fetch {name}: {line}"
        );
    }
    Ok(())
}

#[test]
fn x_n_explains_the_nth_printed_row() -> TestResult {
    let o = go(
        CLEAR,
        Farm::Serves,
        &["get", "dune part two"],
        "x 2\n1\n",
        true,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    let rows = printed_rows(&o.out)?;
    assert!(rows.len() >= 2);
    assert!(
        o.out.contains(&format!("= {} total", rows[1].1)),
        "{}",
        o.out
    );
    for (i, row) in rows.iter().enumerate() {
        if i != 1 {
            assert!(!o.out.contains(&format!("= {} total", row.1)), "{}", o.out);
        }
    }
    Ok(())
}

#[test]
fn typing_a_number_picks_that_printed_row() -> TestResult {
    let o = go(CLEAR, Farm::Serves, &["get", "dune part two"], "2\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    let rows = printed_rows(&o.out)?;
    let line = o.saved_line().ok_or("no saved line")?;
    assert!(line.ends_with(&format!("({} bytes)", rows[1].3)), "{line}");
    Ok(())
}

#[test]
fn m_prints_the_next_row_and_at_the_end_says_there_is_no_more() -> TestResult {
    let one = "[behaviour]\nmax_choices = 1\nclear_winner_margin = 0.0\n";
    let o = go(one, Farm::Serves, &["get", "dune part two"], "m\ns\n", true)?;
    let rows = printed_rows(&o.out)?;
    assert_eq!(rows.len(), 2, "{}", o.out);
    assert_ne!(rows[0].2, rows[1].2);
    assert!(!o.out.contains("no more candidates"), "{}", o.out);

    let all = "[behaviour]\nmax_choices = 3\nclear_winner_margin = 0.0\n";
    let o = go(all, Farm::Serves, &["get", "dune part two"], "m\ns\n", true)?;
    assert_eq!(printed_rows(&o.out)?.len(), 3, "{}", o.out);
    assert!(o.out.contains("no more candidates\n"), "{}", o.out);
    Ok(())
}

#[test]
fn pick_wins_over_yes_so_the_picked_row_is_fetched() -> TestResult {
    let o = go(
        AUTO_CLEAR,
        Farm::Serves,
        &["get", "dune part two", "--yes", "--pick", "2"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    let rows = printed_rows(&o.out)?;
    let line = o.saved_line().ok_or("no saved line")?;
    assert!(line.ends_with(&format!("({} bytes)", rows[1].3)), "{line}");
    assert_eq!(o.files().len(), 1, "only the picked row downloads");
    assert!(!o.err.contains("--yes ignored"), "{}", o.err);
    Ok(())
}

#[test]
fn home_is_needed_only_when_a_directory_starts_with_a_tilde() -> TestResult {
    let pick = ["get", "dune part two", "--pick", "1"];
    let o = go_with_home("", Farm::Serves, &pick, "", false, None)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(o.files().len(), 1);

    let o = go_with_home("movies = \"~/m\"\n", Farm::Serves, &pick, "", false, None)?;
    assert_eq!(o.code, 1);
    assert!(o.err.contains("HOME is not set"), "{}", o.err);
    assert!(o.files().is_empty());

    // The TV directory counts too, whatever kind of request this is: a request the rules
    // read as a movie may still be reclassified, and must not write relative to the cwd.
    let o = go_with_home("tv = \"~/t\"\n", Farm::Serves, &pick, "", false, None)?;
    assert_eq!(o.code, 1);
    assert!(o.err.contains("HOME is not set"), "{}", o.err);
    assert!(o.files().is_empty());
    Ok(())
}

#[test]
fn a_download_url_off_the_configured_host_is_refused_without_a_request() -> TestResult {
    // The search answers with `downURL` on 127.0.0.1, but the configured host is `localhost`.
    let setup = Setup {
        extra: "",
        farm: Farm::Serves,
        home: Some("/nonexistent-home"),
        base_host: "localhost",
        output_is_tty: false,
        seed: Seed::None,
        llm: Llm::Off,
        tmdb: false,
        kebab_as: None,
        prefs: None,
    };
    let o = run_setup(&setup, &["get", "dune part two", "--pick", "1"], "", false)?;
    assert_eq!(o.code, 1, "{}{}", o.out, o.err);
    assert_eq!(o.err.lines().count(), 1, "{}", o.err);
    assert!(
        o.err.contains(
            "refusing to send the Easynews login: the download URL is not on the configured \
             Easynews host and scheme"
        ),
        "{}",
        o.err
    );
    assert_eq!(o.dl_requests, 0, "the login must not reach /dl");
    assert!(o.files().is_empty());
    assert!(!o.err.contains("SIGSENTINEL") && !o.err.contains("127.0.0.1"));
    Ok(())
}

#[test]
fn on_a_terminal_the_progress_line_is_redrawn_in_place() -> TestResult {
    let setup = Setup {
        extra: "",
        farm: Farm::Serves,
        home: Some("/nonexistent-home"),
        base_host: "127.0.0.1",
        output_is_tty: true,
        seed: Seed::None,
        llm: Llm::Off,
        tmdb: false,
        kebab_as: None,
        prefs: None,
    };
    let o = run_setup(&setup, &["get", "dune part two", "--pick", "1"], "", false)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(
        o.out.contains("\r") && o.out.contains("\x1b[K"),
        "{:?}",
        o.out
    );
    assert!(o.out.contains("(100%)"));
    Ok(())
}

#[test]
fn limit_rate_nonsense_is_a_usage_error_before_anything_is_fetched() -> TestResult {
    let o = go(
        "",
        Farm::Serves,
        &[
            "get",
            "dune part two",
            "--pick",
            "1",
            "--limit-rate",
            "nonsense",
        ],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(o.err.contains("nonsense"), "{:?}", o.err);
    assert_eq!(o.dl_requests, 0);
    assert!(o.files().is_empty());
    Ok(())
}

#[test]
fn a_valid_limit_rate_overrides_the_config_for_one_run() -> TestResult {
    let o = go(
        "bandwidth_limit = \"1KB/s\"\n",
        Farm::Serves,
        &[
            "get",
            "dune part two",
            "--pick",
            "1",
            "--limit-rate",
            "100MB/s",
        ],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_saved_the_movie(&o)
}

mod interrupt {
    //! The cancel flow: `run_with_cancel` in-process against wiremock, the handle cancelled the
    //! way the Ctrl-C handler cancels it. Per-`Range` delays hold the later chunks back.

    use std::io::Cursor;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use usenaut_cli::{Console, Terminals, run_with_cancel};
    use usenaut_core::download::CancelHandle;
    use wiremock::matchers::{method, path, path_regex};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    use super::{PASS, SIG, TestResult, USER, auth_present, body};

    const MIB: u64 = 1024 * 1024;
    const TOTAL: u64 = 20 * MIB;
    const NAME: &str = "Dune Part Two (2024).mkv";

    struct Run {
        code: i32,
        out: String,
        err: String,
    }

    fn one_row_page(uri: &str) -> Result<String, Box<dyn std::error::Error>> {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/specs/easynews-api/fixtures/movie-dune-part-two.json");
        let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p)?)?;
        json["downURL"] = format!("{uri}/dl").into();
        let rows = json["data"].as_array().ok_or("no rows")?;
        let mut row = rows
            .iter()
            .find(|r| {
                r["hash"]
                    .as_str()
                    .is_some_and(|h| h.starts_with("5c77e142"))
            })
            .ok_or("the row is not in the fixture")?
            .clone();
        row["rawSize"] = TOTAL.into();
        // The year names the file; the request does not carry one.
        row["fn"] = "Dune.Part.Two.2024.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab".into();
        json["data"] = serde_json::Value::Array(vec![row]);
        Ok(json.to_string())
    }

    /// Bytes of the sidecar's `done` ranges, 0 while it is absent or unreadable.
    fn done_bytes(state: &std::path::Path) -> u64 {
        std::fs::read_to_string(state)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|j| {
                j["done"].as_array().map(|d| {
                    d.iter()
                        .map(|r| r[1].as_u64().unwrap_or(0) - r[0].as_u64().unwrap_or(0))
                        .sum()
                })
            })
            .unwrap_or(0)
    }

    type Ranges = Arc<Mutex<Vec<(u64, u64)>>>;

    /// Mount search, the first hop and a ranged farm on `server`. While `stall` is set, ranges
    /// at or after 8 MiB are held for 30 s.
    fn mount(
        rt: &tokio::runtime::Runtime,
        server: &MockServer,
        stall: &Arc<AtomicBool>,
        ranged_bytes: &Arc<AtomicU64>,
        ranges: &Ranges,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let uri = server.uri();
        let page = one_row_page(&uri)?;
        let base = uri.clone();
        rt.block_on(async {
            Mock::given(method("GET"))
                .and(path("/2.0/search/solr-search/advanced"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html"))
                .mount(server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex("^/dl/"))
                .respond_with(move |r: &Request| {
                    if !auth_present(r) {
                        return ResponseTemplate::new(401);
                    }
                    let rest = r.url.path().trim_start_matches("/dl");
                    ResponseTemplate::new(302)
                        .insert_header("Location", format!("{base}/farm{rest}?sig={SIG}").as_str())
                })
                .mount(server)
                .await;
            let (stall, counted, seen) = (stall.clone(), ranged_bytes.clone(), ranges.clone());
            Mock::given(method("GET"))
                .and(path_regex("^/farm/"))
                .respond_with(move |r: &Request| {
                    let range = r
                        .headers
                        .get("range")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.strip_prefix("bytes="))
                        .and_then(|v| v.split_once('-'))
                        .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)));
                    let Some((a, b)) = range else {
                        return ResponseTemplate::new(200).set_body_bytes(body(TOTAL));
                    };
                    let b = b.min(TOTAL - 1);
                    counted.fetch_add(b - a + 1, Ordering::SeqCst);
                    seen.lock().unwrap_or_else(|e| e.into_inner()).push((a, b));
                    let held = stall.load(Ordering::SeqCst) && a >= 8 * MIB;
                    ResponseTemplate::new(206)
                        .insert_header("Content-Range", format!("bytes {a}-{b}/{TOTAL}").as_str())
                        .set_body_bytes(body(TOTAL)[a as usize..=b as usize].to_vec())
                        .set_delay(if held {
                            Duration::from_secs(30)
                        } else {
                            Duration::ZERO
                        })
                })
                .mount(server)
                .await;
        });
        Ok(())
    }

    /// A config directory whose `[easynews]` points at `uri`; returns it with the movies dir.
    fn config_for(
        uri: &str,
    ) -> Result<(tempfile::TempDir, std::path::PathBuf), Box<dyn std::error::Error>> {
        let cfg = tempfile::tempdir()?;
        let movies = cfg.path().join("movies");
        std::fs::create_dir_all(cfg.path().join("usenaut"))?;
        std::fs::write(
            cfg.path().join("usenaut/config.toml"),
            format!(
                "[easynews]\nbase_url = \"{uri}\"\n[metadata]\ntvmaze_base_url = \"{uri}\"\n[downloads]\nmovies = \"{}\"\n",
                movies.display()
            ),
        )?;
        Ok((cfg, movies))
    }

    /// One `usenaut get` of the Dune row, in-process, cancellable through `cancel`.
    fn get(xdg: &str, cancel: CancelHandle) -> Run {
        let env = |k: &str| match k {
            "XDG_CONFIG_HOME" => Some(xdg.to_owned()),
            "XDG_DATA_HOME" => Some(format!("{xdg}/data")),
            "HOME" => Some("/nonexistent-home".to_owned()),
            "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
            "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
            _ => None,
        };
        let args: Vec<String> = ["get", "dune part two", "--pick", "1", "--no-llm"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut input = Cursor::new(Vec::new());
        let code = run_with_cancel(
            &args,
            &env,
            Console {
                input: &mut input,
                terminals: Terminals {
                    input: false,
                    output: false,
                    error: false,
                    error_columns: || None,
                    screen: false,
                },
                out: &mut out,
                err: &mut err,
            },
            cancel,
        );
        Run {
            code,
            out: String::from_utf8_lossy(&out).into_owned(),
            err: String::from_utf8_lossy(&err).into_owned(),
        }
    }

    #[test]
    fn production_chunk_size_is_8_mib_so_a_20_mib_file_takes_three_range_requests() -> TestResult {
        let rt = tokio::runtime::Runtime::new()?;
        let server = rt.block_on(MockServer::start());
        let ranges = Ranges::default();
        mount(
            &rt,
            &server,
            &Arc::new(AtomicBool::new(false)),
            &Arc::new(AtomicU64::new(0)),
            &ranges,
        )?;
        let (cfg, movies) = config_for(&server.uri())?;
        let xdg = cfg.path().to_string_lossy().into_owned();
        let run = get(&xdg, CancelHandle::new());
        assert_eq!(run.code, 0, "{}{}", run.out, run.err);
        let mut got: Vec<u64> = ranges
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|&(a, b)| b.min(TOTAL - 1) - a + 1)
            .collect();
        got.sort_unstable();
        assert_eq!(got, vec![4 * MIB, 8 * MIB, 8 * MIB]);
        let saved = movies.join("Dune Part Two (2024)").join(NAME);
        assert_eq!(std::fs::read(saved)?, body(TOTAL));
        drop(server);
        Ok(())
    }

    #[test]
    fn a_cancelled_get_exits_130_keeps_its_part_and_a_second_run_resumes_and_saves() -> TestResult {
        let rt = tokio::runtime::Runtime::new()?;
        let server = rt.block_on(MockServer::start());
        let uri = server.uri();
        let stall = Arc::new(AtomicBool::new(true));
        let ranged_bytes = Arc::new(AtomicU64::new(0));
        let ranges = Ranges::default();
        mount(&rt, &server, &stall, &ranged_bytes, &ranges)?;

        let (cfg, movies) = config_for(&uri)?;
        let xdg = cfg.path().to_string_lossy().into_owned();
        let dir = movies.join("Dune Part Two (2024)");
        let state = dir.join(format!("{NAME}.part.state"));

        let go = |cancel: CancelHandle| get(&xdg, cancel);

        // First run: cancelled once the first 8 MiB chunk is on disk.
        let cancel = CancelHandle::new();
        let first = std::thread::scope(|s| -> Result<Run, Box<dyn std::error::Error>> {
            let runner = s.spawn(|| go(cancel.clone()));
            let began = Instant::now();
            while done_bytes(&state) < 8 * MIB {
                if began.elapsed() > Duration::from_secs(20) || runner.is_finished() {
                    cancel.cancel();
                    let run = runner.join().map_err(|_| "the run panicked")?;
                    return Err(format!(
                        "the first chunks never landed (exit {}): {}{}",
                        run.code, run.out, run.err
                    )
                    .into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            cancel.cancel();
            Ok(runner.join().map_err(|_| "the run panicked")?)
        })?;
        assert_eq!(first.code, 130, "{}", first.err);
        assert!(first.err.contains("interrupted at "), "{:?}", first.err);
        assert!(
            first
                .err
                .contains("% — run the same command again to resume"),
            "{:?}",
            first.err
        );
        assert!(!first.err.contains("SIGSENTINEL"), "{:?}", first.err);
        assert!(dir.join(format!("{NAME}.part")).exists());
        assert!(state.exists());
        assert!(!dir.join(NAME).exists());
        let before = ranged_bytes.load(Ordering::SeqCst);

        // Second run, same command, nothing held back.
        stall.store(false, Ordering::SeqCst);
        let second = go(CancelHandle::new());
        assert_eq!(second.code, 0, "{}", second.err);
        let lines: Vec<&str> = second.out.lines().collect();
        let resuming: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("resuming from "))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(resuming.len(), 1, "{:?}", second.out);
        let at = resuming[0];
        assert!(
            lines[at].ends_with('%') && lines[at].len() > "resuming from %".len(),
            "{:?}",
            lines[at]
        );
        assert!(
            lines.get(at + 1).is_some_and(|l| l.contains(" / ")),
            "the progress line follows: {lines:?}"
        );
        assert!(
            lines.last().is_some_and(|l| l.starts_with("saved ")),
            "{lines:?}"
        );
        assert_eq!(std::fs::read(dir.join(NAME))?, body(TOTAL));
        assert!(!state.exists() && !dir.join(format!("{NAME}.part")).exists());
        let resumed_run = ranged_bytes.load(Ordering::SeqCst) - before;
        assert!(resumed_run < TOTAL, "refetched {resumed_run} of {TOTAL}");
        drop(server);
        Ok(())
    }
}

// ---- G-06: history ----

/// What a run finds in its data directory before it starts.
#[derive(Clone, Copy, PartialEq)]
enum Seed {
    /// A fresh data directory: nothing is recorded yet.
    None,
    /// An earlier download of Dune Part Two (2024) is recorded.
    Dune,
    /// `XDG_DATA_HOME` names a regular file, so no directory can be made under it.
    DataHomeIsFile,
    /// `history.sqlite` exists at `user_version` 1 with no tables.
    EmptyV1Db,
}

const SEEDED_AT: &str = "2026-11-01 20:15";
const SEEDED_RELEASE: &str = "Dune.Part.Two.old.mkv";

/// Prepare the data directory for `seed`; returns the value for `XDG_DATA_HOME`.
fn seed_history(
    seed: Seed,
    cfg: &std::path::Path,
    data_home: &std::path::Path,
    movies: &std::path::Path,
) -> Result<String, Box<dyn Error>> {
    let data = data_home.join("usenaut");
    match seed {
        Seed::None => {}
        Seed::Dune => {
            History::open_in(&data)?.record_download(&DownloadRecord {
                at: SEEDED_AT.to_owned(),
                choice: None,
                kind: MediaKind::Movie,
                title: "Dune Part Two".to_owned(),
                year: Some(2024),
                season: None,
                episode: None,
                path: seeded_path(movies),
                size: 1,
                release: SEEDED_RELEASE.to_owned(),
                group: None,
                score: 1,
                breakdown: Vec::new(),
            })?;
        }
        Seed::DataHomeIsFile => {
            let file = cfg.join("not-a-directory");
            std::fs::write(&file, b"")?;
            return Ok(file.to_string_lossy().into_owned());
        }
        Seed::EmptyV1Db => {
            std::fs::create_dir_all(&data)?;
            let conn = rusqlite::Connection::open(data.join("history.sqlite"))?;
            conn.execute_batch("PRAGMA user_version = 1")?;
        }
    }
    Ok(data_home.to_string_lossy().into_owned())
}

/// Where the seeded download says it was saved (the file itself is not created).
fn seeded_path(movies: &std::path::Path) -> PathBuf {
    movies
        .join("Dune Part Two (2024)")
        .join("Dune Part Two (2024).mkv")
}

fn seeded(
    extra: &str,
    seed: Seed,
    args: &[&str],
    input: &str,
    tty: bool,
) -> Result<Outcome, Box<dyn Error>> {
    seeded_with(extra, seed, None, args, input, tty)
}

/// As `seeded`, with a `prefs/video.toml`.
fn seeded_with(
    extra: &str,
    seed: Seed,
    prefs: Option<&str>,
    args: &[&str],
    input: &str,
    tty: bool,
) -> Result<Outcome, Box<dyn Error>> {
    let setup = Setup {
        extra,
        farm: Farm::Serves,
        home: Some("/nonexistent-home"),
        base_host: "127.0.0.1",
        output_is_tty: false,
        seed,
        llm: Llm::Off,
        tmdb: false,
        kebab_as: None,
        prefs,
    };
    run_setup(&setup, args, input, tty)
}

fn hit_line(o: &Outcome) -> String {
    format!(
        "already downloaded on 2026-11-01: {} ({SEEDED_RELEASE})",
        seeded_path(&o.movies).display()
    )
}

fn db_text(o: &Outcome, column: &str, table: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let conn = rusqlite::Connection::open(&o.db)?;
    let mut stmt = conn.prepare(&format!(
        "SELECT CAST({column} AS TEXT) FROM {table} ORDER BY id"
    ))?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

#[test]
fn a_hit_with_pick_needs_redownload_and_fetches_nothing_without_it() -> TestResult {
    let o = seeded(
        "",
        Seed::Dune,
        &["get", "dune part two", "--pick", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 3, "{}", o.err);
    let line = format!("{}; pass --redownload to fetch again", hit_line(&o));
    assert!(o.err.contains(&line), "{}", o.err);
    assert_eq!(
        o.err.matches("already downloaded").count(),
        1,
        "one line, not two: {}",
        o.err
    );
    assert_eq!(o.dl_requests, 0);
    assert!(o.files().is_empty());
    assert!(!o.out.contains("saved"));
    Ok(())
}

#[test]
fn pick_with_redownload_fetches_again_and_says_what_it_found() -> TestResult {
    let o = seeded(
        "",
        Seed::Dune,
        &["get", "dune part two", "--pick", "1", "--redownload"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_saved_the_movie(&o)?;
    assert!(o.err.contains(&hit_line(&o)), "{}", o.err);
    assert!(!o.err.contains("pass --redownload"), "{}", o.err);
    assert_eq!(db_text(&o, "kind", "downloads")?.len(), 2, "recorded again");
    Ok(())
}

#[test]
fn redownload_without_a_hit_changes_nothing() -> TestResult {
    let o = seeded(
        "",
        Seed::None,
        &["get", "dune part two", "--pick", "1", "--redownload"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_saved_the_movie(&o)?;
    assert!(o.err.is_empty(), "{}", o.err);
    Ok(())
}

#[test]
fn at_a_prompt_y_asks_to_fetch_again_then_the_usual_pick_follows() -> TestResult {
    let o = seeded("", Seed::Dune, &["get", "dune part two"], "y\n1\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_saved_the_movie(&o)?;
    assert!(o.err.contains(&hit_line(&o)), "{}", o.err);
    assert!(o.dl_requests > 0, "it fetched");
    assert_eq!(
        db_text(&o, "picked_by", "choices")?,
        vec!["typed".to_owned()]
    );
    Ok(())
}

#[test]
fn at_a_prompt_anything_but_y_or_the_end_of_input_skips() -> TestResult {
    for input in ["n\n", "\n", "1\n", "yes please\n", ""] {
        let o = seeded("", Seed::Dune, &["get", "dune part two"], input, true)?;
        assert_eq!(o.code, 0, "{input:?}: {}", o.err);
        assert_eq!(o.dl_requests, 0, "{input:?}");
        assert!(o.files().is_empty(), "{input:?}");
        assert!(o.out.contains("skipped"), "{input:?}: {}", o.out);
        assert!(!o.out.contains("saved"), "{input:?}");
    }
    Ok(())
}

#[test]
fn yes_never_bypasses_the_warning_but_redownload_yes_does() -> TestResult {
    let o = seeded(
        AUTO_CLEAR,
        Seed::Dune,
        &["get", "dune part two", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert_eq!(o.dl_requests, 0);
    assert!(o.files().is_empty());
    assert!(
        o.err
            .contains("usenaut: --yes ignored: already downloaded (pass --redownload)"),
        "{}",
        o.err
    );
    assert!(o.err.contains(&hit_line(&o)), "{}", o.err);

    let o = seeded_with(
        AUTO_CLEAR,
        Seed::Dune,
        Some(NO_SIZE_MINIMUMS),
        &["get", "dune part two", "--redownload", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_saved_the_movie(&o)?;
    assert!(!o.err.contains("--yes ignored"), "{}", o.err);
    let by = db_text(&o, "picked_by", "choices")?;
    assert_eq!(by, vec!["auto".to_owned()], "fetched and recorded as Auto");
    Ok(())
}

#[test]
fn redownload_yes_below_the_bar_gives_one_reason_the_bar_and_downloads_nothing() -> TestResult {
    // The scaled fixture's rows meet no bar: the clear winner is below it, and an earlier
    // download is on record. `--yes` is ignored for the bar, once, and nothing is fetched.
    let o = seeded(
        AUTO_CLEAR,
        Seed::Dune,
        &["get", "dune part two", "--redownload", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert_eq!(o.dl_requests, 0);
    assert!(o.files().is_empty());
    let said: Vec<&str> = o
        .out
        .lines()
        .chain(o.err.lines())
        .filter(|l| l.contains("--yes ignored"))
        .collect();
    assert_eq!(said.len(), 1, "{said:?}\n{}\n{}", o.out, o.err);
    assert!(
        said[0].contains("the best pick is below your 1080p bar"),
        "{said:?}"
    );
    assert!(!o.err.contains("there is no clear winner"), "{}", o.err);

    // Without `--redownload` the earlier download is the thing to confirm, and is said.
    let o = seeded(
        AUTO_CLEAR,
        Seed::Dune,
        &["get", "dune part two", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert_eq!(o.dl_requests, 0);
    assert!(
        o.err
            .contains("--yes ignored: already downloaded (pass --redownload)"),
        "{}",
        o.err
    );
    Ok(())
}

#[test]
fn redownload_yes_without_auto_or_a_clear_winner_still_asks() -> TestResult {
    // `ask`: the usual `--yes ignored` line, then the refusal without a terminal.
    let o = seeded(
        "[behaviour]\non_clear_winner = \"ask\"\nclear_winner_margin = 0.0\n",
        Seed::Dune,
        &["get", "dune part two", "--redownload", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(
        o.err.contains("--yes ignored: on_clear_winner is \"ask\""),
        "{}",
        o.err
    );
    assert_eq!(o.dl_requests, 0);

    // `auto` but no clear winner.
    let o = seeded(
        "[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 1000000.0\n",
        Seed::Dune,
        &["get", "dune part two", "--redownload", "--yes"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(
        o.err.contains("--yes ignored: there is no clear winner"),
        "{}",
        o.err
    );
    assert_eq!(o.dl_requests, 0);
    Ok(())
}

#[test]
fn without_a_terminal_a_hit_is_refused_naming_redownload() -> TestResult {
    let o = seeded("", Seed::Dune, &["get", "dune part two"], "", false)?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(
        o.err
            .contains("refusing to choose without a terminal: pass --pick N --redownload"),
        "{}",
        o.err
    );
    assert_eq!(o.dl_requests, 0);
    assert!(o.files().is_empty());
    // Not a hit: the old wording.
    let o = seeded("", Seed::None, &["get", "dune part two"], "", false)?;
    assert!(
        o.err
            .contains("refusing to choose without a terminal: pass --pick N")
            && !o.err.contains("--redownload"),
        "{}",
        o.err
    );
    Ok(())
}

#[test]
fn the_history_records_how_each_pick_was_made_and_whether_it_overrode() -> TestResult {
    let o = seeded(
        "",
        Seed::None,
        &["get", "dune part two", "--pick", "2"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(
        db_text(&o, "picked_by", "choices")?,
        vec!["pick_flag".to_owned()]
    );
    assert_eq!(db_text(&o, "picked_rank", "choices")?, vec!["1".to_owned()]);
    assert_eq!(db_text(&o, "overrode", "choices")?, vec!["1".to_owned()]);

    let o = seeded(CLEAR, Seed::None, &["get", "dune part two"], "\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(
        db_text(&o, "picked_by", "choices")?,
        vec!["enter_on_preselected".to_owned()]
    );
    assert_eq!(db_text(&o, "overrode", "choices")?, vec!["0".to_owned()]);

    let o = seeded(CLEAR, Seed::None, &["get", "dune part two"], "2\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(
        db_text(&o, "picked_by", "choices")?,
        vec!["typed".to_owned()]
    );
    assert_eq!(db_text(&o, "overrode", "choices")?, vec!["1".to_owned()]);
    Ok(())
}

#[test]
fn an_unusable_history_is_reported_once_and_never_stops_the_download() -> TestResult {
    for seed in [Seed::DataHomeIsFile, Seed::EmptyV1Db] {
        let o = seeded(
            "",
            seed,
            &["get", "dune part two", "--pick", "1"],
            "",
            false,
        )?;
        assert_eq!(o.code, 0, "{}", o.err);
        assert_saved_the_movie(&o)?;
        assert_eq!(
            o.err.matches("history unavailable:").count(),
            1,
            "{}",
            o.err
        );
        assert!(
            o.err.contains("usenaut: history unavailable: "),
            "{}",
            o.err
        );
        assert!(
            !o.err.contains("SIGSENTINEL") && !o.err.contains(PASS),
            "{}",
            o.err
        );
    }
    Ok(())
}

#[test]
fn a_usable_history_prints_no_warning() -> TestResult {
    let o = seeded(
        "",
        Seed::None,
        &["get", "dune part two", "--pick", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(!o.err.contains("history unavailable"), "{}", o.err);
    assert!(
        o.db.is_file(),
        "opening creates the data directory and the file"
    );
    Ok(())
}

// ---- G-07: the LLM as an adviser ----

fn llm_run(llm: Llm, args: &[&str], input: &str, tty: bool) -> Result<Outcome, Box<dyn Error>> {
    let setup = Setup {
        extra: "",
        farm: Farm::Serves,
        home: Some("/nonexistent-home"),
        base_host: "127.0.0.1",
        output_is_tty: false,
        seed: Seed::None,
        llm,
        tmdb: false,
        kebab_as: None,
        prefs: None,
    };
    run_setup(&setup, args, input, tty)
}

const READING: &str = "inkling · reading the request…";

/// Under `--scale 1000` ildragonero2 (37) is `c1` and Kebab (31) is `c2`: the one near-tie.
fn kebab_first() -> serde_json::Value {
    serde_json::json!({"picks": [
        {"id": "c2", "reason": "B reason"},
        {"id": "c1", "reason": "A reason\u{1b}[2J"}
    ]})
}

fn saved_bytes(o: &Outcome) -> Result<u64, Box<dyn Error>> {
    let line = o.saved_line().ok_or("no saved line")?;
    let (_, tail) = line.rsplit_once(" (").ok_or("no size")?;
    Ok(tail.strip_suffix(" bytes)").ok_or("tail")?.parse()?)
}

#[test]
fn get_names_the_request_job_on_stderr_when_the_model_answers() -> TestResult {
    let llm = Llm::Serves {
        request: Some(serde_json::json!({
            "kind": "Movie", "title": "dune part two", "latest_season": false,
            "overrides": {"exclude_resolutions": ["2160p"], "max_resolution": null, "max_size_gb": null}
        })),
        advice: None,
    };
    let o = llm_run(
        llm,
        &["get", "dune part two but not 4k", "--pick", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.llm_requests >= 1);
    assert_eq!(
        o.err.lines().filter(|line| *line == READING).count(),
        1,
        "{}",
        o.err
    );
    assert!(!o.err.contains("asking the LLM"));
    Ok(())
}

#[test]
fn with_the_llm_unreachable_the_banner_leads_stdout_and_asking_goes_to_stderr() -> TestResult {
    let o = llm_run(
        Llm::Closed,
        &["get", "dune part two but not 4k", "--pick", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(
        o.out.lines().nth(1),
        Some("LLM offline: rule-based ranking (ignored: \"but not 4k\")"),
        "{}",
        o.out
    );
    assert_eq!(
        o.err
            .lines()
            .filter(|l| l.starts_with("inkling · "))
            .count(),
        1,
        "a down LLM costs one call: {}",
        o.err
    );
    assert!(o.err.contains(READING), "{}", o.err);
    assert!(!o.err.contains("asking the LLM"));
    assert!(!o.out.contains("inkling · "));
    assert!(
        !o.out.contains("LLM:"),
        "no reason without advice: {}",
        o.out
    );
    // The banner says it once; the name rescue, which meets the dead LLM first, says it as a step.
    assert_eq!(
        o.out
            .lines()
            .filter(|l| l.starts_with("LLM offline"))
            .count(),
        1
    );
    assert!(o.out.contains("step r skipped: LLM offline"), "{}", o.out);
    assert!(o.saved_line().is_some(), "{}", o.out);
    assert_eq!(o.files().len(), 1);
    Ok(())
}

/// The first line of `out` that is not a banner. With no TMDB key, a movie's banners open with
/// `metadata unavailable`.
fn first_row_line(out: &str) -> Option<&str> {
    out.lines().find(|l| {
        !l.starts_with("read as")
            && !l.starts_with("metadata unavailable")
            && !l.starts_with("inkling ")
            && !l.starts_with("step ")
    })
}

#[test]
fn a_valid_reorder_prints_each_reason_under_its_row_and_downloads_the_advised_first() -> TestResult
{
    let llm = Llm::Serves {
        request: None,
        advice: Some(kebab_first()),
    };
    let o = llm_run(llm, &["get", "dune part two", "--pick", "1"], "", false)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(o.llm_requests, 3, "the name rescue, next move and advice");
    assert!(
        o.err.contains("inkling · ranking 2 close releases…"),
        "{}",
        o.err
    );
    let lines: Vec<&str> = o.out.lines().collect();
    let at = |needle: &str| lines.iter().position(|l| l.contains(needle));
    let kebab = at("MAX.WEB-DL").ok_or("no Kebab row")?;
    let ild = at("ildragonero2").ok_or("no ildragonero2 row")?;
    let avi = at("Dune - Part two").ok_or("no avi row")?;
    assert!(kebab < ild && ild < avi, "the advised order: {lines:?}");
    assert_eq!(lines[kebab + 1], "      LLM: B reason");
    assert_eq!(
        lines[ild + 1],
        "      LLM: A reason?[2J",
        "model output goes through printable"
    );
    assert!(!lines[avi + 1].contains("LLM:"), "{lines:?}");
    assert!(!o.out.contains('\u{1b}'), "{:?}", o.out);
    assert!(first_row_line(&o.out).is_some_and(|l| l.trim_start().starts_with("1 ")));
    // `--pick 1` is the advised #1: Kebab, not the rule order's ildragonero2.
    assert_eq!(saved_bytes(&o)?, 24_700_140);
    Ok(())
}

#[test]
fn the_plain_prompt_prints_a_flagged_rows_suspicion_under_that_row_only() -> TestResult {
    let advice = serde_json::json!({"picks": [
        {"id": "c2", "reason": "B reason", "suspicious": "fake: DV-only\u{1b}[2J"},
        {"id": "c1", "reason": "A reason", "suspicious": null}
    ]});
    let llm = Llm::Serves {
        request: None,
        advice: Some(advice),
    };
    let o = llm_run(llm, &["get", "dune part two", "--pick", "1"], "", false)?;
    assert_eq!(o.code, 0, "{}", o.err);
    let lines: Vec<&str> = o.out.lines().collect();
    assert_eq!(o.out.matches("suspicious:").count(), 1, "{}", o.out);
    let at = lines
        .iter()
        .position(|l| l.contains("suspicious:"))
        .ok_or("no suspicious line")?;
    assert_eq!(lines[at], "      \u{26a0} suspicious: fake: DV-only?[2J");
    assert_eq!(lines[at - 1], "      LLM: B reason", "{lines:?}");
    assert!(lines[at - 2].contains("MAX.WEB-DL"), "{lines:?}");
    Ok(())
}

#[test]
fn no_llm_reports_the_fallback_without_making_a_request() -> TestResult {
    let llm = Llm::Serves {
        request: None,
        advice: Some(kebab_first()),
    };
    let o = llm_run(
        llm,
        &["get", "dune part two", "--no-llm", "--pick", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(o.llm_requests, 0);
    assert_eq!(
        o.out
            .matches("inkling unavailable: showing what the rules found")
            .count(),
        1,
        "{}",
        o.out
    );
    assert!(!o.out.contains("LLM"), "{}", o.out);
    assert!(
        !o.err.contains("LLM") && !o.err.contains("inkling · "),
        "{}",
        o.err
    );
    assert!(first_row_line(&o.out).is_some_and(|l| l.contains("ildragonero2")));
    // The rule order: ildragonero2 first.
    assert_eq!(saved_bytes(&o)?, 3_197_457);
    Ok(())
}

#[test]
fn no_llm_still_reports_a_clause_the_rules_left_out_on_stderr() -> TestResult {
    let o = llm_run(
        Llm::Closed,
        &["get", "dune part two but not 4k", "--no-llm", "--pick", "1"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(
        o.err.lines().any(|l| l == "ignored: but not 4k"),
        "{}",
        o.err
    );
    assert!(!o.out.contains("LLM offline"), "{}", o.out);
    assert!(!o.err.contains("inkling · "));
    Ok(())
}

#[test]
fn r_text_at_the_prompt_refines_and_prints_the_banners_and_shortlist_again() -> TestResult {
    let o = llm_run(Llm::Off, &["get", "dune part two"], "r no 4k\n1\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(o.out.matches("Pick 1-").count(), 2, "{}", o.out);
    let hint = o.out.find("r TEXT narrows").ok_or("no hint")?;
    assert!(
        hint < o.out.find("Pick 1-").ok_or("no prompt")?,
        "{}",
        o.out
    );
    assert_eq!(
        o.out.matches("r TEXT narrows").count(),
        1,
        "the hint is shown once"
    );
    assert!(o.out.contains("Pick 1-3"), "{}", o.out);
    assert!(
        o.out.contains("Pick 1-2"),
        "the 2160p row is gone: {}",
        o.out
    );
    assert_eq!(
        o.out.matches("MAX.WEB-DL").count(),
        1,
        "Kebab is listed once, before the refine: {}",
        o.out
    );
    assert_eq!(saved_bytes(&o)?, 3_197_457, "row 1 of the refined list");
    Ok(())
}

#[test]
fn a_refine_the_regex_cannot_read_goes_to_the_llm_and_its_notes_are_printed() -> TestResult {
    let llm = Llm::Serves {
        request: Some(
            serde_json::json!({"kind": "Movie", "title": "dune part two",
            "latest_season": false, "overrides": {"exclude_resolutions": [],
            "max_resolution": null, "max_size_gb": 20}}),
        ),
        advice: Some(kebab_first()),
    };
    let o = llm_run(llm, &["get", "dune part two"], "r nothing huge\ns\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(
        o.err.contains("inkling · reading your change…"),
        "{}",
        o.err
    );
    // At a real terminal the user's Enter ends the prompt line; the scripted input does not.
    let out = o.out.replace("s to skip: ", "s to skip: \n");
    assert!(
        out.lines()
            .any(|l| l == "LLM size limit 20 GB dropped: not in your request"),
        "{}",
        o.out
    );
    assert_eq!(
        o.llm_requests, 5,
        "the name rescue, next move, advice, the Refine parse, advice again"
    );
    assert_eq!(o.out.matches("      LLM: B reason").count(), 2, "{}", o.out);
    assert!(o.out.ends_with("skipped\n"), "{}", o.out);
    Ok(())
}

/// G-11: whole seasons, against a mock that stands in for the fixture server: Easynews
/// search by query (the recorded season pages, sizes divided by `SCALE`), TVmaze by slug, and
/// the download hops.
mod season {
    use super::*;

    struct Run {
        code: i32,
        out: String,
        err: String,
        tv: PathBuf,
        dl_requests: usize,
        llm_schemas: Vec<String>,
        _tmp: tempfile::TempDir,
    }

    impl Run {
        /// The files under `tv/<show>/Season NN`, by name.
        fn episodes(&self, show: &str, season: &str) -> Vec<String> {
            let dir = self.tv.join(show).join(season);
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }

        fn last_out_line(&self) -> &str {
            self.out.lines().rev().find(|l| !l.is_empty()).unwrap_or("")
        }
    }

    fn docs(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/specs")
            .join(path)
    }

    /// The season page `file` with `downURL` on the mock and every size divided by `SCALE`.
    fn scaled_page(
        uri: &str,
        file: &str,
        sizes: &mut HashMap<String, u64>,
    ) -> Result<String, Box<dyn Error>> {
        let text = std::fs::read_to_string(docs(&format!("easynews-api/fixtures/{file}")))?;
        let mut json: serde_json::Value = serde_json::from_str(&text)?;
        json["downURL"] = format!("{uri}/dl").into();
        for row in json["data"].as_array_mut().ok_or("no rows")? {
            let size = row["rawSize"].as_u64().ok_or("no size")? / SCALE;
            row["rawSize"] = size.into();
            sizes.insert(row["hash"].as_str().ok_or("no hash")?.to_owned(), size);
        }
        Ok(json.to_string())
    }

    fn run(args: &[&str], input: &str, tty: bool) -> Result<Run, Box<dyn Error>> {
        run_with_model(args, input, tty, false)
    }

    fn run_with_model(
        args: &[&str],
        input: &str,
        tty: bool,
        model: bool,
    ) -> Result<Run, Box<dyn Error>> {
        let rt = tokio::runtime::Runtime::new()?;
        let server = rt.block_on(MockServer::start());
        let uri = server.uri();
        let mut sizes = HashMap::new();
        let pages: Vec<(&str, String)> = vec![
            (
                "babylon 5 s05",
                scaled_page(&uri, "season-babylon5-s05-p1.json", &mut sizes)?,
            ),
            (
                "the bear s02",
                scaled_page(&uri, "season-the-bear-s02-p1.json", &mut sizes)?,
            ),
        ];
        let empty = scaled_page(&uri, "search-empty.json", &mut sizes)?;
        let farm_base = uri.clone();
        rt.block_on(async {
            Mock::given(method("GET"))
                .and(path("/2.0/search/solr-search/advanced"))
                .respond_with(move |r: &Request| {
                    let param = |name: &str| {
                        r.url
                            .query_pairs()
                            .find(|(k, _)| k == name)
                            .map(|(_, v)| v.into_owned())
                    };
                    let query = param("gps").unwrap_or_default().trim().to_lowercase();
                    let first_page = param("pno").is_none_or(|p| p == "1");
                    let page = pages
                        .iter()
                        .find(|(q, _)| *q == query && first_page)
                        .map_or(&empty, |(_, body)| body);
                    ResponseTemplate::new(200).set_body_raw(page.clone(), "text/html")
                })
                .mount(&server)
                .await;
            crate::support::mount_tvmaze(&server).await;
            if model {
                Mock::given(method("POST"))
                    .and(path("/v1/chat/completions"))
                    .respond_with(|request: &Request| {
                        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
                        let answer = match body["response_format"]["json_schema"]["name"].as_str() {
                            Some("request") => serde_json::json!({"kind":"season","title":"the bear","season":2}),
                            Some("poster_names") => serde_json::json!({"throwaway":[]}),
                            Some("next_move") => serde_json::json!({"move":"stop","reason":"fixture ends here","question":"","options":[]}),
                            Some("plan_order") => serde_json::json!({"order":[
                                {"id":"p2","reason":"canned: ivy\r\n\u{1b}\u{202e}"},
                                {"id":"p1","reason":"canned: kontrast"}
                            ]}),
                            _ => return ResponseTemplate::new(404),
                        };
                        ResponseTemplate::new(200).set_body_json(serde_json::json!({
                            "choices": [{"finish_reason": "stop", "message": {"content": answer.to_string()}}]
                        }))
                    })
                    .mount(&server).await;
            }
            Mock::given(method("GET"))
                .and(path_regex("^/dl/"))
                .respond_with(move |r: &Request| {
                    if !auth_present(r) {
                        return ResponseTemplate::new(401);
                    }
                    let rest = r.url.path().trim_start_matches("/dl");
                    ResponseTemplate::new(302).insert_header(
                        "Location",
                        format!("{farm_base}/farm{rest}?sig={SIG}").as_str(),
                    )
                })
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex("^/farm/"))
                .respond_with(move |r: &Request| {
                    if auth_present(r) {
                        return ResponseTemplate::new(401);
                    }
                    let size = r
                        .url
                        .path_segments()
                        .into_iter()
                        .flatten()
                        .filter_map(|s| s.split('.').next())
                        .find_map(|h| sizes.get(h))
                        .copied();
                    match size {
                        Some(n) => ResponseTemplate::new(200).set_body_bytes(body(n)),
                        None => ResponseTemplate::new(404),
                    }
                })
                .mount(&server)
                .await;
        });
        let closed = std::net::TcpListener::bind("127.0.0.1:0")?;
        let llm_url = if model {
            format!("{uri}/v1")
        } else {
            format!("http://127.0.0.1:{}/v1", closed.local_addr()?.port())
        };
        let cfg = tempfile::tempdir()?;
        let tv = cfg.path().join("tv");
        std::fs::create_dir_all(cfg.path().join("usenaut"))?;
        std::fs::write(
            cfg.path().join("usenaut/config.toml"),
            format!(
                "[easynews]\nbase_url = \"{uri}\"\n[llm]\nbase_url = \"{llm_url}\"\n\
                 [metadata]\ntvmaze_base_url = \"{uri}\"\n\
                 [downloads]\ntv = \"{}\"\nmovies = \"{}/movies\"\n",
                tv.display(),
                cfg.path().display()
            ),
        )?;
        let xdg = cfg.path().to_string_lossy().into_owned();
        let data_home = cfg.path().join("data").to_string_lossy().into_owned();
        let env = move |k: &str| match k {
            "XDG_CONFIG_HOME" => Some(xdg.clone()),
            "XDG_DATA_HOME" => Some(data_home.clone()),
            "HOME" => Some("/nonexistent-home".to_owned()),
            "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
            "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
            _ => None,
        };
        let mut args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        if !model {
            args.push("--no-llm".to_owned());
        }
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut stdin = Cursor::new(input.as_bytes().to_vec());
        let code = usenaut_cli::run_with_terminals(
            &args, &env, &mut stdin, tty, false, &mut out, &mut err,
        );
        let received = rt.block_on(server.received_requests()).unwrap_or_default();
        let dl_requests = received
            .iter()
            .filter(|r| r.url.path().starts_with("/dl/"))
            .count();
        let llm_schemas = received
            .iter()
            .filter(|r| r.url.path() == "/v1/chat/completions")
            .filter_map(|r| serde_json::from_slice::<serde_json::Value>(&r.body).ok())
            .filter_map(|v| {
                v["response_format"]["json_schema"]["name"]
                    .as_str()
                    .map(str::to_owned)
            })
            .collect();
        drop(server);
        drop(rt);
        Ok(Run {
            code,
            out: String::from_utf8(out)?,
            err: String::from_utf8(err)?,
            tv,
            dl_requests,
            llm_schemas,
            _tmp: cfg,
        })
    }

    #[test]
    fn close_season_plans_and_reasons_follow_the_model_in_all_plain_paths() -> TestResult {
        for args in [
            &["get", "--plain", "the bear s02"][..],
            &["--list", "the bear s02"][..],
            &["search", "the bear s02"][..],
        ] {
            let r = run_with_model(args, "s\n", true, true)?;
            assert_eq!(r.code, 0, "{args:?}\n{}\n{}", r.out, r.err);
            assert!(r.out.contains("inkling ordered 2 close plans"), "{}", r.out);
            let rows: Vec<_> = r.out.lines().collect();
            for (row, reason) in [
                ("1  10/10 from ivy", "canned: ivy"),
                ("2  10/10 from kontrast", "canned: kontrast"),
            ] {
                let at = rows
                    .iter()
                    .position(|l| l.trim_start().starts_with(row))
                    .ok_or_else(|| r.out.clone())?;
                assert!(
                    rows[at + 1].starts_with(&format!("  inkling: {reason}")),
                    "{}",
                    r.out
                );
            }
            assert!(!r.out.contains(['\u{1b}', '\u{202e}', '\r']), "{}", r.out);
            assert_eq!(r.dl_requests, 0);
            assert_eq!(
                r.llm_schemas.iter().filter(|s| *s == "plan_order").count(),
                1
            );
            assert!(!r.llm_schemas.iter().any(|s| s == "request"));
        }
        Ok(())
    }

    #[test]
    fn pick_1_saves_the_whole_season_from_one_release_and_ends_with_the_counts() -> TestResult {
        let o = run(&["get", "babylon 5 s05", "--pick", "1"], "", false)?;
        assert_eq!(o.code, 0, "{}\n{}", o.out, o.err);
        assert!(o.out.contains("22/22 from mmi DVD h264"), "{}", o.out);
        assert_eq!(
            o.last_out_line(),
            "22 saved, 0 diverged, 0 missing, 0 failed"
        );
        let files = o.episodes("Babylon 5 (1993)", "Season 05");
        assert_eq!(files.len(), 22, "{files:?}");
        assert_eq!(files[0], "Babylon 5 (1993) - s05e01.mkv");
        assert!(o.dl_requests >= 22, "every file went through the first hop");
        Ok(())
    }

    #[test]
    fn the_bear_s02_is_ten_episodes_from_one_release() -> TestResult {
        let o = run(&["get", "the bear s02", "--pick", "1"], "", false)?;
        assert_eq!(o.code, 0, "{}\n{}", o.out, o.err);
        assert_eq!(
            o.last_out_line(),
            "10 saved, 0 diverged, 0 missing, 0 failed"
        );
        assert_eq!(o.episodes("The Bear (2022)", "Season 02").len(), 10);
        Ok(())
    }

    #[test]
    fn yes_never_fetches_a_season_it_shows_the_plans_and_wants_a_pick() -> TestResult {
        let o = run(&["get", "babylon 5 s05", "--yes"], "", false)?;
        assert_eq!(o.code, 2, "{}\n{}", o.out, o.err);
        assert!(o.out.contains("22/22 from mmi DVD h264"), "{}", o.out);
        assert!(o.err.contains("--yes ignored"), "{}", o.err);
        assert!(
            o.err
                .contains("refusing to choose without a terminal: pass --pick N"),
            "{}",
            o.err
        );
        assert_eq!(o.dl_requests, 0);
        assert!(o.episodes("Babylon 5 (1993)", "Season 05").is_empty());
        Ok(())
    }

    #[test]
    fn a_pick_outside_the_plans_is_a_usage_error() -> TestResult {
        let o = run(&["get", "babylon 5 s05", "--pick", "99"], "", false)?;
        assert_eq!(o.code, 2, "{}\n{}", o.out, o.err);
        assert!(o.err.contains("--pick must be between 1 and"), "{}", o.err);
        assert_eq!(o.dl_requests, 0);
        Ok(())
    }

    #[test]
    fn pick_wins_over_yes_so_nothing_is_ignored() -> TestResult {
        let o = run(
            &["get", "babylon 5 s05", "--yes", "--pick", "99"],
            "",
            false,
        )?;
        assert_eq!(o.code, 2, "{}\n{}", o.out, o.err);
        assert!(!o.err.contains("--yes ignored"), "{}", o.err);
        let o = run(&["get", "babylon 5 s05", "--pick", "99"], "", false)?;
        assert!(!o.err.contains("--yes ignored"), "{}", o.err);
        Ok(())
    }

    #[test]
    fn at_a_terminal_s_and_the_end_of_input_both_skip_the_season() -> TestResult {
        for input in ["s\n", ""] {
            let o = run(&["get", "babylon 5 s05"], input, true)?;
            assert_eq!(o.code, 0, "{input:?}: {}\n{}", o.out, o.err);
            assert!(o.out.ends_with("skipped\n"), "{input:?}: {}", o.out);
            assert_eq!(o.dl_requests, 0);
        }
        Ok(())
    }

    #[test]
    fn at_a_terminal_x_explains_a_plan_and_its_number_picks_it() -> TestResult {
        let o = run(&["get", "babylon 5 s05"], "x 1\n1\n", true)?;
        assert_eq!(o.code, 0, "{}\n{}", o.out, o.err);
        assert!(o.out.contains("E01") && o.out.contains("E22"), "{}", o.out);
        // `x 1` explained plan 1, the MMI release, and not another.
        assert!(o.out.contains("E01 from mmi: "), "{}", o.out);
        assert!(!o.out.contains("filled from"), "{}", o.out);
        assert_eq!(
            o.last_out_line(),
            "22 saved, 0 diverged, 0 missing, 0 failed"
        );
        assert_eq!(o.episodes("Babylon 5 (1993)", "Season 05").len(), 22);
        Ok(())
    }
}

/// `--yes` with a title the LLM swapped: the core's banner is the only reason printed.
#[test]
fn a_swapped_title_says_why_yes_was_ignored_once_and_still_asks() -> TestResult {
    let llm = Llm::Serves {
        request: None,
        advice: None,
    };
    for behaviour in [AUTO_CLEAR, "[behaviour]\non_clear_winner = \"ask\"\n"] {
        let setup = Setup {
            extra: behaviour,
            farm: Farm::Serves,
            home: Some("/nonexistent-home"),
            base_host: "127.0.0.1",
            output_is_tty: false,
            seed: Seed::None,
            llm: llm.clone(),
            tmdb: true,
            kebab_as: None,
            prefs: None,
        };
        let o = run_setup(&setup, &["get", "dune prat two", "--yes"], "", false)?;
        assert_eq!(o.code, 2, "no terminal, so the refusal: {}", o.err);
        assert_eq!(o.dl_requests, 0, "nothing was fetched");
        assert!(
            o.out
                .contains("TMDB has no \"dune prat two\"; using \"Dune: Part Two (2024)\""),
            "{}",
            o.out
        );
        assert!(
            o.out
                .contains("--yes ignored: the title was changed, confirm the pick"),
            "{}",
            o.out
        );
        assert!(!o.err.contains("--yes ignored"), "{}", o.err);
        assert!(!o.err.contains("tmdb-key-SENTINEL") && !o.out.contains("tmdb-key-SENTINEL"));
    }
    Ok(())
}

// ---- HTF-01: the quality bar on the shortlist ----

/// The shortlist rows of `out`: a rank number first, and a size.
fn shortlist_rows(out: &str) -> Vec<&str> {
    out.lines()
        .filter(|l| {
            l.contains(" GiB ")
                && l.split_whitespace()
                    .next()
                    .is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect()
}

#[test]
fn the_shortlist_rows_carry_a_grade_and_the_report_comes_before_the_prompt() -> TestResult {
    let o = go("", Farm::Serves, &["get", "dune part two"], "s\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    let rows = shortlist_rows(&o.out);
    assert_eq!(rows.len(), 3, "{}", o.out);
    // The fixture's sizes are divided by 1000 here, so every row is under its band.
    for row in &rows {
        assert!(row.ends_with("  [below 720p]"), "{row}");
    }
    let lines: Vec<&str> = o.out.lines().collect();
    let last_row = lines
        .iter()
        .rposition(|l| l.ends_with("[below 720p]"))
        .ok_or("no graded row")?;
    assert_eq!(
        lines[last_row + 1],
        "nothing meets your 1080p bar",
        "{}",
        o.out
    );
    assert_eq!(lines[last_row + 2], "good 4K: none", "{}", o.out);
    let prompt = o.out.find("Pick 1-").ok_or("no prompt")?;
    let report = o.out.find("good 4K: none").ok_or("no report")?;
    assert!(report < prompt, "{}", o.out);
    Ok(())
}

#[test]
fn the_flag_sets_the_bar_the_report_names() -> TestResult {
    let o = go(
        "",
        Farm::Serves,
        &["get", "dune part two", "--bar", "720p"],
        "s\n",
        true,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("nothing meets your 720p bar"), "{}", o.out);
    let o = go(
        "",
        Farm::Serves,
        &["get", "dune part two in 4k"],
        "s\n",
        true,
    )?;
    assert!(o.out.contains("nothing meets your 2160p bar"), "{}", o.out);
    let o = go(
        "",
        Farm::Serves,
        &["get", "dune part two", "--bar", "4k"],
        "s\n",
        true,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    Ok(())
}

#[test]
fn a_refine_to_in_4k_prints_the_list_again_with_the_raised_bar() -> TestResult {
    let o = go(
        "",
        Farm::Serves,
        &["get", "dune part two"],
        "r in 4k\ns\n",
        true,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    let first = o.out.find("nothing meets your 1080p bar").ok_or("first")?;
    let second = o.out.find("nothing meets your 2160p bar").ok_or("second")?;
    assert!(first < second, "{}", o.out);
    Ok(())
}

#[test]
fn a_release_name_in_the_report_is_printed_neutralised() -> TestResult {
    let setup = Setup {
        extra: "",
        farm: Farm::Serves,
        home: Some("/nonexistent-home"),
        base_host: "127.0.0.1",
        output_is_tty: false,
        seed: Seed::None,
        llm: Llm::Off,
        tmdb: false,
        kebab_as: Some("-Keb\\u202eab"),
        prefs: None,
    };
    let o = run_setup(&setup, &["get", "dune part two"], "s\n", true)?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(!o.out.contains('\u{202e}'), "{}", o.out);
    assert!(
        o.out
            .lines()
            .any(|l| l.starts_with("good 4K: 1 (best: ") && l.contains("Keb?ab")),
        "{}",
        o.out
    );
    Ok(())
}

// HTF-04: `get --type archive`, against wiremock serving the committed RAR5 fixture volumes.

const TRYIT_VOLUMES: [&str; 3] = [
    "tryit.rar.movie.part1.rar",
    "tryit.rar.movie.part2.rar",
    "tryit.rar.movie.part3.rar",
];

fn rar_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../usenaut-core/tests/fixtures/rar")
        .join(name)
}

/// What `get --type archive` printed and left behind.
struct ArchiveRun {
    code: i32,
    out: String,
    err: String,
    movies: PathBuf,
    _tmp: tempfile::TempDir,
}

fn archive_page(uri: &str) -> Result<String, Box<dyn Error>> {
    let mut rows = Vec::new();
    for file in TRYIT_VOLUMES {
        let size = std::fs::metadata(rar_fixture(file))?.len();
        let (name, ext) = file.rsplit_once('.').ok_or("no extension")?;
        rows.push(serde_json::json!({
            "hash": format!("hash{}", rows.len()), "fn": name, "extension": format!(".{ext}"),
            "rawSize": size, "runtime": 0, "xres": 0, "yres": 0, "vcodec": "NONE",
            "alangs": null, "passwd": false, "virus": false, "poster": "poster@example.com",
            "subject": format!("\"{file}\" yEnc (1/1)"), "ts": 1_700_000_000,
            "type": "ARCHIVE", "sig": "sig",
        }));
    }
    Ok(serde_json::json!({
        "sid": "sid", "results": 3, "numPages": 1, "page": 1, "perPage": 250, "returned": 3,
        "downURL": format!("{uri}/dl"), "dlFarm": "auto", "dlPort": 443, "data": rows,
    })
    .to_string())
}

fn run_archive(args: &[&str], input: &str, tty: bool) -> Result<ArchiveRun, Box<dyn Error>> {
    run_archive_with("", args, input, tty)
}

/// As [`run_archive`], with `extra` TOML appended to the config file.
fn run_archive_with(
    extra: &str,
    args: &[&str],
    input: &str,
    tty: bool,
) -> Result<ArchiveRun, Box<dyn Error>> {
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(MockServer::start());
    let uri = server.uri();
    let page = archive_page(&uri)?;
    let farm_base = uri.clone();
    rt.block_on(async {
        Mock::given(method("GET"))
            .and(path("/2.0/search/solr-search/advanced"))
            .and(query_param("fty[]", "ARCHIVE"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex("^/dl/"))
            .respond_with(move |r: &Request| {
                let rest = r.url.path().trim_start_matches("/dl");
                ResponseTemplate::new(302).insert_header(
                    "Location",
                    format!("{farm_base}/farm{rest}?sig={SIG}").as_str(),
                )
            })
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex("^/farm/"))
            .respond_with(|r: &Request| {
                let name = r
                    .url
                    .path_segments()
                    .and_then(|mut s| s.next_back())
                    .unwrap_or_default()
                    .to_owned();
                match std::fs::read(rar_fixture(&name)) {
                    Ok(bytes) => ResponseTemplate::new(200).set_body_bytes(bytes),
                    Err(_) => ResponseTemplate::new(404),
                }
            })
            .mount(&server)
            .await;
    });
    let closed = std::net::TcpListener::bind("127.0.0.1:0")?;
    let cfg = tempfile::tempdir()?;
    let movies = cfg.path().join("movies");
    std::fs::create_dir_all(cfg.path().join("usenaut"))?;
    std::fs::write(
        cfg.path().join("usenaut/config.toml"),
        format!(
            "[easynews]\nbase_url = \"{uri}\"\n[llm]\nbase_url = \"http://127.0.0.1:{}/v1\"\n\
             [metadata]\ntvmaze_base_url = \"{uri}\"\n[downloads]\ntv = \"{}/tv\"\nmovies = \"{}\"\n{extra}",
            closed.local_addr()?.port(),
            cfg.path().display(),
            movies.display()
        ),
    )?;
    let xdg = cfg.path().to_string_lossy().into_owned();
    let data_home = cfg.path().join("data").to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "XDG_DATA_HOME" => Some(data_home.clone()),
        "HOME" => Some("/nonexistent-home".to_owned()),
        "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
        "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
        _ => None,
    };
    let mut args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    args.push("--no-llm".to_owned());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = Cursor::new(input.as_bytes().to_vec());
    let code =
        usenaut_cli::run_with_terminals(&args, &env, &mut input, tty, false, &mut out, &mut err);
    drop(server);
    drop(rt);
    Ok(ArchiveRun {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
        movies,
        _tmp: cfg,
    })
}

fn files_under(dir: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, base: &std::path::Path, into: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, base, into);
            } else if let Ok(rel) = p.strip_prefix(base) {
                into.push(rel.to_string_lossy().into_owned());
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v.sort();
    v
}

#[test]
fn get_type_archive_picks_a_set_downloads_its_volumes_and_unpacks_the_movie() -> TestResult {
    let o = run_archive(
        &["get", "--type", "archive", "--pick", "1", "tryit rar movie"],
        "",
        false,
    )?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(
        o.out.contains("tryit.rar.movie"),
        "the set is listed: {}",
        o.out
    );
    assert!(o.out.contains("volume 1 of 3"), "{}", o.out);
    assert!(o.out.contains("unpacking"), "{}", o.out);
    assert_eq!(
        files_under(&o.movies),
        vec!["Tryit Rar Movie/Tryit Rar Movie.mkv".to_owned()],
        "no volumes left"
    );
    let saved = std::fs::read(o.movies.join("Tryit Rar Movie/Tryit Rar Movie.mkv"))?;
    assert_eq!(saved, body(262_144));
    assert!(
        o.out.contains("Tryit Rar Movie.mkv (262144 bytes)"),
        "{}",
        o.out
    );
    Ok(())
}

#[test]
fn get_type_archive_for_a_tv_request_is_refused_with_a_message() -> TestResult {
    let o = run_archive(
        &[
            "get",
            "--type",
            "archive",
            "--pick",
            "1",
            "babylon 5 s03e01",
        ],
        "",
        false,
    )?;
    assert_eq!(o.code, 1);
    assert!(o.err.contains("movies only"), "{}", o.err);
    assert!(files_under(&o.movies).is_empty());
    Ok(())
}

#[test]
fn get_type_archive_without_a_terminal_and_without_pick_refuses_as_video_does() -> TestResult {
    let o = run_archive(&["get", "--type", "archive", "tryit rar movie"], "", false)?;
    assert_eq!(o.code, 2);
    assert!(
        o.err
            .contains("refusing to choose without a terminal: pass --pick N"),
        "{}",
        o.err
    );
    assert!(
        o.out.contains("tryit.rar.movie"),
        "the shortlist is shown: {}",
        o.out
    );
    assert!(files_under(&o.movies).is_empty());
    Ok(())
}

#[test]
fn get_type_takes_video_or_archive_and_anything_else_is_a_usage_error() -> TestResult {
    let o = run_archive(&["get", "--type", "audio", "tryit rar movie"], "", false)?;
    assert_eq!(o.code, 2);
    assert!(
        o.err.contains("archive") && o.err.contains("video"),
        "{}",
        o.err
    );
    Ok(())
}

#[test]
fn get_type_archive_shows_a_set_as_search_does_not_as_its_first_volume() -> TestResult {
    let o = run_archive(&["get", "--type", "archive", "tryit rar movie"], "", false)?;
    let line = o
        .out
        .lines()
        .find(|l| l.contains("tryit.rar.movie"))
        .ok_or_else(|| format!("no set line in {:?}", o.out))?;
    assert!(line.contains("3 vols"), "{line}");
    assert!(!line.contains("part1"), "{line}");
    assert!(!line.contains("NONE"), "{line}");
    Ok(())
}

// ---- HTF-07: the full ladder in get ----

mod ladder {
    use super::*;

    const ROTF: &str = "transformers revenge of the fallen";
    const KEY: &str = "TMDBKEY-SENTINEL-4c1d";

    thread_local! {
        /// Set by a test of this thread to make the TMDB stand-in and the LLM stand-in carry a
        /// terminal escape and a bidi override in the film's title and the phrase.
        static HOSTILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    const TMDB_TITLE: &str = "Transformers: Revenge of the Fallen";
    const HOSTILE_TITLE: &str = "Transformers\\u001b[31m: Revenge\\u202e of the Fallen";

    fn hard_fixture(name: &str) -> Result<String, Box<dyn Error>> {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/specs/hard-to-find/fixtures")
            .join(name);
        Ok(std::fs::read_to_string(p)?)
    }

    fn search_empty() -> Result<String, Box<dyn Error>> {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/specs/easynews-api/fixtures/search-empty.json");
        Ok(std::fs::read_to_string(p)?)
    }

    /// The page `rotf 2009` answers: one 1080p row named for the film's short name, with no
    /// runtime of its own.
    fn phrase_page() -> Result<String, Box<dyn Error>> {
        let mut page: serde_json::Value =
            serde_json::from_str(&hard_fixture("movie-transformers-2.json")?)?;
        let mut row = page["data"][0].clone();
        row["hash"] = "llmphraserow".into();
        row["fn"] = "ROTF 2009 1080p WEB-DL x264-GRP".into();
        row["rawSize"] = 9_663_676_416_u64.into();
        row["xres"] = 1920.into();
        row["yres"] = 1080.into();
        if let Some(fields) = row.as_object_mut() {
            fields.remove("runtime");
        }
        page["data"] = serde_json::json!([row]);
        page["results"] = 1.into();
        page["returned"] = 1.into();
        Ok(page.to_string())
    }

    struct Run {
        code: i32,
        out: String,
        err: String,
        /// `(gps, fty[])` of every search, in order.
        searches: Vec<(String, String)>,
        downloads: usize,
    }

    impl Run {
        fn archive_queries(&self) -> Vec<&str> {
            self.searches
                .iter()
                .filter(|(_, t)| t == "ARCHIVE")
                .map(|(q, _)| q.as_str())
                .collect()
        }

        fn step_lines(text: &str) -> Vec<&str> {
            text.lines().filter(|l| l.starts_with("step ")).collect()
        }
    }

    /// `usenaut get ...` in-process against a mock Easynews that knows the demo film's videos
    /// and archive sets, a TMDB that knows the film, and (with `llm`) an LLM that suggests
    /// `rotf 2009`. Anything else answers an empty page.
    fn run(
        extra: &str,
        args: &[&str],
        input: &str,
        tty: bool,
        llm: bool,
    ) -> Result<Run, Box<dyn Error>> {
        let rt = tokio::runtime::Runtime::new()?;
        let hostile = HOSTILE.get();
        let server = rt.block_on(async {
            let server = MockServer::start().await;
            let page = |body: String| ResponseTemplate::new(200).set_body_raw(body, "text/html");
            let search =
                || Mock::given(method("GET")).and(path("/2.0/search/solr-search/advanced"));
            let video = |m: wiremock::MockBuilder, q: &str| {
                m.and(query_param("gps", q))
                    .and(query_param("fty[]", "VIDEO"))
            };
            video(search(), ROTF)
                .respond_with(page(
                    hard_fixture("movie-transformers-rotf.json").unwrap_or_default(),
                ))
                .mount(&server)
                .await;
            video(search(), "transformers 2 2009")
                .respond_with(page(
                    hard_fixture("movie-transformers-2.json").unwrap_or_default(),
                ))
                .mount(&server)
                .await;
            video(search(), "rotf 2009")
                .respond_with(page(phrase_page().unwrap_or_default()))
                .mount(&server)
                .await;
            for n in 1..=3 {
                search()
                    .and(query_param("gps", "transformers 2 2009"))
                    .and(query_param("fty[]", "ARCHIVE"))
                    .and(query_param("pno", n.to_string()))
                    .respond_with(page(
                        hard_fixture(&format!("archive-transformers-2-2009-p{n}.json"))
                            .unwrap_or_default(),
                    ))
                    .mount(&server)
                    .await;
            }
            search()
                .respond_with(page(search_empty().unwrap_or_default()))
                .mount(&server)
                .await;
            let json =
                |text: String| ResponseTemplate::new(200).set_body_raw(text, "application/json");
            let read = move |n: &str| {
                let text = std::fs::read_to_string(tmdb_fixture(n)).unwrap_or_default();
                if hostile {
                    text.replace(TMDB_TITLE, HOSTILE_TITLE)
                } else {
                    text
                }
            };
            Mock::given(method("GET"))
                .and(path("/3/search/movie"))
                .respond_with(json(read("search-transformers-revenge-of-the-fallen.json")))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/3/movie/8373"))
                .respond_with(json(read("movie-8373.json")))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/3/collection/8650"))
                .respond_with(json(read("collection-8650.json")))
                .mount(&server)
                .await;
            if llm {
                Mock::given(method("POST"))
                    .and(path("/v1/chat/completions"))
                    .respond_with(move |r: &Request| {
                        let sent: serde_json::Value =
                            serde_json::from_slice(&r.body).unwrap_or_default();
                        match sent["response_format"]["json_schema"]["name"].as_str() {
                            Some("title_phrases") => ResponseTemplate::new(200).set_body_json(
                                serde_json::json!({"choices": [{"finish_reason": "stop",
                                "message": {"role": "assistant",
                                    "content": if hostile {
                                        "{\"phrases\": [\"rotf\\u001b[31m 2009\\u202e\"]}"
                                    } else {
                                        "{\"phrases\": [\"rotf 2009\"]}"
                                    }}}]}),
                            ),
                            Some("name_rescue") => ResponseTemplate::new(200).set_body_json(
                                serde_json::json!({"choices": [{"finish_reason": "stop",
                                "message": {"role": "assistant", "content": "{\"names\": []}"}}]}),
                            ),
                            _ => ResponseTemplate::new(500),
                        }
                    })
                    .mount(&server)
                    .await;
            }
            server
        });
        let uri = server.uri();
        let llm_url = if llm {
            format!("{uri}/v1")
        } else {
            let closed = std::net::TcpListener::bind("127.0.0.1:0")?;
            format!("http://127.0.0.1:{}/v1", closed.local_addr()?.port())
        };
        let cfg = tempfile::tempdir()?;
        std::fs::create_dir_all(cfg.path().join("usenaut"))?;
        std::fs::write(
            cfg.path().join("usenaut/config.toml"),
            format!(
                "[easynews]\nbase_url = \"{uri}\"\n[llm]\nbase_url = \"{llm_url}\"\n\
                 [metadata]\ntmdb_base_url = \"{uri}/3\"\ntvmaze_base_url = \"{uri}\"\n[downloads]\nmovies = \"{d}/movies\"\n\
                 tv = \"{d}/tv\"\n{extra}",
                d = cfg.path().display()
            ),
        )?;
        let xdg = cfg.path().to_string_lossy().into_owned();
        let data = cfg.path().join("data").to_string_lossy().into_owned();
        let env = move |k: &str| match k {
            "XDG_CONFIG_HOME" => Some(xdg.clone()),
            "XDG_DATA_HOME" => Some(data.clone()),
            "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
            "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
            "USENAUT_TMDB_API_KEY" => Some(KEY.to_owned()),
            _ => None,
        };
        let mut args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        if !llm {
            args.push("--no-llm".to_owned());
        }
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut stdin = Cursor::new(input.as_bytes().to_vec());
        let code = usenaut_cli::run_with_terminals(
            &args, &env, &mut stdin, tty, false, &mut out, &mut err,
        );
        let received = rt.block_on(server.received_requests()).unwrap_or_default();
        let param = |r: &Request, key: &str| {
            r.url
                .query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default()
        };
        let mut searches: Vec<(String, String)> = received
            .iter()
            .filter(|r| {
                r.url.path().ends_with("/advanced")
                    && param(r, "pno") != "2"
                    && param(r, "pno") != "3"
            })
            .map(|r| (param(r, "gps"), param(r, "fty[]")))
            .collect();
        searches.dedup();
        let downloads = received
            .iter()
            .filter(|r| r.url.path().starts_with("/dl/"))
            .count();
        drop(server);
        drop(rt);
        Ok(Run {
            code,
            out: String::from_utf8(out)?,
            err: String::from_utf8(err)?,
            searches,
            downloads,
        })
    }

    fn position(text: &str, needle: &str) -> Result<usize, Box<dyn Error>> {
        text.find(needle)
            .ok_or_else(|| format!("no {needle:?} in {text}").into())
    }

    #[test]
    fn the_whole_ladder_runs_and_the_steps_the_bar_and_the_4k_line_come_above_the_prompt()
    -> TestResult {
        let got = run(
            "",
            &["get", "transformers revenge of the fallen in 4k"],
            "s\n",
            true,
            false,
        )?;
        assert_eq!(got.code, 0, "stderr: {}", got.err);
        // Progress, as the climb runs: on stderr.
        let progress = Run::step_lines(&got.err);
        assert!(
            progress.contains(
                &"step 1 \"transformers revenge of the fallen\": 0 candidates, none meets 2160p"
            ),
            "{}",
            got.err
        );
        assert_eq!(
            progress
                .iter()
                .filter(|l| l.starts_with("step 2a "))
                .count(),
            4
        );
        let threes: Vec<&&str> = progress
            .iter()
            .filter(|l| l.starts_with("step 3 "))
            .collect();
        assert_eq!(threes.len(), 2, "{progress:?}");
        assert!(threes[0].starts_with("step 3 \"transformers revenge of the fallen\": "));
        assert!(threes[1].starts_with("step 3 \"transformers 2 2009\": "));
        // The same lines, as a summary above the shortlist.
        assert_eq!(Run::step_lines(&got.out), progress, "{}", got.out);
        let last_step = got.out.rfind("\nstep 3 ").ok_or("no step 3 in stdout")?;
        let first_row = position(&got.out, "Die Rache")?;
        let sets = position(&got.out, " vols")?;
        let bar = position(&got.out, "nothing meets your 2160p bar")?;
        let four_k = position(&got.out, "good 4K: none")?;
        let prompt = position(&got.out, "Pick 1-")?;
        assert!(last_step < first_row.min(sets), "{}", got.out);
        assert!(
            first_row.max(sets) < bar && bar < four_k && four_k < prompt,
            "{}",
            got.out
        );
        // Searches: the title, the variants, then archives for the text and the 2a query that
        // found rows.
        assert_eq!(got.archive_queries(), [ROTF, "transformers 2 2009"]);
        Ok(())
    }

    #[test]
    fn a_step_that_meets_the_bar_stops_the_climb_and_the_prompt_is_refused_without_a_terminal()
    -> TestResult {
        let got = run(
            "",
            &["get", "transformers revenge of the fallen"],
            "",
            false,
            false,
        )?;
        assert_eq!(got.code, 2, "{}", got.err);
        assert!(
            got.err.contains("refusing to choose without a terminal"),
            "{}",
            got.err
        );
        let steps = Run::step_lines(&got.out);
        assert!(
            steps
                .iter()
                .all(|l| l.starts_with("step 1 ") || l.starts_with("step 2a ")),
            "{steps:?}"
        );
        assert!(got.archive_queries().is_empty(), "{:?}", got.searches);
        Ok(())
    }

    #[test]
    fn no_dig_makes_one_search_and_says_nothing_passed_the_filter() -> TestResult {
        let got = run(
            "",
            &["get", "--no-dig", "transformers revenge of the fallen"],
            "",
            false,
            false,
        )?;
        assert_eq!(got.code, 1, "{}", got.err);
        assert_eq!(got.searches, [(ROTF.to_owned(), "VIDEO".to_owned())]);
        assert_eq!(Run::step_lines(&got.out).len(), 1, "{}", got.out);
        assert!(
            got.err.contains("no candidates passed the filter"),
            "{}",
            got.err
        );
        Ok(())
    }

    #[test]
    fn yes_with_a_clear_winner_below_the_bar_gives_one_reason_and_downloads_nothing() -> TestResult
    {
        let auto = "[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 0.0\n";
        let got = run(
            auto,
            &["get", "--yes", "transformers revenge of the fallen in 4k"],
            "",
            false,
            false,
        )?;
        assert_eq!(got.code, 2, "{}", got.err);
        let note = "--yes ignored: the best pick is below your 2160p bar";
        assert!(got.out.contains(note), "{}", got.out);
        let both = format!("{}{}", got.out, got.err);
        assert_eq!(both.matches("--yes ignored").count(), 1, "{both}");
        assert!(!got.err.contains("usenaut: --yes ignored"), "{}", got.err);
        assert_eq!(got.downloads, 0);
        Ok(())
    }

    #[test]
    fn a_row_an_llm_phrase_found_carries_its_provenance_tag() -> TestResult {
        let got = run(
            "",
            &["get", "transformers revenge of the fallen in 4k"],
            "s\n",
            true,
            true,
        )?;
        assert_eq!(got.code, 0, "stderr: {}", got.err);
        let lines: Vec<&str> = got.out.lines().collect();
        let at = lines
            .iter()
            .position(|l| l.contains("ROTF 2009 1080p WEB-DL x264-GRP"))
            .ok_or_else(|| format!("no phrase row in {}", got.out))?;
        assert_eq!(
            lines[at + 1].trim(),
            "LLM phrase, runtime unchecked",
            "{}",
            got.out
        );
        assert!(
            Run::step_lines(&got.out)
                .iter()
                .any(|l| l.starts_with("step 2b \"rotf 2009\": ")),
            "{}",
            got.out
        );
        // The other rows carry no tag.
        assert_eq!(got.out.matches("LLM phrase").count(), 1, "{}", got.out);
        Ok(())
    }

    #[test]
    fn hostile_titles_and_phrases_reach_get_output_neutralised() -> TestResult {
        HOSTILE.set(true);
        let got = run(
            "",
            &["get", "transformers revenge of the fallen in 4k"],
            "",
            false,
            true,
        );
        HOSTILE.set(false);
        let got = got?;
        for (name, text) in [("stdout", &got.out), ("stderr", &got.err)] {
            assert!(!text.contains('\u{1b}'), "ESC in {name}: {text:?}");
            assert!(!text.contains('\u{202e}'), "RLO in {name}: {text:?}");
        }
        // The hostile words are in the progress lines (stderr) and in the summary (stdout).
        for (name, text) in [("stdout", &got.out), ("stderr", &got.err)] {
            assert!(
                text.contains("step 1 \"transformers 31m revenge of the fallen\""),
                "{name}: {text}"
            );
            assert!(text.contains("step 2b \"rotf 31m 2009\""), "{name}: {text}");
        }
        Ok(())
    }
}

#[test]
fn yes_with_auto_and_a_below_bar_set_downloads_nothing_and_gives_one_reason() -> TestResult {
    let o = run_archive_with(
        AUTO_CLEAR,
        &["get", "--yes", "--type", "archive", "tryit rar movie"],
        "",
        false,
    )?;
    assert_eq!(o.code, 2, "{}", o.err);
    assert!(files_under(&o.movies).is_empty());
    let said: Vec<&str> = o
        .out
        .lines()
        .chain(o.err.lines())
        .filter(|l| l.contains("--yes ignored"))
        .collect();
    assert_eq!(said.len(), 1, "{said:?}\n{}\n{}", o.out, o.err);
    assert!(
        said[0].contains("the best pick is below your 1080p bar"),
        "{said:?}"
    );
    assert!(
        o.err
            .contains("refusing to choose without a terminal: pass --pick N"),
        "{}",
        o.err
    );
    Ok(())
}

mod shortlist_view {
    //! `--plain` beats `screen`, and the view model matches the plain prompt's rows.

    use std::sync::Arc;

    use usenaut_core::config::Config;
    use usenaut_core::download::CancelHandle;
    use usenaut_core::get::{Authorisation, Deps, DownloadOverrides, Started, Usenaut};
    use usenaut_core::prefs::VideoPrefs;
    use usenaut_core::secrets::Secrets;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::{
        CLEAR, Farm, Llm, PASS, Seed, Setup, TestResult, UNCLEAR, USER, fixture_with, go,
        printed_rows, run_setup,
    };

    #[test]
    fn plain_beats_screen_and_the_numbered_prompt_downloads_row_2() -> TestResult {
        // `go` sets `screen: true` for a run that passes `--plain`.
        let o = go(
            CLEAR,
            Farm::Serves,
            &["get", "dune part two", "--plain"],
            "2\n",
            true,
        )?;
        assert_eq!(o.code, 0, "{}", o.err);
        assert!(
            o.out.contains("Pick 1-"),
            "the numbered prompt ran: {}",
            o.out
        );
        let rows = printed_rows(&o.out)?;
        assert_eq!(rows.len(), 3, "{}", o.out);
        let (_, _, name, size) = &rows[1];
        let ext = &name[name.rfind('.').ok_or("no extension")?..];
        let line = o.saved_line().ok_or("no saved line")?;
        assert!(
            line.contains(&format!("Dune Part Two (2024){ext} ({size} bytes)")),
            "row 2 ({name}) should be fetched: {line}"
        );
        Ok(())
    }

    /// A single-movie session on the unscaled fixture, with `kebab_as` as the first row's group.
    fn session(kebab_as: &str) -> Result<usenaut_core::get::Session, Box<dyn std::error::Error>> {
        session_with(kebab_as, None)
    }

    /// As [`session`], with an LLM that answers the ranking question with `advice`.
    fn session_with(
        kebab_as: &str,
        advice: Option<serde_json::Value>,
    ) -> Result<usenaut_core::get::Session, Box<dyn std::error::Error>> {
        session_refined(kebab_as, advice, None, None)
    }

    /// As [`session_with`], then refined by `refine` when there is one.
    fn session_refined(
        kebab_as: &str,
        advice: Option<serde_json::Value>,
        refine: Option<&str>,
        prefs: Option<&str>,
    ) -> Result<usenaut_core::get::Session, Box<dyn std::error::Error>> {
        session_titled("dune part two", kebab_as, advice, refine, prefs)
    }

    /// As [`session_refined`], for a request that typed `title`.
    fn session_titled(
        title: &str,
        kebab_as: &str,
        advice: Option<serde_json::Value>,
        refine: Option<&str>,
        prefs: Option<&str>,
    ) -> Result<usenaut_core::get::Session, Box<dyn std::error::Error>> {
        let rt = tokio::runtime::Runtime::new()?;
        let server = rt.block_on(MockServer::start());
        let (page, _) = fixture_with(&server.uri(), 1, Some(kebab_as))?;
        rt.block_on(
            Mock::given(method("GET"))
                .and(path("/2.0/search/solr-search/advanced"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html"))
                .mount(&server),
        );
        // The LLM is asked only when no row wins clearly.
        let with_llm = advice.is_some();
        let margin = if with_llm { UNCLEAR } else { CLEAR };
        if let Some(advice) = advice {
            rt.block_on(
                Mock::given(method("POST"))
                    .and(path("/v1/chat/completions"))
                    .respond_with(move |r: &wiremock::Request| {
                        let sent: serde_json::Value =
                            serde_json::from_slice(&r.body).unwrap_or_default();
                        if sent["response_format"]["json_schema"]["name"].as_str() == Some("advice")
                        {
                            ResponseTemplate::new(200).set_body_json(
                                serde_json::json!({"choices": [{"finish_reason": "stop",
                                    "message": {"role": "assistant", "content": advice.to_string()}}]}),
                            )
                        } else {
                            ResponseTemplate::new(500)
                        }
                    })
                    .mount(&server),
            );
        }
        let cfg = tempfile::tempdir()?;
        let dir = cfg.path().join("usenaut");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join("config.toml"),
            format!(
                "[easynews]\nbase_url = \"{0}\"\n[llm]\nbase_url = \"{0}/v1\"\n[metadata]\ntvmaze_base_url = \"{0}\"\n[downloads]\ntv = \"{1}/tv\"\nmovies = \"{1}/m\"\n{margin}",
                server.uri(),
                cfg.path().display()
            ),
        )?;
        let env = |k: &str| match k {
            "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
            "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
            _ => None,
        };
        let config = Config::load(&dir)?;
        let llm: Option<Arc<dyn usenaut_core::llm::LlmClient>> = if with_llm {
            Some(Arc::new(usenaut_core::llm::OpenAiCompatible::new(
                &config.llm,
            )?))
        } else {
            None
        };
        if let Some(prefs) = prefs {
            std::fs::create_dir_all(dir.join("prefs"))?;
            std::fs::write(dir.join("prefs/video.toml"), prefs)?;
        }
        let secrets = Secrets::load(&dir, &env)?;
        let deps = Deps::production(
            &config,
            &secrets.easynews,
            None,
            std::path::PathBuf::new(),
            DownloadOverrides {
                bytes_per_sec: None,
                cancel: CancelHandle::new(),
            },
            llm,
        )?;
        let app = Usenaut::new(config, secrets, VideoPrefs::load(&dir)?, deps);
        let started = rt.block_on(app.start_get(title, Authorisation::Asked, Arc::new(|_| {})))?;
        let Started::Single(session) = started else {
            return Err("expected a single session".into());
        };
        let mut session = *session;
        if let Some(text) = refine {
            rt.block_on(app.act(
                &mut session,
                usenaut_core::get::Action::Refine(text.to_owned()),
                Arc::new(|_| {}),
            ))?;
        }
        Ok(session)
    }

    #[test]
    fn at_a_terminal_pick_skips_the_screen_and_downloads_that_row_in_process() -> TestResult {
        // `go` sets `screen: true` for a run that passes `--pick`, as for `--plain`.
        let o = go(
            CLEAR,
            Farm::Serves,
            &["get", "dune part two", "--pick", "2"],
            "",
            true,
        )?;
        assert_eq!(o.code, 0, "{}", o.err);
        assert!(!o.err.contains("cannot use the terminal"), "{}", o.err);
        let rows = printed_rows(&o.out)?;
        assert_eq!(rows.len(), 3, "{}", o.out);
        let (_, _, name, size) = &rows[1];
        let ext = &name[name.rfind('.').ok_or("no extension")?..];
        let line = o.saved_line().ok_or("no saved line")?;
        assert!(
            line.contains(&format!("Dune Part Two (2024){ext} ({size} bytes)")),
            "row 2 ({name}) should be fetched: {line}"
        );
        Ok(())
    }

    #[test]
    fn the_dock_facts_use_the_tokens_of_the_shortlist_row() -> TestResult {
        let session = session("")?;
        let model = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "");
        for (i, row) in model.rows.iter().enumerate() {
            assert_eq!(
                usenaut_cli::cmd::get::dock_facts(&session, i),
                Some(format!(
                    "★ {} · {} · {} · {} · {}",
                    row.score, row.resolution, row.codec, row.source, row.size
                )),
                "row {i}"
            );
        }
        assert_eq!(
            usenaut_cli::cmd::get::dock_facts(&session, model.rows.len()),
            None
        );
        Ok(())
    }

    #[test]
    fn hostile_names_and_banners_reach_the_model_as_question_marks() -> TestResult {
        // U+202E (a bidi override) and ESC in the name; JSON escapes keep the fixture valid.
        let mut session = session("-Ke\\u202ebab\\u001bX")?;
        session.banners.push("ban\u{202e}ner".to_owned());
        let model = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "");
        let names: Vec<&str> = model.rows.iter().map(|r| r.name.as_str()).collect();
        assert!(
            names.iter().any(|n| n.contains("Ke?bab?X")),
            "name cells: {names:?}"
        );
        for r in &model.rows {
            assert!(!r.name.contains(['\u{202e}', '\u{1b}']), "{}", r.name);
            assert!(!r.group.contains(['\u{202e}', '\u{1b}']), "{}", r.group);
        }
        assert!(
            model.banners.iter().any(|b| b == "ban?ner"),
            "{:?}",
            model.banners
        );
        Ok(())
    }

    #[test]
    fn the_model_carries_the_dropped_rows_their_reasons_and_the_counts() -> TestResult {
        // The refine drops the 2160p Kebab row, whose name holds U+202E and ESC.
        let session = session_refined("-Ke\\u202ebab\\u001bX", None, Some("no 2160p"), None)?;
        let model = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "");
        assert_eq!(model.dropped, session.dropped().len());
        assert_eq!(model.dropped_rows.len(), model.dropped);
        let counts: Vec<(String, usize)> = session.dropped_reasons();
        assert_eq!(model.dropped_reasons, counts);
        let kebab = model
            .dropped_rows
            .iter()
            .find(|r| r.name.contains("Ke?bab?X"))
            .ok_or("the dropped Kebab row")?;
        assert!(kebab.reasons.iter().any(|r| r == "excluded by request"));
        for row in &model.dropped_rows {
            assert!(!row.name.contains(['\u{202e}', '\u{1b}']), "{}", row.name);
        }
        // Each is named as the same row of the ranking: name and extension.
        for (view, dropped) in model.dropped_rows.iter().zip(session.dropped()) {
            let c = &dropped.candidate;
            assert!(view.name.starts_with(&c.row.name[..4]), "{}", view.name);
            if c.archive.is_none() {
                assert!(view.name.ends_with(&c.row.extension), "{}", view.name);
            }
            assert_eq!(view.reasons, dropped.reasons);
        }
        Ok(())
    }

    #[test]
    fn a_wanted_language_code_with_a_bidi_override_reaches_the_dropped_reasons_cleaned()
    -> TestResult {
        // An unknown code stands for itself in `no <code> audio`, so prefs text can reach it.
        let session = session_refined(
            "-Kebab",
            None,
            None,
            Some("[language]\naudio = [\"x\\u202ey\"]\n"),
        )?;
        assert!(
            session
                .dropped_reasons()
                .iter()
                .any(|(r, _)| r.contains('\u{202e}')),
            "the raw reason holds the override: {:?}",
            session.dropped_reasons()
        );
        let model = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "");
        assert!(
            model
                .dropped_reasons
                .iter()
                .any(|(r, _)| r == "no x?y audio"),
            "{:?}",
            model.dropped_reasons
        );
        assert!(
            model
                .dropped_rows
                .iter()
                .any(|d| d.reasons.iter().any(|r| r == "no x?y audio")),
            "{:?}",
            model.dropped_rows
        );
        for (r, _) in &model.dropped_reasons {
            assert!(!r.contains('\u{202e}'), "{r}");
        }
        for d in &model.dropped_rows {
            assert!(d.reasons.iter().all(|r| !r.contains('\u{202e}')));
        }
        Ok(())
    }

    #[test]
    fn the_model_carries_each_rows_parts_size_bar_and_star_and_the_headers_numbers() -> TestResult {
        let session = session("-Kebab")?;
        let model = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "dune part two");
        assert_eq!(model.command, "get \"dune part two\"");
        let report = session.bar_report();
        assert_eq!(model.bar, report.bar.to_string());
        assert_eq!((model.met, model.of), (report.met, report.of));
        assert_eq!(model.good_4k, report.good_4k.len());
        assert!(model.of > 0, "the fixture ranks something");
        let bar = report.bar;
        let grades = session.grades();
        assert_eq!(model.rows.len(), session.shortlist.len());
        for (i, (row, scored)) in model.rows.iter().zip(&session.shortlist).enumerate() {
            let parts: Vec<(&str, i32)> = row
                .parts
                .iter()
                .map(|p| (p.component.as_str(), p.points))
                .collect();
            let want: Vec<(&str, i32)> = scored
                .parts
                .iter()
                .map(|p| (p.component.as_str(), p.points))
                .collect();
            assert!(!want.is_empty(), "row {i} has parts");
            assert_eq!(parts, want, "parts {i}");
            for (view, part) in row.parts.iter().zip(&scored.parts) {
                assert_eq!(view.detail, part.detail, "detail {i}");
            }
            assert_eq!(row.size_bytes, scored.candidate.row.raw_size, "size {i}");
            let gib = scored.candidate.row.raw_size as f64 / (1u64 << 30) as f64;
            assert_eq!(row.size, format!("{gib:.1} GiB"), "size text {i}");
            assert_eq!(row.meets_bar, grades[i].meets(bar), "meets {i}");
            assert_eq!(row.preselected, session.preselected == Some(i), "star {i}");
        }
        assert!(model.rows.iter().any(|r| r.meets_bar));
        assert_eq!(
            model.rows.iter().filter(|r| r.preselected).count(),
            usize::from(session.preselected.is_some())
        );
        Ok(())
    }

    #[test]
    fn every_text_the_model_takes_from_the_session_is_made_printable() -> TestResult {
        let mut session = session("-Ke\\u202ebab\\u001bX")?;
        session.banners.push("ban\u{202e}ner".to_owned());
        session.shortlist[0].parts[0].component = "co\u{202e}mp".to_owned();
        session.shortlist[0].parts[0].detail = "de\u{202e}tail".to_owned();
        session.shortlist[1].candidate.row.extension = ".ex\u{202e}t".to_owned();
        let model = usenaut_cli::cmd::get::shortlist_model(
            &session,
            None,
            Some("sta\u{202e}tus".to_owned()),
            "ty\u{202e}ped",
        );
        let hostile = |s: &str| s.contains(['\u{202e}', '\u{1b}']);
        for row in &model.rows {
            for text in [
                &row.name,
                &row.resolution,
                &row.codec,
                &row.source,
                &row.group,
            ] {
                assert!(!hostile(text), "{text}");
            }
            for part in &row.parts {
                assert!(
                    !hostile(&part.component) && !hostile(&part.detail),
                    "{part:?}"
                );
            }
        }
        assert_eq!(model.rows[0].parts[0].component, "co?mp");
        assert_eq!(model.rows[0].parts[0].detail, "de?tail");
        assert!(
            model.rows[1].name.ends_with(".ex?t"),
            "{}",
            model.rows[1].name
        );
        assert_eq!(model.status.as_deref(), Some("sta?tus"));
        assert_eq!(model.command, "get \"ty?ped\"");
        assert_eq!(model.banners.last().map(String::as_str), Some("ban?ner"));
        for line in model.report.iter() {
            assert!(!hostile(line), "{line}");
        }
        assert!(
            model.report.iter().any(|l| l.contains("Ke?bab")),
            "the report names the hostile release: {:?}",
            model.report
        );
        Ok(())
    }

    #[test]
    fn the_dig_model_names_the_struck_rung_the_dropped_count_and_the_surfaced_row() -> TestResult {
        let session = session("-Kebab")?;
        let model = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "");
        let dig = usenaut_cli::cmd::get::dig_model(&session);
        assert_eq!(dig, model.dig, "the shortlist model carries the same dig");
        let struck: Vec<&str> = dig
            .rungs
            .iter()
            .filter(|r| r.state == usenaut_cli::tui::RungState::Struck)
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(struck, ["1"], "row 1 came from the title: {:?}", dig.rungs);
        assert!(!session.dropped().is_empty(), "the fixture drops rows");
        assert_eq!(dig.dropped, session.dropped().len());
        let first = &model.rows[0];
        assert_eq!(
            dig.surfaced,
            Some((
                first.name.clone(),
                session.shortlist[0].score,
                format!("{} · {} · {}", first.resolution, first.codec, first.size),
            ))
        );
        assert!(session.shortlist[0].score > 0 && !first.name.is_empty());
        let report = session.bar_report();
        assert_eq!(
            (dig.ranked, dig.met, dig.good_4k),
            (report.of, report.met, report.good_4k.len())
        );
        assert_eq!(dig.bar, report.bar.to_string());
        Ok(())
    }

    #[test]
    fn the_dig_carries_each_step_query_and_a_typed_title_never_puts_a_control_character_in_one()
    -> TestResult {
        // Core's `query_text`/`normalise_title` splits every rung's query on each
        // non-alphanumeric character, so the override and the escape never reach a step
        // query; `printable_steps`'s unit test covers the cleaning itself.
        let session = session_titled("dune\u{202e} part\u{1b} two", "-Kebab", None, None, None)?;
        let queries: Vec<&str> = session
            .steps()
            .iter()
            .filter_map(|s| s.query.as_deref())
            .collect();
        assert!(!queries.is_empty());
        assert!(queries.iter().all(|q| !q.contains(['\u{202e}', '\u{1b}'])));
        let dig = usenaut_cli::cmd::get::dig_model(&session);
        let drawn: Vec<&str> = dig
            .rungs
            .iter()
            .flat_map(|r| r.queries.iter().map(|q| q.0.as_str()))
            .collect();
        assert_eq!(drawn, queries);
        Ok(())
    }

    #[test]
    fn the_header_command_is_the_typed_text_quoted_and_made_printable() -> TestResult {
        let session = session("-Kebab")?;
        let model = usenaut_cli::cmd::get::shortlist_model(
            &session,
            None,
            None,
            "dune\u{1b}[2J \u{202e}two",
        );
        assert_eq!(model.command, "get \"dune?[2J ?two\"");
        Ok(())
    }

    #[test]
    fn the_model_carries_the_breakdown_for_the_explained_row_only_the_dig_and_the_status()
    -> TestResult {
        let mut session = session("-Kebab")?;
        session.explanation = Some(vec![
            "  = 51 total\u{1b}[2J".to_owned(),
            "nearest dropped:".to_owned(),
        ]);
        let plain = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "");
        assert!(plain.rows.iter().all(|r| r.breakdown.is_empty()));
        assert_eq!(plain.status, None);
        let model = usenaut_cli::cmd::get::shortlist_model(
            &session,
            Some(1),
            Some("no more candidates".to_owned()),
            "",
        );
        assert_eq!(
            model.rows[1].breakdown,
            ["  = 51 total?[2J", "nearest dropped:"]
        );
        assert!(model.rows[0].breakdown.is_empty() && model.rows[2].breakdown.is_empty());
        assert_eq!(model.status.as_deref(), Some("no more candidates"));
        assert!(!session.steps().is_empty(), "the ladder ran");
        let fired = session.steps().iter().filter(|s| s.query.is_some()).count();
        assert_eq!(model.dig.queries, fired);
        assert!(!model.dig.rungs.is_empty(), "the dig screen has its rungs");
        Ok(())
    }

    #[test]
    fn the_model_carries_each_rows_reason_and_flag_as_the_session_has_them() -> TestResult {
        let advice = serde_json::json!({"picks": [
            {"id": "c2", "reason": "B reason\u{202e}", "suspicious": "fake: DV-only\u{1b}[2J"},
            {"id": "c1", "reason": "A reason", "suspicious": null},
            {"id": "c3", "reason": "C reason", "suspicious": null}
        ]});
        let session = session_with("-Kebab", Some(advice))?;
        let model = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "");
        let printable = |s: &str| s.replace(['\u{202e}', '\u{1b}'], "?");
        assert!(
            (0..3).any(|i| session.suspicious(i).is_some()),
            "the fixture flags a row"
        );
        for (i, row) in model.rows.iter().enumerate() {
            assert_eq!(row.reason, session.reason(i).map(printable), "reason {i}");
            assert_eq!(
                row.suspicious,
                session.suspicious(i).map(printable),
                "flag {i}"
            );
        }
        assert_eq!(
            model.rows.iter().filter(|r| r.reason.is_some()).count(),
            3,
            "{model:?}"
        );
        assert_eq!(
            model.rows.iter().filter(|r| r.suspicious.is_some()).count(),
            1
        );
        Ok(())
    }

    #[test]
    fn each_model_cell_appears_in_order_in_the_plain_line_of_the_same_row() -> TestResult {
        // Unscaled, so every size is a real number of GiB, not `0.0`.
        let plain = run_setup(
            &Setup {
                extra: CLEAR,
                farm: Farm::Serves,
                home: Some("/nonexistent-home"),
                base_host: "127.0.0.1",
                output_is_tty: false,
                seed: Seed::None,
                llm: Llm::Off,
                tmdb: false,
                kebab_as: Some("-Kebab"),
                prefs: None,
            },
            &["get", "dune part two"],
            "s\n",
            true,
        )?;
        let plain_rows: Vec<&str> = plain.out.lines().filter(|l| l.contains(" GiB")).collect();
        assert_eq!(plain_rows.len(), 3, "{}", plain.out);

        let session = session("-Kebab")?;
        let model = usenaut_cli::cmd::get::shortlist_model(&session, None, None, "");
        assert_eq!(model.rows.len(), 3);
        assert_eq!(model.preselected, session.preselected);
        for (i, (row, line)) in model.rows.iter().zip(&plain_rows).enumerate() {
            assert_eq!(row.number, i + 1);
            let mut from = 0;
            for cell in [
                row.name.as_str(),
                row.resolution.as_str(),
                row.codec.as_str(),
                row.source.as_str(),
                row.group.as_str(),
                row.size.as_str(),
            ] {
                assert!(!cell.is_empty(), "row {}: an empty cell", i + 1);
                let at = line[from..]
                    .find(cell)
                    .ok_or_else(|| format!("row {}: {cell:?} not in order in {line:?}", i + 1))?;
                from += at + cell.len();
            }
            assert!(
                line.trim_end().ends_with(&format!("[{}]", row.grade)),
                "grade {:?} in {line:?}",
                row.grade
            );
            assert!(line.contains(&row.score.to_string()));
        }
        assert!(model.report.iter().any(|l| l.contains("meets your")));
        Ok(())
    }
}

mod season_view {
    //! The season screen's model matches the plans the core made.

    use std::sync::Arc;

    use usenaut_cli::tui::season::SeasonModel;
    use usenaut_core::config::Config;
    use usenaut_core::download::CancelHandle;
    use usenaut_core::get::{Authorisation, Deps, DownloadOverrides, Started, Usenaut};
    use usenaut_core::prefs::VideoPrefs;
    use usenaut_core::secrets::Secrets;
    use wiremock::matchers::{method, path, path_regex};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    use super::{PASS, TestResult, USER};

    fn docs(file: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/specs")
            .join(file)
    }

    fn tvmaze_file(name: String) -> ResponseTemplate {
        match std::fs::read(docs(&format!("get/fixtures/tvmaze/{name}"))) {
            Ok(bytes) => ResponseTemplate::new(200).set_body_raw(bytes, "application/json"),
            Err(_) => ResponseTemplate::new(404),
        }
    }

    /// A season session for `babylon 5 s05` against the recorded fixtures, no LLM.
    fn season() -> Result<usenaut_core::get::SeasonSession, Box<dyn std::error::Error>> {
        let rt = tokio::runtime::Runtime::new()?;
        let server = rt.block_on(MockServer::start());
        let uri = server.uri();
        let page =
            std::fs::read_to_string(docs("easynews-api/fixtures/season-babylon5-s05-p1.json"))?;
        let mut page: serde_json::Value = serde_json::from_str(&page)?;
        page["downURL"] = format!("{uri}/dl").into();
        let page = page.to_string();
        let empty = std::fs::read_to_string(docs("easynews-api/fixtures/search-empty.json"))?;
        rt.block_on(async {
            Mock::given(method("GET"))
                .and(path("/2.0/search/solr-search/advanced"))
                .respond_with(move |r: &Request| {
                    let query = r
                        .url
                        .query_pairs()
                        .find(|(k, _)| k == "gps")
                        .map(|(_, v)| v.trim().to_lowercase())
                        .unwrap_or_default();
                    let first = r
                        .url
                        .query_pairs()
                        .find(|(k, _)| k == "pno")
                        .is_none_or(|(_, p)| p == "1");
                    let body = if query == "babylon 5 s05" && first {
                        page.clone()
                    } else {
                        empty.clone()
                    };
                    ResponseTemplate::new(200).set_body_raw(body, "text/html")
                })
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/search/shows"))
                .respond_with(|r: &Request| {
                    let q = r
                        .url
                        .query_pairs()
                        .find(|(k, _)| k == "q")
                        .map(|(_, v)| v.trim().to_lowercase().replace(' ', "-"))
                        .unwrap_or_default();
                    tvmaze_file(format!("search-{q}.json"))
                })
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/shows/\d+/episodes$"))
                .respond_with(|r: &Request| {
                    let id = r.url.path().split('/').nth(2).unwrap_or("");
                    tvmaze_file(format!("show-{id}-episodes.json"))
                })
                .mount(&server)
                .await;
        });
        let cfg = tempfile::tempdir()?;
        let dir = cfg.path().join("usenaut");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join("config.toml"),
            format!(
                "[easynews]\nbase_url = \"{uri}\"\n[metadata]\ntvmaze_base_url = \"{uri}\"\n\
                 [downloads]\ntv = \"{0}/tv\"\nmovies = \"{0}/m\"\n",
                cfg.path().display()
            ),
        )?;
        let env = |k: &str| match k {
            "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
            "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
            _ => None,
        };
        let config = Config::load(&dir)?;
        let secrets = Secrets::load(&dir, &env)?;
        let deps = Deps::production(
            &config,
            &secrets.easynews,
            None,
            std::path::PathBuf::new(),
            DownloadOverrides {
                bytes_per_sec: None,
                cancel: CancelHandle::new(),
            },
            None,
        )?;
        let app = Usenaut::new(config, secrets, VideoPrefs::load(&dir)?, deps);
        let started =
            rt.block_on(app.start_get("babylon 5 s05", Authorisation::Asked, Arc::new(|_| {})))?;
        let Started::Season(season) = started else {
            return Err("expected a season session".into());
        };
        Ok(*season)
    }

    #[test]
    fn each_plan_view_summary_is_the_plans_summary_in_order() -> TestResult {
        let season = season()?;
        assert!(season.plans.len() >= 3, "{:?}", season.plans.len());
        let model = SeasonModel::from_season(&season);
        let want: Vec<&str> = season.plans.iter().map(|p| p.summary.as_str()).collect();
        let got: Vec<&str> = model.plans.iter().map(|p| p.summary.as_str()).collect();
        assert_eq!(got, want);
        assert_eq!(got[0], "22/22 from mmi DVD h264");
        let numbers: Vec<usize> = model.plans.iter().map(|p| p.number).collect();
        assert_eq!(numbers, (1..=want.len()).collect::<Vec<_>>());
        // The first plan has all 22 episodes in order; the summaries carry no `[n ...]` notes.
        let eps: Vec<u32> = model.plans[0].episodes.iter().map(|e| e.episode).collect();
        assert_eq!(eps, (1..=22).collect::<Vec<_>>());
        assert!(
            model.plans[0]
                .episodes
                .iter()
                .all(|e| e.from_primary && !e.name.is_empty())
        );
        assert!(model.plans.iter().all(|p| !p.summary.contains('[')));
        assert!(
            model.plans[1]
                .episodes
                .iter()
                .filter(|e| !e.from_primary)
                .count()
                > 0
        );
        Ok(())
    }

    #[test]
    fn already_have_episodes_are_flagged_and_one_with_no_planned_row_is_listed_in_order()
    -> TestResult {
        let mut season = season()?;
        // History has E09, which the plan also supplies, and E05, which it does not.
        season.plans[0].episodes.retain(|e| e.episode != 5);
        season.plans[0].already_have = vec![5, 9];
        let model = SeasonModel::from_season(&season);
        let eps = &model.plans[0].episodes;
        let numbers: Vec<u32> = eps.iter().map(|e| e.episode).collect();
        assert_eq!(numbers, (1..=22).collect::<Vec<_>>());
        let have: Vec<u32> = eps
            .iter()
            .filter(|e| e.already_have)
            .map(|e| e.episode)
            .collect();
        assert_eq!(have, [5, 9]);
        assert_eq!(eps[4].name, "");
        assert!(eps[4].from_primary);
        assert!(!eps[8].name.is_empty());
        Ok(())
    }
}
