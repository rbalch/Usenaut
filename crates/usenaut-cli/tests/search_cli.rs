//! Acceptance tests for G-01: `usenaut search`, driving `run` in-process against wiremock.

use std::error::Error;
use std::path::PathBuf;

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;

const PASS: &str = "pw-SENTINEL";
const USER: &str = "user-SENTINEL";
const KEBAB: &str = "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab.mkv";

fn fixture(name: &str) -> Result<String, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

/// A fixture captured while planning `hard-to-find`.
fn hard_fixture(name: &str) -> Result<String, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/hard-to-find/fixtures")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

struct Outcome {
    code: i32,
    out: String,
    err: String,
}

/// Start a mock Easynews that answers every search with `status` and `body`, then run the
/// CLI in-process against a temp config dir pointing at it.
fn run_search(status: u16, body: String, args: &[&str]) -> Result<Outcome, Box<dyn Error>> {
    run_search_with(status, body, args, "", None)
}

/// As `run_search`, with extra `config.toml` text and an optional `prefs/video.toml`.
fn run_search_with(
    status: u16,
    body: String,
    args: &[&str],
    extra_config: &str,
    video_prefs: Option<&str>,
) -> Result<Outcome, Box<dyn Error>> {
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/2.0/search/solr-search/advanced"))
            .respond_with(ResponseTemplate::new(status).set_body_raw(body, "text/html"))
            .mount(&server)
            .await;
        server
    });
    let cfg = tempfile::tempdir()?;
    std::fs::create_dir_all(cfg.path().join("usenaut"))?;
    std::fs::write(
        cfg.path().join("usenaut/config.toml"),
        format!(
            "[easynews]\nbase_url = \"{}\"\n{extra_config}",
            server.uri()
        ),
    )?;
    if let Some(prefs) = video_prefs {
        std::fs::create_dir_all(cfg.path().join("usenaut/prefs"))?;
        std::fs::write(cfg.path().join("usenaut/prefs/video.toml"), prefs)?;
    }
    let xdg = cfg.path().to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
        "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
        _ => None,
    };
    // None of these tests is about the LLM: nothing may ask one.
    let mut args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    args.push("--no-llm".to_owned());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run(&args, &env, &mut out, &mut err);
    drop(server);
    drop(rt);
    Ok(Outcome {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
    })
}

#[test]
fn search_prints_46_numbered_rows_and_a_footer() -> TestResult {
    let o = run_search(
        200,
        fixture("movie-dune-part-two.json")?,
        &["search", "dune part two", "--raw"],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let lines: Vec<&str> = o.out.lines().collect();
    assert_eq!(
        lines.last().copied(),
        Some("46 rows (page 1 of 1)"),
        "{}",
        o.out
    );
    let rows = &lines[..lines.len() - 1];
    assert_eq!(rows.len(), 46, "{}", o.out);
    for (i, line) in rows.iter().enumerate() {
        let first = line.split_whitespace().next();
        assert_eq!(first, Some((i + 1).to_string().as_str()), "{line}");
    }
    let kebab = rows.iter().find(|l| l.contains(KEBAB)).ok_or("kebab row")?;
    assert!(kebab.contains("23.0 GiB"), "{kebab}");
    assert!(kebab.contains("3840×1608"), "{kebab}");
    assert!(kebab.contains("HEVC"), "{kebab}");
    assert!(kebab.trim_end().ends_with("eng"), "{kebab}");
    assert!(o.err.is_empty(), "{}", o.err);
    Ok(())
}

#[test]
fn search_with_no_results_says_so() -> TestResult {
    let o = run_search(
        200,
        fixture("search-empty.json")?,
        &["search", "nothing", "like", "this"],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    assert_eq!(o.out.trim(), "no results");
    Ok(())
}

#[test]
fn a_401_exits_1_with_one_clean_stderr_line() -> TestResult {
    let o = run_search(401, String::new(), &["search", "dune part two"])?;
    assert_eq!(o.code, 1);
    assert!(o.out.is_empty(), "{}", o.out);
    assert_eq!(o.err.trim_end().lines().count(), 1, "{}", o.err);
    assert!(!o.err.contains(USER) && !o.err.contains(PASS), "{}", o.err);
    Ok(())
}

#[test]
fn a_200_that_is_not_search_json_is_an_error_not_no_results() -> TestResult {
    for body in ["{}", r#"{"error":"Too many requests"}"#] {
        let o = run_search(200, body.to_owned(), &["search", "x"])?;
        assert_eq!(o.code, 1, "{body}");
        assert!(o.out.is_empty(), "{}", o.out);
        assert_eq!(o.err.trim_end().lines().count(), 1, "{}", o.err);
        assert!(!o.err.contains("Too many"), "{}", o.err);
    }
    Ok(())
}

#[test]
fn missing_credentials_is_one_error_line_and_exit_1() -> TestResult {
    let cfg = tempfile::tempdir()?;
    let xdg = cfg.path().to_string_lossy().into_owned();
    let env = move |k: &str| (k == "XDG_CONFIG_HOME").then(|| xdg.clone());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let args = vec!["search".to_owned(), "x".to_owned()];
    let code = usenaut_cli::run(&args, &env, &mut out, &mut err);
    let err = String::from_utf8(err)?;
    assert_eq!(code, 1);
    assert_eq!(err.trim_end().lines().count(), 1, "{err}");
    assert!(err.contains("secrets.toml"), "{err}");
    Ok(())
}

#[test]
fn version_flag_still_works() -> TestResult {
    let env = |_: &str| None;
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run(&["--version".to_owned()], &env, &mut out, &mut err);
    assert_eq!(code, 0);
    assert!(String::from_utf8(out)?.starts_with("usenaut "));
    Ok(())
}

// --- G-02: the parsed-name columns ----------------------------------------------------------

#[test]
fn the_kebab_row_shows_its_parsed_columns_and_a_blank_season_episode() -> TestResult {
    let o = run_search(
        200,
        fixture("movie-dune-part-two.json")?,
        &["search", "dune part two", "--raw"],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let kebab = o
        .out
        .lines()
        .find(|l| l.contains(KEBAB))
        .ok_or("kebab row")?;
    // name, then res, codec, source, hdr, lang, group and a blank SxxEyy, then the raw columns.
    assert!(
        kebab.contains(&format!(
            "{KEBAB}  2160p  hevc  web-dl  dv  -  kebab    23.0 GiB"
        )),
        "{kebab}"
    );
    // G-01's raw columns are still there, after the new ones.
    assert!(
        kebab.contains("3840×1608") && kebab.trim_end().ends_with("eng"),
        "{kebab}"
    );
    Ok(())
}

#[test]
fn a_tv_row_shows_season_episode_and_parsed_tags() -> TestResult {
    let o = run_search(
        200,
        fixture("tv-babylon5-s03e01.json")?,
        &["search", "babylon 5 s03e01", "--raw"],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let row = o
        .out
        .lines()
        .find(|l| l.contains("Babylon.5.S03E01.1080p.BluRay.x264-BORDURE.mkv"))
        .ok_or("bordure row")?;
    assert!(
        row.contains(
            "Babylon.5.S03E01.1080p.BluRay.x264-BORDURE.mkv  1080p  h264  bluray  -  -  bordure  S03E01  "
        ),
        "{row}"
    );
    Ok(())
}

#[test]
fn a_bare_name_still_prints_with_dashes_and_its_season_episode() -> TestResult {
    let o = run_search(
        200,
        fixture("tv-babylon5-s03e01.json")?,
        &["search", "babylon 5 s03e01", "--raw"],
    )?;
    let bare = o
        .out
        .lines()
        .find(|l| l.contains("Babylon 5 S03E01.mp4"))
        .ok_or("a bare row")?;
    assert!(
        bare.contains("Babylon 5 S03E01.mp4  -  -  -  -  -  -  S03E01  "),
        "{bare}"
    );
    Ok(())
}

#[test]
fn season_packs_and_lone_episodes_fill_the_season_episode_column() -> TestResult {
    let o = run_search(
        200,
        fixture("season-babylon5-s05-p1.json")?,
        &["search", "babylon 5 s05", "--raw"],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let pack = o
        .out
        .lines()
        .find(|l| l.contains("Babylon.5.S05.1080p.WEBRip.x265-RARBG"))
        .ok_or("pack row")?;
    assert!(
        pack.contains("  1080p  hevc  webrip  -  -  rarbg  S05  "),
        "{pack}"
    );
    let lone = o
        .out
        .lines()
        .find(|l| l.contains("E01.Preview.avi"))
        .ok_or("lone episode row")?;
    assert!(
        lone.contains("E01.Preview.avi  -  -  -  -  -  -  E01  "),
        "{lone}"
    );
    Ok(())
}

// --- G-03: ranked output --------------------------------------------------------------------

/// The ranked rows of `out`: each starts with its rank number and is followed by its
/// breakdown lines (indented, signed) when `--why` was given.
fn ranked_rows(out: &str) -> Vec<&str> {
    out.lines()
        .filter(|l| {
            !l.contains(" ranked, ")
                && l.split_whitespace()
                    .next()
                    .is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect()
}

/// The score column of a ranked row: after the rank number and an optional `★`.
fn row_score(line: &str) -> Result<i32, Box<dyn Error>> {
    let mut words = line.split_whitespace();
    words.next();
    let mut next = words.next().ok_or("score column")?;
    if next == "★" {
        next = words.next().ok_or("score column")?;
    }
    Ok(next.parse()?)
}

fn dune(args: &[&str]) -> Result<Outcome, Box<dyn Error>> {
    run_search(200, fixture("movie-dune-part-two.json")?, args)
}

#[test]
fn search_ranks_and_lists_kebab_first_with_a_star_and_a_score() -> TestResult {
    let o = dune(&["search", "dune part two"])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let rows = ranked_rows(&o.out);
    assert_eq!(rows.len(), 3, "{}", o.out);
    assert!(rows[0].starts_with("  1"), "{}", rows[0]);
    assert!(rows[0].contains(KEBAB), "{}", rows[0]);
    assert!(rows[0].contains('★'), "{}", rows[0]);
    assert!(row_score(rows[0])? > row_score(rows[1])?, "{}", o.out);
    assert!(
        rows[1..].iter().all(|r| !r.contains('★')),
        "only #1 gets a star: {}",
        o.out
    );
    // Nothing the filter dropped is listed without --dropped.
    assert!(!o.out.contains("sample"), "{}", o.out);
    assert!(
        o.out
            .trim_end()
            .ends_with("3 ranked, 43 dropped (page 1 of 1)"),
        "{}",
        o.out
    );
    Ok(())
}

#[test]
fn no_star_when_the_winner_is_not_clear() -> TestResult {
    let o = run_search_with(
        200,
        fixture("movie-dune-part-two.json")?,
        &["search", "dune part two"],
        "[behaviour]\nclear_winner_margin = 1000.0\n",
        None,
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    assert!(!o.out.contains('★'), "{}", o.out);
    assert!(ranked_rows(&o.out)[0].contains(KEBAB), "{}", o.out);
    Ok(())
}

#[test]
fn why_prints_a_breakdown_whose_numbers_sum_to_the_score() -> TestResult {
    let o = dune(&["search", "dune part two", "--why"])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let lines: Vec<&str> = o.out.lines().collect();
    let mut checked = 0;
    for (i, line) in lines.iter().enumerate() {
        if !ranked_rows(line).is_empty() {
            let score = row_score(line)?;
            let parts: Vec<&&str> = lines[i + 1..]
                .iter()
                .take_while(|l| l.starts_with(' ') && l.trim_start().starts_with(['+', '-', '=']))
                .collect();
            let sum: i32 = parts
                .iter()
                .filter(|l| !l.trim_start().starts_with('='))
                .map(|l| {
                    l.split_whitespace()
                        .next()
                        .and_then(|n| n.parse::<i32>().ok())
                        .ok_or("signed number")
                })
                .sum::<Result<i32, _>>()?;
            assert_eq!(sum, score, "{line}\n{parts:?}");
            let total = parts.last().ok_or("a total line")?.trim_start();
            assert!(total.starts_with(&format!("= {score}")), "{total}");
            checked += 1;
        }
    }
    assert_eq!(checked, 3, "{}", o.out);
    assert!(o.out.contains("+40 resolution 2160p"), "{}", o.out);
    assert!(o.out.contains("-40 hdr DV, no fallback"), "{}", o.out);
    Ok(())
}

#[test]
fn dropped_lists_the_filtered_rows_with_comma_joined_reasons() -> TestResult {
    let o = dune(&["search", "dune part two", "--dropped"])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let (ranked, dropped) = o
        .out
        .split_once("dropped")
        .ok_or("a dropped section after the ranked rows")?;
    assert!(ranked.contains(KEBAB), "{}", o.out);
    assert!(!ranked.contains("sample"), "{ranked}");
    assert!(dropped.contains("sample, no English audio"), "{dropped}");
    assert!(dropped.contains("blocked source ts"), "{dropped}");
    assert!(dropped.contains("title mismatch"), "{dropped}");
    assert!(!dropped.contains(KEBAB), "{dropped}");
    Ok(())
}

#[test]
fn raw_keeps_the_unranked_output_and_so_does_type_audio() -> TestResult {
    let raw = dune(&["search", "dune part two", "--raw"])?;
    assert!(raw.out.contains("46 rows (page 1 of 1)"), "{}", raw.out);
    assert!(!raw.out.contains('★'), "{}", raw.out);
    let audio = run_search(
        200,
        fixture("audio-radiohead.json")?,
        &["search", "radiohead", "--type", "audio"],
    )?;
    assert_eq!(audio.code, 0, "stderr: {}", audio.err);
    assert!(audio.out.contains(" rows (page 1 of "), "{}", audio.out);
    assert!(!audio.out.contains("ranked"), "{}", audio.out);
    Ok(())
}

#[test]
fn the_users_prefs_file_drives_the_ranking() -> TestResult {
    let o = run_search_with(
        200,
        fixture("movie-dune-part-two.json")?,
        &["search", "dune part two"],
        "",
        Some("[quality]\nresolutions = [\"1080p\", \"2160p\", \"720p\"]\n"),
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    assert!(ranked_rows(&o.out)[0].contains("ildragonero2"), "{}", o.out);
    Ok(())
}

#[test]
fn a_season_request_ranks_the_season_and_a_bad_prefs_file_is_one_error_line() -> TestResult {
    let o = run_search(
        200,
        fixture("season-babylon5-s05-p1.json")?,
        &["search", "babylon 5 s05"],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let rows = ranked_rows(&o.out);
    assert!(!rows.is_empty(), "{}", o.out);
    assert!(rows.iter().all(|r| r.contains("S05")), "{}", o.out);
    assert!(
        rows.iter().any(|r| r.contains("RARBG")),
        "the S05 pack: {}",
        o.out
    );
    let bad = run_search_with(
        200,
        fixture("movie-dune-part-two.json")?,
        &["search", "dune part two"],
        "",
        Some("[weights]\nbitrate = 1\n"),
    )?;
    assert_eq!(bad.code, 1);
    assert_eq!(bad.err.trim_end().lines().count(), 1, "{}", bad.err);
    assert!(bad.err.contains("bitrate"), "{}", bad.err);
    Ok(())
}

#[test]
fn ranked_rows_show_the_merged_resolution_like_why_does() -> TestResult {
    let o = dune(&["search", "dune part two", "--why"])?;
    let avi = o
        .out
        .lines()
        .find(|l| l.contains("Dune - Part two.avi"))
        .ok_or("the avi row")?;
    assert!(avi.contains("  720p  "), "{avi}");
    assert!(o.out.contains("+13 resolution 720p"), "{}", o.out);
    Ok(())
}

// ---- G-07: the LLM as an adviser ----

const ASKING: &str = "asking the LLM…";

/// What the `[llm]` of a run is.
enum Llm {
    /// A port nothing listens on.
    Closed,
    /// A canned LLM on the mock server: the answers to a `request` and an `advice` call.
    Serves {
        request: Option<serde_json::Value>,
        advice: Option<serde_json::Value>,
    },
}

struct LlmOutcome {
    out: Outcome,
    /// The `gps` of every search request, in order.
    queries: Vec<String>,
    llm_requests: usize,
}

fn run_search_llm(
    llm: Llm,
    args: &[&str],
    extra_config: &str,
) -> Result<LlmOutcome, Box<dyn Error>> {
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/2.0/search/solr-search/advanced"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(fixture("movie-dune-part-two.json").unwrap_or_default(), "text/html"),
            )
            .mount(&server)
            .await;
        if let Llm::Serves { request, advice } = &llm {
            let (request, advice) = (request.clone(), advice.clone());
            Mock::given(method("POST"))
                .and(path("/v1/chat/completions"))
                .respond_with(move |r: &wiremock::Request| {
                    let sent: serde_json::Value =
                        serde_json::from_slice(&r.body).unwrap_or_default();
                    let canned = match sent["response_format"]["json_schema"]["name"].as_str() {
                        Some("request") => request.clone(),
                        Some("advice") => advice.clone(),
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
        server
    });
    let llm_url = match &llm {
        Llm::Serves { .. } => format!("{}/v1", server.uri()),
        Llm::Closed => {
            let closed = std::net::TcpListener::bind("127.0.0.1:0")?;
            format!("http://127.0.0.1:{}/v1", closed.local_addr()?.port())
        }
    };
    let cfg = tempfile::tempdir()?;
    std::fs::create_dir_all(cfg.path().join("usenaut"))?;
    std::fs::write(
        cfg.path().join("usenaut/config.toml"),
        format!(
            "[easynews]\nbase_url = \"{}\"\n[llm]\nbase_url = \"{llm_url}\"\n{extra_config}",
            server.uri()
        ),
    )?;
    let xdg = cfg.path().to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "USENAUT_EASYNEWS_USER" => Some(USER.to_owned()),
        "USENAUT_EASYNEWS_PASS" => Some(PASS.to_owned()),
        _ => None,
    };
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run(&args, &env, &mut out, &mut err);
    let received = rt.block_on(server.received_requests()).unwrap_or_default();
    let queries = received
        .iter()
        .filter(|r| r.url.path().ends_with("/advanced"))
        .map(|r| {
            r.url
                .query_pairs()
                .find(|(k, _)| k == "gps")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default()
        })
        .collect();
    let llm_requests = received
        .iter()
        .filter(|r| r.url.path().ends_with("/chat/completions"))
        .count();
    drop(server);
    drop(rt);
    Ok(LlmOutcome {
        out: Outcome {
            code,
            out: String::from_utf8(out)?,
            err: String::from_utf8(err)?,
        },
        queries,
        llm_requests,
    })
}

#[test]
fn an_llm_that_read_the_clause_drops_the_rows_it_excludes_and_the_clause_is_never_searched()
-> TestResult {
    let request = serde_json::json!({"kind": "Movie", "title": "dune part two",
        "latest_season": false, "overrides": {"exclude_resolutions": ["2160p"],
        "max_resolution": null, "max_size_gb": null}});
    let llm = Llm::Serves {
        request: Some(request),
        advice: None,
    };
    let got = run_search_llm(
        llm,
        &["search", "dune part two but not 4k", "--dropped"],
        "",
    )?;
    let o = &got.out;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(got.queries, ["dune part two"]);
    assert!(o.err.contains(ASKING), "{}", o.err);
    assert!(!o.out.contains("LLM offline"));
    let (ranked, dropped) = o.out.split_once("dropped:").ok_or("no dropped section")?;
    assert!(!ranked.contains("Kebab"), "{}", o.out);
    let kebab = dropped
        .lines()
        .find(|l| l.contains("Kebab"))
        .ok_or("Kebab is not under dropped:")?;
    assert!(kebab.contains("excluded by request"), "{kebab}");
    Ok(())
}

#[test]
fn near_ties_show_the_llms_reason_under_each_advised_row_in_its_order() -> TestResult {
    let advice = serde_json::json!({"picks": [
        {"id": "c2", "reason": "B reason"},
        {"id": "c1", "reason": "A reason\u{1b}[2J"}
    ]});
    let llm = Llm::Serves {
        request: None,
        advice: Some(advice),
    };
    let cfg = "[behaviour]\nclear_winner_margin = 20.0\n";
    let got = run_search_llm(llm, &["search", "dune part two"], cfg)?;
    let o = &got.out;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(got.llm_requests, 1);
    assert!(o.err.contains(ASKING), "{}", o.err);
    let lines: Vec<&str> = o.out.lines().collect();
    assert!(lines[0].contains("ildragonero2"), "{}", o.out);
    assert_eq!(lines[1], "      LLM: B reason");
    assert!(lines[2].contains("Kebab"), "{}", o.out);
    assert_eq!(lines[3], "      LLM: A reason?[2J");
    assert!(!lines[4].contains("LLM:"), "{}", o.out);
    assert!(
        !o.out.contains('★'),
        "advice never makes a clear winner: {}",
        o.out
    );
    Ok(())
}

#[test]
fn with_the_llm_down_the_banner_leads_and_the_rule_order_stands() -> TestResult {
    let got = run_search_llm(Llm::Closed, &["search", "dune part two but not 4k"], "")?;
    let o = &got.out;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(
        o.out.lines().next(),
        Some("LLM offline: rule-based ranking (ignored: \"but not 4k\")")
    );
    assert_eq!(got.queries, ["dune part two"]);
    assert_eq!(
        o.err.lines().filter(|l| *l == ASKING).count(),
        1,
        "{}",
        o.err
    );
    assert!(
        o.out.contains("★"),
        "Kebab is a clear winner by rules: {}",
        o.out
    );
    Ok(())
}

#[test]
fn no_llm_asks_nothing_and_reports_the_ignored_clause_on_stderr() -> TestResult {
    let llm = Llm::Serves {
        request: None,
        advice: None,
    };
    let got = run_search_llm(llm, &["search", "dune part two but not 4k", "--no-llm"], "")?;
    let o = &got.out;
    assert_eq!(o.code, 0, "{}", o.err);
    assert_eq!(got.llm_requests, 0);
    assert!(
        o.err.lines().any(|l| l == "ignored: but not 4k"),
        "{}",
        o.err
    );
    assert!(!o.out.contains("LLM") && !o.err.contains(ASKING));
    assert_eq!(got.queries, ["dune part two"]);
    Ok(())
}

#[test]
fn raw_searches_the_text_as_typed_and_never_asks_an_llm() -> TestResult {
    let llm = Llm::Serves {
        request: None,
        advice: None,
    };
    let got = run_search_llm(llm, &["search", "dune part two but not 4k", "--raw"], "")?;
    assert_eq!(got.out.code, 0, "{}", got.out.err);
    assert_eq!(got.queries, ["dune part two but not 4k"]);
    assert_eq!(got.llm_requests, 0);
    assert!(got.out.err.is_empty(), "{}", got.out.err);
    Ok(())
}

// ---- HTF-01: the quality bar ----

fn transformers(args: &[&str]) -> Result<Outcome, Box<dyn Error>> {
    run_search(200, hard_fixture("movie-transformers-rotf.json")?, args)
}

#[test]
fn each_ranked_row_ends_with_its_grade_in_brackets() -> TestResult {
    let o = transformers(&["search", "transformers revenge of the fallen"])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let rows = ranked_rows(&o.out);
    assert_eq!(rows.len(), 2, "{}", o.out);
    for row in &rows {
        assert!(row.ends_with("  [below 720p]"), "{row}");
        assert!(row.contains("8ballrips"), "{row}");
    }
    let dune = dune(&["search", "dune part two"])?;
    let rows = ranked_rows(&dune.out);
    assert_eq!(rows.len(), 3, "{}", dune.out);
    assert!(
        rows[0].contains(KEBAB) && rows[0].ends_with("  [2160p]"),
        "{}",
        rows[0]
    );
    assert!(rows[1].ends_with("  [1080p]"), "{}", rows[1]);
    assert!(rows[2].ends_with("  [720p]"), "{}", rows[2]);
    Ok(())
}

#[test]
fn the_report_follows_the_rows_and_comes_before_dropped() -> TestResult {
    let o = transformers(&["search", "transformers revenge of the fallen", "--dropped"])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let lines: Vec<&str> = o.out.lines().collect();
    let at = |needle: &str| lines.iter().position(|l| l.contains(needle));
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
    assert_eq!(at("dropped:"), Some(last_row + 3), "{}", o.out);
    assert!(
        lines.last().is_some_and(|l| l.contains(" ranked, ")),
        "{}",
        o.out
    );
    Ok(())
}

#[test]
fn the_default_report_says_nothing_meets_the_1080p_bar_and_there_is_no_good_4k() -> TestResult {
    let o = transformers(&["search", "transformers revenge of the fallen"])?;
    assert!(o.out.contains("nothing meets your 1080p bar"), "{}", o.out);
    assert!(o.out.contains("good 4K: none"), "{}", o.out);
    let o = transformers(&[
        "search",
        "transformers revenge of the fallen",
        "--bar",
        "720p",
    ])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    assert!(o.out.contains("nothing meets your 720p bar"), "{}", o.out);
    assert!(!o.out.contains("1080p bar"), "{}", o.out);
    Ok(())
}

#[test]
fn dune_reports_two_of_three_at_1080p_and_names_its_best_4k() -> TestResult {
    let o = dune(&["search", "dune part two"])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    assert!(o.out.contains("meets your 1080p bar: 2 of 3"), "{}", o.out);
    assert!(
        o.out
            .lines()
            .any(|l| l == format!("good 4K: 1 (best: {})", KEBAB.trim_end_matches(".mkv"))),
        "{}",
        o.out
    );
    Ok(())
}

#[test]
fn in_4k_raises_the_bar_and_the_flag_beats_the_words() -> TestResult {
    let o = dune(&["search", "dune part two in 4k"])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    assert_eq!(ranked_rows(&o.out).len(), 3, "{}", o.out);
    assert!(o.out.contains("meets your 2160p bar: 1 of 3"), "{}", o.out);
    let o = dune(&["search", "dune part two", "--bar", "2160p"])?;
    assert!(o.out.contains("meets your 2160p bar: 1 of 3"), "{}", o.out);
    let o = dune(&["search", "dune part two in 4k", "--bar", "720p"])?;
    assert!(o.out.contains("meets your 720p bar: 3 of 3"), "{}", o.out);
    Ok(())
}

#[test]
fn a_bar_in_the_prefs_is_the_default() -> TestResult {
    let o = run_search_with(
        200,
        fixture("movie-dune-part-two.json")?,
        &["search", "dune part two"],
        "",
        Some("[bar]\nmovies = \"2160p\"\n"),
    )?;
    assert!(o.out.contains("meets your 2160p bar: 1 of 3"), "{}", o.out);
    Ok(())
}

#[test]
fn a_bad_bar_or_one_with_rows_printed_as_found_is_a_usage_error() -> TestResult {
    for args in [
        &["search", "dune part two", "--bar", "4k"][..],
        &["search", "dune part two", "--bar", "1080p", "--raw"],
        &[
            "search",
            "dune part two",
            "--bar",
            "1080p",
            "--type",
            "audio",
        ],
    ] {
        let o = dune(args)?;
        assert_eq!(o.code, 2, "{args:?}: {} {}", o.out, o.err);
        assert!(o.out.is_empty(), "{args:?}: {}", o.out);
        assert!(o.err.contains("--bar"), "{args:?}: {}", o.err);
    }
    // `--type video` is the default, said out loud.
    let o = dune(&[
        "search",
        "dune part two",
        "--bar",
        "1080p",
        "--type",
        "video",
    ])?;
    assert_eq!(o.code, 0, "{}", o.err);
    Ok(())
}

#[test]
fn a_release_name_in_the_report_is_printed_neutralised() -> TestResult {
    let body = fixture("movie-dune-part-two.json")?.replace("-Kebab", "-Keb\\u202eab");
    let o = run_search(200, body, &["search", "dune part two"])?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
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

// --- HTF-03: RAR sets ---

#[test]
fn archive_search_prints_one_line_per_set_with_volumes_and_a_grade() -> TestResult {
    let o = run_search(
        200,
        hard_fixture("archive-transformers-2-2009-p1.json")?,
        &["search", "--type", "archive", "transformers 2 2009"],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let set_lines: Vec<&str> = o.out.lines().filter(|l| l.contains(" vols")).collect();
    assert!(!set_lines.is_empty(), "{}", o.out);
    for line in &set_lines {
        assert!(line.trim_end().ends_with(']'), "{line}");
        assert!(line.contains("  ["), "{line}");
    }
    // A set is named by its set name, never by one of its volumes.
    assert!(!o.out.contains(".part001"), "{}", o.out);
    // Archive rows say 0 x 0; that is not a resolution to print.
    assert!(!set_lines.iter().any(|l| l.contains("0×0")), "{}", o.out);
    // HTF-01's report lines follow the rows.
    assert!(o.out.contains("bar"), "{}", o.out);
    Ok(())
}

#[test]
fn archive_search_dropped_lists_dropped_sets_then_skipped_rows() -> TestResult {
    let o = run_search(
        200,
        hard_fixture("archive-transformers-2-2009-p1.json")?,
        &[
            "search",
            "--type",
            "archive",
            "--dropped",
            "transformers 2 2009",
        ],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let at = o.out.find("dropped:").ok_or("a dropped: section")?;
    let section = &o.out[at..];
    assert!(section.contains("not a RAR volume"), "{section}");
    assert!(
        section.contains("passworded") || section.contains("title mismatch"),
        "{section}"
    );
    let first_skipped = section.find("not a RAR volume").ok_or("skipped")?;
    let last_set_reason = section.rfind("title mismatch").unwrap_or(0);
    assert!(last_set_reason < first_skipped, "{section}");
    assert!(!section.contains(".part0"), "{section}");
    Ok(())
}

#[test]
fn raw_archive_search_prints_the_volume_rows() -> TestResult {
    let o = run_search(
        200,
        hard_fixture("archive-transformers-2-2009-p1.json")?,
        &[
            "search",
            "--type",
            "archive",
            "--raw",
            "transformers 2 2009",
        ],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    assert_eq!(o.out.lines().count(), 251, "{}", o.out);
    assert!(o.out.contains("250 rows (page 1 of 21)"), "{}", o.out);
    assert!(!o.out.contains(" vols"), "{}", o.out);
    Ok(())
}

/// A page of archive rows as Easynews sends them: `(fn, extension, subject)` per row, every row
/// with `vcodec` `NONE` and an `alangs` no real row has, so a printed line shows if they leak.
fn archive_page(rows: &[(&str, &str, &str)]) -> Result<String, Box<dyn Error>> {
    let mut page: serde_json::Value =
        serde_json::from_str(&hard_fixture("archive-transformers-2-2009-p1.json")?)?;
    let template = page["data"][0].clone();
    let data: Vec<serde_json::Value> = rows
        .iter()
        .enumerate()
        .map(|(i, (name, ext, subject))| {
            let mut r = template.clone();
            r["hash"] = format!("hash{i}").into();
            r["fn"] = (*name).into();
            r["extension"] = (*ext).into();
            r["subject"] = (*subject).into();
            r["rawSize"] = 3_000_000_000_u64.into();
            r["alangs"] = serde_json::json!(["zzq"]);
            r["vcodec"] = "NONE".into();
            r
        })
        .collect();
    page["returned"] = data.len().into();
    page["data"] = data.into();
    Ok(page.to_string())
}

#[test]
fn a_set_prints_and_drops_by_its_set_name_never_by_a_volume() -> TestResult {
    let body = archive_page(&[
        (
            "Transformer2_1080_2009",
            ".rar",
            "HD_esp[001/193] - \"Transformer2_1080_2009.rar\" yEnc",
        ),
        (
            "Transformer2_1080_2009",
            ".r00",
            "HD_esp[002/193] - \"Transformer2_1080_2009.r00\" yEnc",
        ),
        (
            "transformers 2.part001",
            ".rar",
            "\"transformers 2.part001.rar\" yEnc",
        ),
        (
            "transformers 2.part002",
            ".rar",
            "\"transformers 2.part002.rar\" yEnc",
        ),
        (
            "transformers 2.part003",
            ".rar",
            "\"transformers 2.part003.rar\" yEnc",
        ),
        (
            "Transformers 2 Die Rache German.part001",
            ".rar",
            "\"x.rar\" yEnc",
        ),
        (
            "Transformers 2 Die Rache German.part002",
            ".rar",
            "\"x.rar\" yEnc",
        ),
        ("Transformers 2 la Revanche", ".zip", "\"x.zip\" yEnc"),
    ])?;
    let o = run_search(
        200,
        body,
        &[
            "search",
            "--type",
            "archive",
            "--dropped",
            "transformers 2 2009",
        ],
    )?;
    assert_eq!(o.code, 0, "stderr: {}", o.err);
    let lines: Vec<&str> = o.out.lines().collect();
    let has = |line: &str| lines.contains(&line);
    assert!(
        has("    Transformer2_1080_2009  [no English audio, title mismatch]"),
        "{}",
        o.out
    );
    assert!(
        has("    Transformers 2 Die Rache German  [no English audio]"),
        "{}",
        o.out
    );
    assert!(
        has("    Transformers 2 la Revanche.zip  [not a RAR volume]"),
        "{}",
        o.out
    );
    let ranked: Vec<&&str> = lines.iter().filter(|l| l.contains(" vols")).collect();
    assert_eq!(ranked.len(), 1, "{}", o.out);
    let line = ranked[0];
    assert!(line.contains("  transformers 2  "), "{line}");
    assert!(line.contains("  3 vols  ["), "{line}");
    // Nothing of a volume or of the archive rows' own columns shows on the set's line.
    for leaked in ["part001", ".rar", "NONE", "zzq", "0×0"] {
        assert!(!line.contains(leaked), "{leaked}: {line}");
    }
    assert!(!o.out.contains("part002"), "{}", o.out);
    Ok(())
}
