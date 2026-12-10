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

struct Outcome {
    code: i32,
    out: String,
    err: String,
}

/// Start a mock Easynews that answers every search with `status` and `body`, then run the
/// CLI in-process against a temp config dir pointing at it.
fn run_search(status: u16, body: String, args: &[&str]) -> Result<Outcome, Box<dyn Error>> {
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
        format!("[easynews]\nbase_url = \"{}\"\n", server.uri()),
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
        &["search", "dune part two"],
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
        &["search", "dune part two"],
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
        &["search", "babylon 5 s03e01"],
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
        &["search", "babylon 5 s03e01"],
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
        &["search", "babylon 5 s05"],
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
