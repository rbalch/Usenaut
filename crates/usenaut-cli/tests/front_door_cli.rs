//! Acceptance tests for the bare command and listings, with fixture-backed services.

mod support;

use std::error::Error;
use std::path::{Path, PathBuf};

use serde_json::Value;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;
const DUNE: &str = "dune part two";
const SEASON: &str = "babylon 5 s05";
const NAMES: [&str; 3] = [
    "Dune - Part two.avi",
    "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab.mkv",
    "Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-ildragonero2.mkv",
];

fn fixture(name: &str) -> Result<Value, Box<dyn Error>> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    Ok(serde_json::from_slice(&std::fs::read(file)?)?)
}

struct Rig {
    rt: tokio::runtime::Runtime,
    server: MockServer,
    tmp: tempfile::TempDir,
    /// Fixture row filename and its own distinct size after scaling.
    sizes: Vec<(String, u64)>,
}

impl Rig {
    fn new(raw: bool, without_home: bool) -> Result<Self, Box<dyn Error>> {
        let rt = tokio::runtime::Runtime::new()?;
        let server = rt.block_on(MockServer::start());
        let tmp = tempfile::tempdir()?;
        let uri = server.uri();
        let config = tmp.path().join("usenaut");
        std::fs::create_dir(&config)?;
        let dest = if without_home {
            "~/Downloads".to_owned()
        } else {
            tmp.path().display().to_string()
        };
        std::fs::write(
            config.join("config.toml"),
            format!(
                "[easynews]\nbase_url = \"{uri}\"\n[metadata]\ntvmaze_base_url = \"{uri}\"\n                 [behaviour]\nmax_choices = 2\n[downloads]\nmovies = \"{dest}/movies\"\ntv = \"{dest}/tv\"\n"
            ),
        )?;
        let mut movie = fixture("movie-dune-part-two.json")?;
        movie["downURL"] = format!("{uri}/dl").into();
        let mut sizes = Vec::new();
        let mut hashes = Vec::new();
        if !raw {
            let rows = movie["data"].as_array_mut().ok_or("no Dune rows")?;
            rows.retain(|row| NAMES.iter().any(|name| *name == full_name(row)));
            assert_eq!(rows.len(), NAMES.len());
            for row in rows {
                let size = row["rawSize"].as_u64().ok_or("no row size")? / 1_000_000;
                row["rawSize"] = size.into();
                sizes.push((full_name(row), size));
                hashes.push((row["hash"].as_str().ok_or("no row hash")?.to_owned(), size));
            }
        }
        let season = fixture("season-babylon5-s05-p1.json")?;
        let empty = fixture("search-empty.json")?;
        rt.block_on(async {
            support::mount_tvmaze(&server).await;
            for (title, page) in [(DUNE, movie), (SEASON, season)] {
                Mock::given(method("GET"))
                    .and(path("/2.0/search/solr-search/advanced"))
                    .and(move |request: &Request| {
                        let params = request.url.query_pairs();
                        params
                            .clone()
                            .any(|(k, v)| k == "gps" && v.eq_ignore_ascii_case(title))
                            && !params.clone().any(|(k, v)| k == "pno" && v != "1")
                    })
                    .respond_with(
                        ResponseTemplate::new(200).set_body_raw(page.to_string(), "text/html"),
                    )
                    .mount(&server)
                    .await;
            }
            Mock::given(method("GET"))
                .and(path("/2.0/search/solr-search/advanced"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_raw(empty.to_string(), "text/html"),
                )
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex("^/dl/"))
                .respond_with(move |request: &Request| {
                    ResponseTemplate::new(302)
                        .insert_header("Location", format!("{uri}/farm{}", request.url.path()))
                })
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex("^/farm/dl/"))
                .respond_with(move |request: &Request| {
                    hashes
                        .iter()
                        .find(|(hash, _)| request.url.path().contains(hash))
                        .map_or_else(
                            || ResponseTemplate::new(404),
                            |(_, size)| {
                                ResponseTemplate::new(200).set_body_bytes(vec![42; *size as usize])
                            },
                        )
                })
                .mount(&server)
                .await;
        });
        Ok(Self {
            rt,
            server,
            tmp,
            sizes,
        })
    }

    fn run(
        &self,
        args: &[&str],
        with_input: bool,
        without_home: bool,
    ) -> Result<Output, Box<dyn Error>> {
        let env = |k: &str| match k {
            "XDG_CONFIG_HOME" => Some(self.tmp.path().display().to_string()),
            "XDG_DATA_HOME" if !without_home => {
                Some(self.tmp.path().join("data").display().to_string())
            }
            "HOME" if !without_home => Some(self.tmp.path().display().to_string()),
            "USENAUT_EASYNEWS_USER" | "USENAUT_EASYNEWS_PASS" => Some("fixture".to_owned()),
            _ => None,
        };
        invoke(args, with_input, &env)
    }

    fn assert_no_downloads(&self) -> TestResult {
        let requests = self
            .rt
            .block_on(self.server.received_requests())
            .ok_or("no recorded requests")?;
        assert!(
            !requests
                .iter()
                .any(|request| request.url.path().starts_with("/dl/"))
        );
        Ok(())
    }
}

fn full_name(row: &Value) -> String {
    format!(
        "{}{}",
        row["fn"].as_str().unwrap_or_default(),
        row["extension"].as_str().unwrap_or_default()
    )
}

struct Output {
    code: i32,
    out: String,
    err: String,
}

fn invoke(
    args: &[&str],
    with_input: bool,
    env: usenaut_core::paths::EnvLookup<'_>,
) -> Result<Output, Box<dyn Error>> {
    let args: Vec<_> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = if with_input {
        usenaut_cli::run_with_input(&args, env, &mut std::io::empty(), false, &mut out, &mut err)
    } else {
        usenaut_cli::run(&args, env, &mut out, &mut err)
    };
    Ok(Output {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
    })
}

fn row_names(out: &str) -> Vec<&str> {
    out.lines()
        .filter(|line| {
            line.contains(" GiB ")
                && line
                    .trim_start()
                    .starts_with(|ch: char| ch.is_ascii_digit())
        })
        .filter_map(|line| NAMES.iter().copied().find(|name| line.contains(name)))
        .collect()
}

#[test]
fn list_starts_with_the_get_shortlist_then_prints_the_rest() -> TestResult {
    let rig = Rig::new(false, false)?;
    let list = rig.run(&["--list", "--no-llm", DUNE], false, false)?;
    let get = rig.run(&["get", "--no-llm", DUNE], true, false)?;
    assert_eq!(list.code, 0, "{}", list.err);
    assert_eq!(get.code, 2, "{}", get.err);
    let listed = row_names(&list.out);
    let offered = row_names(&get.out);
    assert_eq!(offered.len(), 2, "{}", get.out);
    assert_eq!(listed.len(), 3, "{}", list.out);
    assert_eq!(listed[..2], offered);
    let footer = list.out.lines().last().ok_or("missing footer")?;
    let (ranked, rest) = footer.split_once(" ranked, ").ok_or(footer)?;
    let (dropped, pages) = rest.split_once(" dropped (page 1 of ").ok_or(footer)?;
    assert_eq!(ranked.parse::<usize>()?, 3);
    assert!(dropped.parse::<usize>().is_ok());
    assert!(pages.strip_suffix(')').ok_or(footer)?.parse::<u32>()? >= 1);
    rig.assert_no_downloads()
}

fn plan_lines(out: &str) -> Vec<&str> {
    out.lines()
        .filter(|line| {
            line.trim_start().split_once("  ").is_some_and(|(n, rest)| {
                n.parse::<usize>().is_ok()
                    && rest.split_once(" from ").is_some_and(|(coverage, _)| {
                        coverage.split_once('/').is_some_and(|(found, aired)| {
                            found.parse::<u32>().is_ok() && aired.parse::<u32>().is_ok()
                        })
                    })
            })
        })
        .collect()
}

#[test]
fn list_prints_the_get_plans_with_explanations_and_no_download() -> TestResult {
    let rig = Rig::new(false, false)?;
    let list = rig.run(&["--list", "--no-llm", SEASON], false, false)?;
    let get = rig.run(&["get", "--no-llm", SEASON], true, false)?;
    assert_eq!(list.code, 0, "{}", list.err);
    let listed = plan_lines(&list.out);
    assert!(!listed.is_empty(), "{}", list.out);
    assert_eq!(listed, plan_lines(&get.out));
    for line in listed {
        let next = list
            .out
            .lines()
            .skip_while(|other| *other != line)
            .nth(1)
            .ok_or("missing explanation")?;
        assert!(next.starts_with("      "), "{next}");
    }
    rig.assert_no_downloads()
}

#[test]
fn search_is_a_season_listing_alias() -> TestResult {
    let rig = Rig::new(false, false)?;
    let list = rig.run(&["--list", "--no-llm", SEASON], false, false)?;
    let search = rig.run(&["search", "--no-llm", SEASON], false, false)?;
    assert_eq!(list.code, 0, "{}", list.err);
    assert_eq!(search.code, 0, "{}", search.err);
    assert_eq!(search.out, list.out);
    Ok(())
}

#[test]
fn bare_command_refuses_to_choose_without_a_terminal_as_get_does() -> TestResult {
    let rig = Rig::new(false, false)?;
    let bare = rig.run(&["--no-llm", DUNE], true, false)?;
    let get = rig.run(&["get", "--no-llm", DUNE], true, false)?;
    let refusal = "refusing to choose without a terminal: pass --pick N";
    assert!(get.err.contains(refusal), "{}", get.err);
    assert!(bare.err.contains(refusal), "{}", bare.err);
    assert_eq!(bare.code, get.code);
    rig.assert_no_downloads()
}

#[test]
fn bare_pick_downloads_get_row_one() -> TestResult {
    let get = Rig::new(false, false)?;
    let shown = get.run(&["get", "--no-llm", DUNE], true, false)?;
    let names = row_names(&shown.out);
    let first = names.first().ok_or("no first row")?;
    let size = get
        .sizes
        .iter()
        .find(|(name, _)| name == first)
        .ok_or("size of row one")?
        .1;
    assert_eq!(get.sizes.iter().filter(|(_, n)| *n == size).count(), 1);
    let bare = Rig::new(false, false)?;
    for (rig, args) in [
        (&bare, &["--pick", "1", "--no-llm", DUNE][..]),
        (&get, &["get", "--pick", "1", "--no-llm", DUNE][..]),
    ] {
        let picked = rig.run(args, false, false)?;
        assert_eq!(picked.code, 0, "{}", picked.err);
        let line = picked
            .out
            .lines()
            .find_map(|line| line.strip_prefix("saved "))
            .ok_or("no saved file")?;
        let (file, _) = line.rsplit_once(" (").ok_or("no saved file size")?;
        let path = Path::new(file);
        assert!(path.starts_with(rig.tmp.path().join("movies")), "{file}");
        assert_eq!(std::fs::metadata(path)?.len(), size);
    }
    Ok(())
}

#[test]
fn why_and_audio_require_list() -> TestResult {
    for args in [&["--why", DUNE][..], &["--type", "audio", DUNE][..]] {
        let output = invoke(args, false, &|_| None)?;
        assert_eq!(output.code, 2);
        assert!(output.err.contains("--list"), "{}", output.err);
    }
    Ok(())
}

#[test]
fn list_conflicts_with_download_flags() -> TestResult {
    for flags in [
        &["--pick", "1"][..],
        &["--yes"],
        &["--redownload"],
        &["--limit-rate", "1M"],
    ] {
        let mut args = vec!["--list"];
        args.extend_from_slice(flags);
        args.push(DUNE);
        let output = invoke(&args, false, &|_| None)?;
        assert_eq!(output.code, 2);
        assert!(output.err.contains("cannot be used with"), "{}", output.err);
        assert!(output.err.contains(flags[0]), "{}", output.err);
    }
    Ok(())
}

#[test]
fn list_raw_prints_the_existing_search_rows() -> TestResult {
    let rig = Rig::new(true, false)?;
    let output = rig.run(&["--list", "--raw", "--no-llm", DUNE], false, false)?;
    let search = rig.run(&["search", "--raw", "--no-llm", DUNE], false, false)?;
    assert_eq!(output.code, 0, "{}", output.err);
    assert_eq!(output.out, search.out);
    let lines: Vec<_> = output.out.lines().collect();
    assert_eq!(lines.len(), 47);
    assert_eq!(lines.last(), Some(&"46 rows (page 1 of 1)"));
    assert!(lines.iter().any(|line| line.contains(NAMES[1])
        && line.contains("23.0 GiB")
        && line.contains("3840×1608")
        && line.trim_end().ends_with("eng")));
    Ok(())
}

#[test]
fn help_starts_with_usage_for_bare_text() -> TestResult {
    let output = invoke(&["--help"], false, &|_| None)?;
    assert_eq!(output.code, 0);
    let usage = output
        .out
        .lines()
        .find(|line| line.contains("Usage:"))
        .ok_or("no usage")?;
    assert!(usage.ends_with("<TEXT>..."), "{usage}");
    Ok(())
}

#[test]
fn no_results_comes_after_only_the_steps() -> TestResult {
    let rig = Rig::new(false, false)?;
    let output = rig.run(&["--list", "--no-llm", "nothing like this"], false, false)?;
    assert_eq!(output.code, 0, "{}", output.err);
    let lines: Vec<_> = output.out.lines().collect();
    let (last, steps) = lines.split_last().ok_or("no lines")?;
    assert_eq!(*last, "no results");
    assert!(
        !steps.is_empty() && steps.iter().all(|line| line.starts_with("step ")),
        "{}",
        output.out
    );
    Ok(())
}

#[test]
fn list_needs_neither_home_nor_data_directory() -> TestResult {
    let rig = Rig::new(false, true)?;
    let output = rig.run(&["--list", "--no-llm", DUNE], false, true)?;
    assert_eq!(output.code, 0, "{}", output.err);
    assert!(output.err.is_empty(), "{}", output.err);
    Ok(())
}

fn episode_rig(show: &str) -> Result<Rig, Box<dyn Error>> {
    let rig = Rig::new(false, true)?;
    let mut page = fixture("tv-babylon5-s03e01.json")?;
    let rows = page["data"].as_array_mut().ok_or("missing episode rows")?;
    rows.retain(|row| row["fn"] == "Babylon.5.S03E01.1080p.WEBRip.x265-RARBG");
    assert_eq!(rows.len(), 1);
    let row = rows[0]
        .as_object_mut()
        .ok_or("episode row is not an object")?;
    row.remove("runtime");
    row.insert("rawSize".to_owned(), (3_u64 * 1024_u64.pow(3)).into());
    page["numPages"] = 3.into();
    rig.rt.block_on(async {
        for (route, response) in [
            ("/search/shows", serde_json::json!([{"score": 1, "show": {"id": 475, "name": show}}])),
            ("/shows/475/episodes", serde_json::json!([{"season": 3, "number": 1, "airdate": "1999-01-01", "runtime": 45}])),
            ("/2.0/search/solr-search/advanced", page),
        ] {
            Mock::given(method("GET"))
                .and(path(route))
                .respond_with(ResponseTemplate::new(200).set_body_json(response))
                .with_priority(1)
                .mount(&rig.server)
                .await;
        }
    });
    Ok(rig)
}

fn assert_missing_episode_error(alias: &str) -> TestResult {
    for (title, expected) in [
        ("Babylon 5", "Babylon 5"),
        (
            "Babylon\nsecond\u{1b} line\u{202e}",
            "Babylon?second? line?",
        ),
    ] {
        let rig = episode_rig(title)?;
        let output = rig.run(&[alias, "--no-llm", "babylon 5 s03e02"], false, true)?;
        assert_eq!(output.code, 1, "{:?}", output.err);
        assert!(output.out.is_empty(), "{}", output.out);
        assert_eq!(
            output.err,
            format!("usenaut: no such episode: {expected} season 3 has episodes 1-1\n"),
            "DEC-1: clean show names with printable in cmd/search.rs before writing {alias} errors"
        );
    }
    Ok(())
}

// governance: enforces DEC-1
#[test]
fn control_list_prints_one_safe_missing_episode_error() -> TestResult {
    assert_missing_episode_error("--list")
}

// governance: enforces DEC-1
#[test]
fn control_search_prints_one_safe_missing_episode_error() -> TestResult {
    assert_missing_episode_error("search")
}

fn assert_episode_grade(alias: &str) -> TestResult {
    let rig = episode_rig("Babylon 5")?;
    let listed = rig.run(&[alias, "--no-llm", "babylon 5 s03e01"], false, true)?;
    let get = rig.run(&["get", "--no-llm", "babylon 5 s03e01"], true, false)?;
    assert_eq!(listed.code, 0, "{}", listed.err);
    assert_eq!(get.code, 2, "{}", get.err);
    for output in [&get.out, &listed.out] {
        let row = output
            .lines()
            .find(|line| line.contains("Babylon.5.S03E01.1080p.WEBRip.x265-RARBG.mp4"))
            .ok_or("missing 1080p row")?;
        assert!(row.contains("3.0 GiB") && row.ends_with("[1080p]"), "{row}");
        assert!(
            output.contains("meets your 1080p bar: 1 of 1\n"),
            "{output}"
        );
    }
    assert_eq!(
        listed.out.lines().last(),
        Some("1 ranked, 0 dropped (page 1 of 3)")
    );
    rig.assert_no_downloads()
}

#[test]
fn list_grades_an_episode_using_metadata_runtime() -> TestResult {
    assert_episode_grade("--list")
}

#[test]
fn search_grades_an_episode_using_metadata_runtime() -> TestResult {
    assert_episode_grade("search")
}
