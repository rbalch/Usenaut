use super::*;
use std::process::Command;
use std::time::{Duration, Instant};

fn run_case(rig: &Rig, args: &[&str], input: &[u8], screen: bool) -> Output {
    let args: Vec<_> = args.iter().map(ToString::to_string).collect();
    let lookup = |key: &str| match key {
        "XDG_CONFIG_HOME" | "HOME" => Some(rig.tmp.path().display().to_string()),
        "XDG_DATA_HOME" => Some(rig.tmp.path().join("data").display().to_string()),
        "USENAUT_EASYNEWS_USER" | "USENAUT_EASYNEWS_PASS" => Some("fixture".into()),
        "USENAUT_TMDB_API_KEY" if rig.tmdb => Some("fixture".into()),
        _ => None,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run_with_cancel(
        &args,
        &lookup,
        usenaut_cli::Console {
            input: &mut { input },
            terminals: usenaut_cli::Terminals {
                input: true,
                output: screen,
                error: false,
                error_columns: || None,
                screen,
            },
            out: &mut out,
            err: &mut err,
        },
        usenaut_core::download::CancelHandle::new(),
    );
    Output {
        code,
        out: String::from_utf8(out).unwrap_or_else(|error| panic!("{error}")),
        err: String::from_utf8(err).unwrap_or_else(|error| panic!("{error}")),
    }
}

#[test]
fn a_question_can_use_terminal_input_with_redirected_output() -> TestResult {
    let rig = fargo_rig()?;
    let result = run_case(&rig, &["fargo"], b"3\n", false);
    assert_eq!(result.code, 0, "{result:?}");
    assert!(
        result.out.contains("fargo: the show or the film?"),
        "{result:?}"
    );
    assert!(
        result.out.contains("stopped: nothing searched"),
        "{result:?}"
    );
    rig.assert_no_downloads()
}

#[test]
fn plain_series_reprompts_on_an_unknown_season() -> TestResult {
    let rig = Rig::new(false, false)?;
    let result = run_case(
        &rig,
        &["--plain", "--no-llm", "rick and morty"],
        b"99\nq\n",
        true,
    );
    assert_eq!(result.code, 0, "{result:?}");
    assert!(
        result.err.contains("99 is not a season choice"),
        "{result:?}"
    );
    assert_eq!(result.out.matches("season?").count(), 2, "{result:?}");
    rig.assert_no_downloads()
}

#[test]
fn plain_series_prints_why_bulk_is_blocked() -> TestResult {
    let rig = Rig::new(false, false)?;
    std::fs::write(rig.tmp.path().join("data"), b"not a directory")?;
    let result = run_case(
        &rig,
        &["--plain", "--no-llm", "rick and morty"],
        b"D\nq\n",
        false,
    );
    assert_eq!(result.code, 0, "{result:?}");
    assert!(
        result.err.contains("history unavailable for bulk download"),
        "{result:?}"
    );
    assert_eq!(result.out.matches("season?").count(), 2, "{result:?}");
    rig.assert_no_downloads()
}

/// Runs just the adapter in the pane. The test process outside tmux owns the fixtures.
#[test]
#[ignore = "started in a dedicated PTY by the terminal tests"]
fn run_in_pane() -> TestResult {
    let root = PathBuf::from(std::env::var("FD09_ROOT")?);
    let args: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(root.join("args.json"))?)?;
    let env = |key: &str| match key {
        "XDG_CONFIG_HOME" | "HOME" => Some(root.display().to_string()),
        "XDG_DATA_HOME" => Some(root.join("data").display().to_string()),
        "USENAUT_EASYNEWS_USER" | "USENAUT_EASYNEWS_PASS" => Some("fixture".into()),
        "USENAUT_TMDB_API_KEY" if root.join("tmdb").exists() => Some("fixture".into()),
        _ => None,
    };
    let code = usenaut_cli::run_with_cancel(
        &args,
        &env,
        usenaut_cli::Console {
            input: &mut std::io::stdin().lock(),
            out: &mut std::io::stdout(),
            err: &mut std::io::stderr(),
            terminals: usenaut_cli::Terminals {
                input: true,
                output: true,
                error: true,
                error_columns: || Some(140),
                screen: true,
            },
        },
        usenaut_core::download::CancelHandle::new(),
    );
    std::fs::write(root.join("code"), code.to_string())?;
    Ok(())
}

struct Pane {
    socket: PathBuf,
}

impl Pane {
    fn start(rig: &Rig, args: &[&str]) -> Result<Self, Box<dyn Error>> {
        let root = rig.tmp.path();
        let this = Self {
            socket: root.join("tmux.sock"),
        };
        std::fs::write(root.join("args.json"), serde_json::to_vec(args)?)?;
        if rig.tmdb {
            std::fs::write(root.join("tmdb"), [])?;
        }
        this.tmux()
            .args(["new-session", "-d", "-x", "140", "-y", "38", "-s", "test"])
            .arg("-e")
            .arg(format!("FD09_ROOT={}", root.display()))
            .arg("-e")
            .arg(format!("FD09_EXE={}", std::env::current_exe()?.display()))
            .arg("exec \"$FD09_EXE\" --ignored --exact fd09::run_in_pane --nocapture")
            .checked()?;
        Ok(this)
    }

    fn tmux(&self) -> Command {
        let mut cmd = Command::new("timeout");
        cmd.args(["--kill-after=1s", "5s", "tmux", "-f", "/dev/null", "-S"])
            .arg(&self.socket);
        cmd.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("SHELL", "/bin/sh");
        cmd
    }

    fn frame(&self) -> Result<String, Box<dyn Error>> {
        self.tmux().args(["capture-pane", "-pt", "test"]).checked()
    }

    fn wait_for(&self, phrase: &str) -> TestResult {
        let start = Instant::now();
        loop {
            let frame = self.frame()?;
            if frame.contains(phrase) {
                return Ok(());
            }
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "waiting for {phrase:?}:\n{frame}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn resize(&self, width: &str, height: &str) -> TestResult {
        self.tmux()
            .args(["resize-window", "-t", "test", "-x", width, "-y", height])
            .checked()?;
        Ok(())
    }

    fn key(&self, key: &str) -> TestResult {
        self.tmux()
            .args(["send-keys", "-t", "test", key])
            .checked()?;
        Ok(())
    }

    fn finish(&self, rig: &Rig) -> TestResult {
        self.wait_for_exit(rig, false)
    }

    fn quit_shortlist(&self, rig: &Rig) -> TestResult {
        self.wait_for_exit(rig, true)
    }

    fn wait_for_exit(&self, rig: &Rig, quit_shortlist: bool) -> TestResult {
        let start = Instant::now();
        let code = rig.tmp.path().join("code");
        loop {
            if let Ok(value) = std::fs::read_to_string(&code)
                && !value.is_empty()
            {
                assert_eq!(value, "0");
                return Ok(());
            }
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "pane did not exit"
            );
            // The first visible shortlist frame can still be draining keys from search.
            // Quit is harmless and can be sent again while that frame is visible.
            if quit_shortlist && self.frame().is_ok_and(|frame| frame.contains("q quit")) {
                let _ = self.key("q");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.tmux().arg("kill-server").output();
    }
}

trait Checked {
    fn checked(&mut self) -> Result<String, Box<dyn Error>>;
}

impl Checked for Command {
    fn checked(&mut self) -> Result<String, Box<dyn Error>> {
        let output = self.output()?;
        if !output.status.success() {
            return Err(format!(
                "{self:?} exited with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(String::from_utf8(output.stdout)?)
    }
}

#[test]
fn selecting_a_series_row_opens_a_season_plan() -> TestResult {
    let rig = Rig::new(false, false)?;
    let pane = Pane::start(&rig, &["--no-llm", "rick and morty"])?;
    pane.wait_for("open its plan")?;
    pane.key("Enter")?;
    pane.wait_for("why")?;
    pane.key("q")?;
    pane.wait_for("open its plan")?;
    pane.key("q")?;
    pane.finish(&rig)?;
    rig.assert_no_downloads()
}

fn fake_model(rig: &Rig, choice: Value) -> TestResult {
    let config = rig.tmp.path().join("usenaut/config.toml");
    let original = std::fs::read_to_string(&config)?;
    std::fs::write(
        config,
        original
            + &format!(
                "\n[llm]\nbase_url = \"{}/v1\"\nmodel = \"fixture\"\n",
                rig.server.uri()
            ),
    )?;
    rig.rt.block_on(
        Mock::given(path("/v1/chat/completions"))
            .respond_with(move |req: &Request| {
                let body = req.body_json::<Value>().unwrap_or_default();
                let payload = match body["response_format"]["json_schema"]["name"].as_str() {
                    Some("next_move") => choice.clone(),
                    Some("poster_names") => serde_json::json!({"throwaway":[]}),
                    _ => return ResponseTemplate::new(400),
                };
                ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "choices":[{"message":{"content":payload.to_string()},"finish_reason":"stop"}]
                }))
            })
            .mount(&rig.server),
    );
    Ok(())
}

fn stop_model(rig: &Rig) -> TestResult {
    fake_model(
        rig,
        serde_json::json!({
            "move":"stop","reason":"Fixture search ended","question":"","options":[]
        }),
    )
}

#[test]
fn plain_season_prints_inklings_stop() -> TestResult {
    let rig = Rig::new(false, false)?;
    stop_model(&rig)?;
    let result = run_case(&rig, &["--plain", "rick and morty s08"], b"s\n", false);
    assert_eq!(result.code, 0, "{result:?}");
    assert!(
        result.out.contains("step 1 · stop: Fixture search ended"),
        "{result:?}"
    );
    rig.assert_no_downloads()
}

#[test]
fn plain_show_can_open_series_from_a_season_question() -> TestResult {
    let rig = Rig::new(false, false)?;
    fake_model(
        &rig,
        serde_json::json!({
            "move":"ask","reason":"test","question":"Return to the show?","options":["open_series"]
        }),
    )?;
    let result = run_case(&rig, &["--plain", "rick and morty"], b"1\n1\nq\n", false);
    assert_eq!(result.code, 0, "{result:?}");
    let (question, after) = result
        .out
        .split_once("you chose: Open series")
        .unwrap_or_else(|| panic!("missing plain answer and choice: {result:?}"));
    assert!(question.contains("Return to the show?"), "{result:?}");
    assert!(question.contains("answer (1-"), "{result:?}");
    let (rows, _) = after
        .split_once("season?")
        .unwrap_or_else(|| panic!("missing second season prompt: {result:?}"));
    assert!(
        rows.lines().any(|line| line.starts_with("s01 ")),
        "{result:?}"
    );
    assert!(
        rows.lines().any(|line| line.starts_with("s09 ")),
        "{result:?}"
    );
    rig.assert_no_downloads()
}

const BULK_FLAG_BLOCK: &str = "bulk downloads need an interactive request without --yes or --pick";

#[test]
fn plain_yes_cannot_open_the_bulk_floor() -> TestResult {
    let rig = Rig::new(false, false)?;
    let result = run_case(
        &rig,
        &["--plain", "--yes", "--no-llm", "rick and morty s09"],
        b"D\ns\n",
        false,
    );
    assert_eq!(result.code, 0, "{result:?}");
    assert!(result.err.contains(BULK_FLAG_BLOCK), "{result:?}");
    assert!(!result.out.contains("floor?"), "{result:?}");
    rig.assert_no_downloads()
}

#[test]
fn screen_yes_explains_why_bulk_is_blocked() -> TestResult {
    let rig = Rig::new(false, false)?;
    let pane = Pane::start(&rig, &["--yes", "--no-llm", "rick and morty s09"])?;
    pane.wait_for("why")?;
    pane.key("D")?;
    pane.wait_for(BULK_FLAG_BLOCK)?;
    pane.key("s")?;
    pane.finish(&rig)?;
    rig.assert_no_downloads()
}

#[test]
fn screen_series_prints_why_bulk_is_blocked() -> TestResult {
    let rig = Rig::new(false, false)?;
    std::fs::write(rig.tmp.path().join("data"), b"not a directory")?;
    let pane = Pane::start(&rig, &["--no-llm", "rick and morty"])?;
    pane.wait_for("desperate")?;
    pane.key("D")?;
    pane.wait_for("history unavailable for bulk download")?;
    pane.key("q")?;
    pane.finish(&rig)?;
    rig.assert_no_downloads()
}

#[test]
fn screen_title_question_takes_a_visible_answer() -> TestResult {
    let rig = fargo_rig()?;
    let pane = Pane::start(&rig, &["fargo"])?;
    pane.wait_for("the show or the film?")?;
    pane.key("3")?;
    pane.finish(&rig)?;
    rig.assert_no_downloads()
}

#[test]
fn screen_bulk_can_go_back_then_confirm() -> TestResult {
    let rig = Rig::new(false, false)?;
    let pane = Pane::start(&rig, &["--no-llm", "rick and morty"])?;
    pane.wait_for("desperate")?;
    pane.key("D")?;
    pane.wait_for("Lowest resolution?")?;
    pane.key("Enter")?;
    pane.wait_for("Y get")?;
    pane.resize("140", "6")?;
    pane.wait_for("s01")?;
    pane.key("j")?;
    pane.wait_for("s08")?;
    pane.key("k")?;
    pane.wait_for("s01")?;
    pane.resize("140", "38")?;
    pane.wait_for("Run the same request again later")?;
    pane.key("Escape")?;
    pane.wait_for("Lowest resolution?")?;
    rig.assert_no_downloads()?;
    pane.key("Enter")?;
    pane.wait_for("Y get")?;
    pane.key("Y")?;
    pane.finish(&rig)?;
    Ok(())
}

#[test]
fn screen_shortlist_keeps_inklings_stop_banner() -> TestResult {
    let rig = Rig::new(false, false)?;
    let mut movie = fixture("movie-dune-part-two.json")?;
    let rows = movie["data"]
        .as_array_mut()
        .ok_or("Dune data should be rows")?;
    rows.retain(|row| full_name(row) == NAMES[2]);
    assert_eq!(rows.len(), 1);
    movie["downURL"] = format!("{}/dl", rig.server.uri()).into();
    rig.rt.block_on(
        Mock::given(path("/2.0/search/solr-search/advanced"))
            .and(|request: &Request| {
                request
                    .url
                    .query_pairs()
                    .any(|(key, val)| key == "gps" && val.eq_ignore_ascii_case(DUNE))
            })
            .respond_with(ResponseTemplate::new(200).set_body_raw(movie.to_string(), "text/html"))
            .with_priority(1)
            .mount(&rig.server),
    );
    stop_model(&rig)?;
    let pane = Pane::start(&rig, &["--bar", "2160p", DUNE])?;
    pane.wait_for("Fixture search ended")?;
    pane.quit_shortlist(&rig)?;
    rig.assert_no_downloads()
}

#[test]
fn bulk_requires_readable_floor_and_confirmation_frames() -> TestResult {
    let rig = Rig::new(false, false)?;
    let pane = Pane::start(&rig, &["--no-llm", "rick and morty"])?;
    pane.wait_for("open its plan")?;
    pane.resize("55", "16")?;
    pane.key("D")?;
    pane.wait_for("Resize to read the plan")?;
    pane.key("Enter")?;
    // Escape returns directly to the series only if Enter left the floor open.
    pane.key("Escape")?;
    pane.wait_for("open its plan")?;

    pane.resize("140", "38")?;
    pane.key("D")?;
    pane.wait_for("Lowest resolution?")?;
    pane.key("Enter")?;
    pane.wait_for("Y get")?;
    pane.resize("55", "4")?;
    pane.wait_for("Resize to read the plan")?;
    pane.key("Y")?;
    // At the same size, Y cannot approve the download. Escape goes to the floor.
    pane.key("Escape")?;
    pane.wait_for("GO DESPERATE")?;
    pane.resize("140", "38")?;
    pane.wait_for("Lowest resolution?")?;
    pane.key("Escape")?;
    pane.wait_for("open its plan")?;
    pane.key("q")?;
    pane.finish(&rig)?;
    rig.assert_no_downloads()
}
