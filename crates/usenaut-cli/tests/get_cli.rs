//! Acceptance tests for G-04, `usenaut get`: `run_with_input` in-process against wiremock
//! standing in for Easynews (search, the first-hop redirect, and the farm). The fixture rows'
//! `rawSize` is divided by 1000 so a body can be served, which moves rows across the size
//! bands: these tests check what `get` does, not which row the ranking puts first.

use std::collections::HashMap;
use std::error::Error;
use std::io::Cursor;
use std::path::PathBuf;

use wiremock::matchers::{method, path, path_regex};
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

struct Outcome {
    code: i32,
    out: String,
    err: String,
    movies: PathBuf,
    /// Requests that reached the first-hop `/dl/` path.
    dl_requests: usize,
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
}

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
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures/movie-dune-part-two.json");
    let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p)?)?;
    json["downURL"] = format!("{uri}/dl").into();
    let mut sizes = HashMap::new();
    for row in json["data"].as_array_mut().ok_or("no rows")? {
        let size = row["rawSize"].as_u64().ok_or("no size")? / SCALE;
        row["rawSize"] = size.into();
        sizes.insert(row["hash"].as_str().ok_or("no hash")?.to_owned(), size);
    }
    Ok((json.to_string(), sizes))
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
    let (page, sizes) = scaled_fixture(&uri)?;
    let farm_base = uri.clone();
    rt.block_on(async {
        Mock::given(method("GET"))
            .and(path("/2.0/search/solr-search/advanced"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html"))
            .mount(&server)
            .await;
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

    let cfg = tempfile::tempdir()?;
    let movies = cfg.path().join("movies");
    std::fs::create_dir_all(cfg.path().join("usenaut"))?;
    std::fs::write(
        cfg.path().join("usenaut/config.toml"),
        format!(
            "[easynews]\nbase_url = \"{}\"\n[downloads]\n{}{extra_config}",
            uri.replace("127.0.0.1", setup.base_host),
            // An `extra_config` that sets `movies` itself replaces the temp directory.
            if extra_config.starts_with("movies") {
                String::new()
            } else {
                format!("movies = \"{}\"\n", movies.display())
            }
        ),
    )?;
    let xdg = cfg.path().to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "HOME" => home.clone(),
        "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
        "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
        _ => None,
    };
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = Cursor::new(input.as_bytes().to_vec());
    let code = usenaut_cli::run_with_terminals(
        &args,
        &env,
        &mut input,
        tty,
        setup.output_is_tty,
        &mut out,
        &mut err,
    );
    let dl_requests = rt
        .block_on(server.received_requests())
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path().starts_with("/dl/"))
        .count();
    drop(server);
    drop(rt);
    Ok(Outcome {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
        movies,
        dl_requests,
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
        format!("[easynews]\nbase_url = \"{}\"\n", server.uri()),
    )?;
    let xdg = cfg.path().to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "HOME" => Some("/nonexistent-home".to_owned()),
        "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
        "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
        _ => None,
    };
    let args: Vec<String> = ["get", "dune part two"].map(str::to_owned).to_vec();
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
    let o = go(
        AUTO_CLEAR,
        Farm::Serves,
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
