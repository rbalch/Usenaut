//! Acceptance tests for HTF-05: `usenaut indexer search`, driving `run` in-process against
//! wiremock stand-ins for NZBGeek and Easynews. Nothing here reaches either real service.

use std::error::Error;
use std::path::PathBuf;

use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;

const KEY: &str = "indexer-key-SENTINEL";
const PCOK_MAIN: &str = "HBNvLQJagDTSiGjmYZzE66Emwyxjiy6I.mkv";
const FIRST_TITLE: &str =
    "Transformers.Revenge.of.the.Fallen.2009.UHD.BluRay.2160p.DDP.5.1.DV.HDR.x265-hallowed";
const BAD_KEY_TEXT: &str = "NZBGeek refused the API key (Account Flagged - Logon To View Reason)";

fn nzbgeek_fixture(name: &str) -> Result<String, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../usenaut-core/tests/fixtures/nzbgeek")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

fn easynews_fixture(name: &str) -> Result<String, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

fn on_easynews_fixture(name: &str) -> Result<String, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/hard-to-find/fixtures/on-easynews")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

struct Outcome {
    code: i32,
    out: String,
    err: String,
    /// The `t=get` requests NZBGeek's stand-in received.
    gets: usize,
    /// The `gps` of each Easynews search received.
    easynews_searches: Vec<String>,
}

fn xml(body: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "application/xml")
}

/// Which Easynews answer the stand-in gives.
#[derive(Clone, Copy)]
enum Easynews {
    Rows,
    /// The hand-made page holding one exact match for the PCOK name.
    ExactPage,
    Empty,
    /// HTTP 500.
    Broken,
}

struct Setup {
    /// What `t=movie` answers (an XML body).
    movie: String,
    /// What every `t=get` answers.
    get: String,
    key: Option<&'static str>,
    easynews: Easynews,
    /// A guid whose `t=get` answers an error document instead of `get`.
    failing_guid: Option<&'static str>,
}

impl Setup {
    fn healthy() -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            movie: nzbgeek_fixture("movie-tt1055369.xml")?,
            get: nzbgeek_fixture("nzb-a59d15-pcok-1080p.nzb")?,
            key: Some(KEY),
            easynews: Easynews::Rows,
            failing_guid: None,
        })
    }
}

fn run(setup: &Setup, args: &[&str]) -> Result<Outcome, Box<dyn Error>> {
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("t", "movie"))
            .respond_with(xml(setup.movie.clone()))
            .mount(&server)
            .await;
        if let Some(guid) = setup.failing_guid {
            Mock::given(method("GET"))
                .and(path("/api"))
                .and(query_param("t", "get"))
                .and(query_param("id", guid))
                .respond_with(xml(
                    r#"<error code="300" description="release removed"/>"#.to_owned()
                ))
                .mount(&server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("t", "get"))
            .respond_with(xml(setup.get.clone()))
            .mount(&server)
            .await;
        let reply = match setup.easynews {
            Easynews::Rows => ResponseTemplate::new(200).set_body_raw(
                easynews_fixture("movie-dune-part-two.json")?,
                "application/json",
            ),
            Easynews::ExactPage => ResponseTemplate::new(200)
                .set_body_raw(on_easynews_fixture("page.json")?, "application/json"),
            Easynews::Empty => ResponseTemplate::new(200)
                .set_body_raw(easynews_fixture("search-empty.json")?, "application/json"),
            Easynews::Broken => ResponseTemplate::new(500),
        };
        Mock::given(method("GET"))
            .and(path("/2.0/search/solr-search/advanced"))
            .respond_with(reply)
            .mount(&server)
            .await;
        Ok::<_, Box<dyn Error>>(server)
    })?;
    let cfg = tempfile::tempdir()?;
    std::fs::create_dir_all(cfg.path().join("usenaut"))?;
    std::fs::write(
        cfg.path().join("usenaut/config.toml"),
        format!(
            "[easynews]\nbase_url = \"{0}\"\n[indexer]\nbase_url = \"{0}\"\n",
            server.uri()
        ),
    )?;
    let xdg = cfg.path().to_string_lossy().into_owned();
    let key = setup.key;
    let env = move |k: &str| match k {
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        "USENAUT_EASYNEWS_USER" => Some("user-SENTINEL".to_owned()),
        "USENAUT_EASYNEWS_PASS" => Some("pw-SENTINEL".to_owned()),
        "USENAUT_INDEXER_API_KEY" => key.map(str::to_owned),
        _ => None,
    };
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run(&args, &env, &mut out, &mut err);
    let received = rt
        .block_on(server.received_requests())
        .ok_or("the mock server is not recording")?;
    let gets = received
        .iter()
        .filter(|r| r.url.query_pairs().any(|(k, v)| k == "t" && v == "get"))
        .count();
    let easynews_searches = received
        .iter()
        .filter(|r| r.url.path().ends_with("/solr-search/advanced"))
        .filter_map(|r| {
            r.url
                .query_pairs()
                .find(|(k, _)| k == "gps")
                .map(|(_, v)| v.into_owned())
        })
        .collect();
    drop(server);
    drop(rt);
    Ok(Outcome {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
        gets,
        easynews_searches,
    })
}

#[test]
fn search_by_imdb_prints_one_line_per_release_and_nothing_else() -> TestResult {
    let o = run(
        &Setup::healthy()?,
        &["indexer", "search", "--imdb", "tt1055369"],
    )?;
    assert_eq!(o.code, 0, "err: {}", o.err);
    let lines: Vec<&str> = o.out.lines().collect();
    assert_eq!(lines.len(), 100, "{}", o.out);
    assert!(lines[0].contains(FIRST_TITLE), "{}", lines[0]);
    assert!(lines[0].contains("19.2 GiB"), "{}", lines[0]);
    assert_eq!(o.gets, 0, "no NZB is fetched without --files");
    assert!(!o.out.contains(KEY) && !o.err.contains(KEY));
    Ok(())
}

#[test]
fn a_title_search_asks_by_text_and_prints_the_same_kind_of_lines() -> TestResult {
    let o = run(
        &Setup {
            movie: nzbgeek_fixture("movie-q-transformers-revenge-of-the-fallen.xml")?,
            ..Setup::healthy()?
        },
        &["indexer", "search", "transformers", "revenge of the fallen"],
    )?;
    assert_eq!(o.code, 0, "err: {}", o.err);
    assert_eq!(o.out.lines().count(), 100, "{}", o.out);
    Ok(())
}

#[test]
fn the_extended_fields_show_runtime_languages_and_a_nonzero_password() -> TestResult {
    let o = run(
        &Setup {
            movie: nzbgeek_fixture("movie-tt1055369-extended.xml")?,
            ..Setup::healthy()?
        },
        &["indexer", "search", "--imdb", "tt1055369"],
    )?;
    assert_eq!(o.code, 0, "err: {}", o.err);
    let first = o.out.lines().next().ok_or("no output")?;
    assert!(first.contains("149"), "{first}");
    assert!(first.contains("English"), "{first}");
    assert!(
        !first.contains("password="),
        "password 0 is not shown: {first}"
    );
    assert!(o.out.lines().any(|l| l.contains("password=2")), "{}", o.out);
    Ok(())
}

#[test]
fn a_hostile_title_is_printed_through_printable() -> TestResult {
    let movie = r#"<?xml version="1.0"?><rss version="2.0" xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/"><channel><item><title>Evil&#x202E;Film</title><newznab:attr name="guid" value="abc"/><newznab:attr name="size" value="1073741824"/></item></channel></rss>"#;
    let o = run(
        &Setup {
            movie: movie.to_owned(),
            ..Setup::healthy()?
        },
        &["indexer", "search", "--imdb", "tt1055369"],
    )?;
    assert_eq!(o.code, 0, "err: {}", o.err);
    assert!(o.out.contains("Evil?Film"), "{:?}", o.out);
    assert!(!o.out.contains('\u{202e}'));
    Ok(())
}

#[test]
fn files_2_prints_the_files_of_the_first_two_releases_largest_first() -> TestResult {
    let o = run(
        &Setup::healthy()?,
        &["indexer", "search", "--imdb", "tt1055369", "--files", "2"],
    )?;
    assert_eq!(o.code, 0, "err: {}", o.err);
    assert_eq!(o.gets, 2, "exactly two NZBs are fetched");
    let lines: Vec<&str> = o.out.lines().collect();
    // 100 releases plus 8 files under each of the first two.
    assert_eq!(lines.len(), 100 + 16, "{}", o.out);
    assert!(lines[0].contains(FIRST_TITLE), "{}", lines[0]);
    assert!(
        lines[1].starts_with(' '),
        "files are indented: {:?}",
        lines[1]
    );
    assert!(
        lines[1].contains(PCOK_MAIN),
        "largest first: {:?}",
        lines[1]
    );
    assert!(lines[1].contains("GiB"), "with its size: {:?}", lines[1]);
    assert!(
        !lines[9].starts_with(' '),
        "the second release follows the eight files"
    );
    assert!(lines[10].contains(PCOK_MAIN), "{:?}", lines[10]);
    assert!(
        !lines[18].starts_with(' '),
        "no files under the third release"
    );
    assert!(!o.out.contains(KEY) && !o.err.contains(KEY));
    Ok(())
}

#[test]
fn files_help_says_each_nzb_counts_as_a_grab() -> TestResult {
    let o = run(&Setup::healthy()?, &["indexer", "search", "--help"])?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("grab"), "{}", o.out);
    Ok(())
}

#[test]
fn on_easynews_without_files_is_a_usage_error() -> TestResult {
    let o = run(
        &Setup::healthy()?,
        &["indexer", "search", "--imdb", "tt1055369", "--on-easynews"],
    )?;
    assert_eq!(o.code, 2, "out: {}\nerr: {}", o.out, o.err);
    assert!(o.err.contains("--files"), "{}", o.err);
    assert!(o.out.is_empty(), "{}", o.out);
    assert_eq!(o.gets, 0);
    Ok(())
}

#[test]
fn a_search_needs_a_title_or_an_imdb_id() -> TestResult {
    let o = run(&Setup::healthy()?, &["indexer", "search"])?;
    assert_eq!(o.code, 2, "out: {}\nerr: {}", o.out, o.err);
    Ok(())
}

#[test]
fn on_easynews_says_no_with_the_counts_when_no_row_is_an_exact_match() -> TestResult {
    let o = run(
        &Setup::healthy()?,
        &[
            "indexer",
            "search",
            "--imdb",
            "tt1055369",
            "--files",
            "1",
            "--on-easynews",
        ],
    )?;
    assert_eq!(o.code, 0, "err: {}", o.err);
    assert!(
        o.out
            .lines()
            .any(|l| l.trim() == "on Easynews: no (0 exact of 46 rows)"),
        "{}",
        o.out
    );
    assert_eq!(
        o.easynews_searches,
        vec!["HBNvLQJagDTSiGjmYZzE66Emwyxjiy6I"],
        "the largest file's name without its extension"
    );
    Ok(())
}

#[test]
fn on_easynews_says_yes_and_names_the_exact_row() -> TestResult {
    let o = run(
        &Setup {
            easynews: Easynews::ExactPage,
            ..Setup::healthy()?
        },
        &[
            "indexer",
            "search",
            "--imdb",
            "tt1055369",
            "--files",
            "1",
            "--on-easynews",
        ],
    )?;
    assert_eq!(o.code, 0, "err: {}", o.err);
    let lines: Vec<&str> = o.out.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.trim() == "on Easynews: yes (1 exact in the first 4 of 9 rows)")
        .ok_or_else(|| format!("no yes line in {}", o.out))?;
    let next = lines.get(at + 1).ok_or("no line after the yes line")?;
    assert!(next.starts_with("        "), "indented under it: {next:?}");
    assert!(
        next.contains("hbnvlqjagdtsigjmyzze66emwyxjiy6i.mkv"),
        "{next:?}"
    );
    assert!(
        !lines.get(at + 2).is_some_and(|l| l.contains("sample")),
        "only the exact row is listed: {}",
        o.out
    );
    Ok(())
}

#[test]
fn on_easynews_says_no_when_easynews_has_nothing() -> TestResult {
    let o = run(
        &Setup {
            easynews: Easynews::Empty,
            ..Setup::healthy()?
        },
        &[
            "indexer",
            "search",
            "--imdb",
            "tt1055369",
            "--files",
            "1",
            "--on-easynews",
        ],
    )?;
    assert_eq!(o.code, 0, "err: {}", o.err);
    assert!(
        o.out.lines().any(|l| l.trim() == "on Easynews: no"),
        "{}",
        o.out
    );
    Ok(())
}

#[test]
fn no_key_names_the_table_and_the_variable_and_exits_1() -> TestResult {
    let o = run(
        &Setup {
            key: None,
            ..Setup::healthy()?
        },
        &["indexer", "search", "--imdb", "tt1055369"],
    )?;
    assert_eq!(o.code, 1, "out: {}", o.out);
    assert!(o.err.contains("[indexer] api_key"), "{}", o.err);
    assert!(o.err.contains("USENAUT_INDEXER_API_KEY"), "{}", o.err);
    assert!(o.out.is_empty(), "{}", o.out);
    Ok(())
}

#[test]
fn the_bad_key_answer_is_the_refusal_text_and_exit_1_without_the_key() -> TestResult {
    let o = run(
        &Setup {
            movie: nzbgeek_fixture("error-bad-key.xml")?,
            ..Setup::healthy()?
        },
        &["indexer", "search", "--imdb", "tt1055369"],
    )?;
    assert_eq!(o.code, 1, "out: {}", o.out);
    assert!(o.err.contains(BAD_KEY_TEXT), "{}", o.err);
    assert!(!o.err.contains(KEY) && !o.out.contains(KEY));
    Ok(())
}

#[test]
fn on_easynews_with_files_0_is_a_usage_error_too() -> TestResult {
    let o = run(
        &Setup::healthy()?,
        &[
            "indexer",
            "search",
            "--imdb",
            "tt1055369",
            "--files",
            "0",
            "--on-easynews",
        ],
    )?;
    assert_eq!(o.code, 2, "out: {}\nerr: {}", o.out, o.err);
    assert!(o.err.contains("--files"), "{}", o.err);
    assert!(o.out.is_empty(), "{}", o.out);
    assert_eq!(o.gets, 0);
    Ok(())
}

#[test]
fn one_failed_nzb_fetch_is_shown_under_its_release_and_the_rest_go_on() -> TestResult {
    let o = run(
        &Setup {
            failing_guid: Some("55f50e68ec0ee40aeb993a730c903fdb"),
            ..Setup::healthy()?
        },
        &["indexer", "search", "--imdb", "tt1055369", "--files", "2"],
    )?;
    assert_eq!(o.code, 1, "a failed fetch is still a failure: {}", o.out);
    assert_eq!(o.gets, 2, "the second NZB is still fetched");
    let lines: Vec<&str> = o.out.lines().collect();
    assert!(lines[0].contains(FIRST_TITLE), "{}", lines[0]);
    assert!(
        lines[1].starts_with("    files: ")
            && lines[1].contains("NZBGeek error 300: release removed"),
        "{:?}",
        lines[1]
    );
    assert!(
        !lines[2].starts_with(' '),
        "the second release follows: {:?}",
        lines[2]
    );
    assert!(
        lines[3].contains(PCOK_MAIN),
        "its files are listed: {:?}",
        lines[3]
    );
    assert_eq!(lines.len(), 100 + 1 + 8, "{}", o.out);
    assert!(o.err.contains("1 release"), "{}", o.err);
    assert!(!o.out.contains(KEY) && !o.err.contains(KEY));
    Ok(())
}

#[test]
fn a_failed_easynews_check_is_shown_and_makes_the_run_fail() -> TestResult {
    let o = run(
        &Setup {
            easynews: Easynews::Broken,
            ..Setup::healthy()?
        },
        &[
            "indexer",
            "search",
            "--imdb",
            "tt1055369",
            "--files",
            "1",
            "--on-easynews",
        ],
    )?;
    assert_eq!(o.code, 1, "out: {}", o.out);
    assert!(
        o.out
            .lines()
            .any(|l| l.starts_with("    on Easynews: ") && l.contains("500")),
        "{}",
        o.out
    );
    assert!(o.err.contains("1 release"), "{}", o.err);
    assert!(
        o.out.lines().any(|l| l.contains(PCOK_MAIN)),
        "files still listed"
    );
    assert!(!o.out.contains(KEY) && !o.err.contains(KEY));
    Ok(())
}
