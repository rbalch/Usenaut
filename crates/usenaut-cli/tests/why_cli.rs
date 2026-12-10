//! Acceptance tests for G-06, `usenaut why`: `run` in-process over a history seeded through
//! the core's own writers into a temp `XDG_DATA_HOME`.

use std::error::Error;
use std::path::PathBuf;

use usenaut_core::config::OnClearWinner;
use usenaut_core::get::Authorisation;
use usenaut_core::history::{ChoiceRecord, DownloadRecord, History, MediaKind, PickedBy, ShownRow};

type TestResult = Result<(), Box<dyn Error>>;

const RELEASE: &str = "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab.mkv";

struct Outcome {
    code: i32,
    out: String,
    err: String,
}

fn choice(picked_rank: usize) -> ChoiceRecord {
    let row = |name: &str, score| ShownRow {
        name: name.to_owned(),
        score,
    };
    ChoiceRecord {
        at: "2026-12-10 09:29".to_owned(),
        request: "dune part two".to_owned(),
        shown: vec![row("Kebab", 42), row("Other", 30)],
        picked_rank,
        overrode: picked_rank != 0,
        top: row("Kebab", 42),
        margin: Some(12),
        clear_winner: true,
        on_clear_winner: OnClearWinner::Ask,
        authorisation: Authorisation::Asked,
        picked_by: PickedBy::Typed,
    }
}

fn download(path: &str, choice: Option<i64>) -> DownloadRecord {
    DownloadRecord {
        at: "2026-12-10 09:30".to_owned(),
        choice,
        kind: MediaKind::Movie,
        title: "Dune Part Two".to_owned(),
        year: Some(2024),
        season: None,
        episode: None,
        path: PathBuf::from(path),
        size: 4,
        release: RELEASE.to_owned(),
        group: Some("Kebab".to_owned()),
        score: 42,
        breakdown: vec![
            "+30 resolution 2160p".to_owned(),
            "+12 codec h265".to_owned(),
            "= 42 total".to_owned(),
        ],
    }
}

fn why(data_home: &std::path::Path, args: &[&str]) -> Result<Outcome, Box<dyn Error>> {
    let data = data_home.to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "XDG_DATA_HOME" => Some(data.clone()),
        "HOME" => Some("/nonexistent-home".to_owned()),
        _ => None,
    };
    let args: Vec<String> = std::iter::once("why")
        .chain(args.iter().copied())
        .map(str::to_owned)
        .collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = usenaut_cli::run(&args, &env, &mut out, &mut err);
    Ok(Outcome {
        code,
        out: String::from_utf8(out)?,
        err: String::from_utf8(err)?,
    })
}

#[test]
fn why_explains_a_recorded_file_with_its_release_request_breakdown_and_override() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open_in(&tmp.path().join("usenaut"))?;
    let id = h.record_choice(&choice(2))?;
    h.record_download(&download("/movies/Dune (2024)/Dune (2024).mkv", Some(id)))?;

    let o = why(tmp.path(), &["/movies/Dune (2024)/Dune (2024).mkv"])?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains(RELEASE), "{}", o.out);
    assert!(o.out.contains("2026-12-10 09:30"), "{}", o.out);
    assert!(o.out.contains("dune part two"), "{}", o.out);
    for line in ["+30 resolution 2160p", "+12 codec h265", "= 42 total"] {
        assert!(o.out.contains(line), "{line} missing from {}", o.out);
    }
    assert!(o.out.contains("override: yes"), "{}", o.out);
    assert!(o.err.is_empty(), "{}", o.err);
    Ok(())
}

#[test]
fn why_says_when_the_first_choice_was_taken() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open_in(&tmp.path().join("usenaut"))?;
    let id = h.record_choice(&choice(0))?;
    h.record_download(&download("/movies/Dune.mkv", Some(id)))?;
    let o = why(tmp.path(), &["/movies/Dune.mkv"])?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("override: no"), "{}", o.out);
    Ok(())
}

#[test]
fn why_works_for_a_download_with_no_linked_choice() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open_in(&tmp.path().join("usenaut"))?;
    h.record_download(&download("/movies/Dune.mkv", None))?;
    let o = why(tmp.path(), &["/movies/Dune.mkv"])?;
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(
        o.out.contains(RELEASE) && o.out.contains("= 42 total"),
        "{}",
        o.out
    );
    assert!(!o.out.contains("override: yes"), "{}", o.out);
    Ok(())
}

#[test]
fn an_unknown_path_prints_no_record_for_it_and_exits_1() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open_in(&tmp.path().join("usenaut"))?;
    h.record_download(&download("/movies/Dune.mkv", None))?;
    for unknown in ["/movies/Other.mkv", "/movies/dune.mkv"] {
        let o = why(tmp.path(), &[unknown])?;
        assert_eq!(o.code, 1, "{unknown}");
        let all = format!("{}{}", o.out, o.err);
        assert!(all.contains(&format!("no record for {unknown}")), "{all}");
        assert!(!all.contains(RELEASE), "{all}");
    }
    Ok(())
}

#[test]
fn with_no_history_yet_every_path_is_unknown_and_none_is_an_error_of_the_database() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let o = why(tmp.path(), &["/movies/Dune.mkv"])?;
    assert_eq!(o.code, 1);
    assert!(
        format!("{}{}", o.out, o.err).contains("no record for /movies/Dune.mkv"),
        "{}{}",
        o.out,
        o.err
    );
    Ok(())
}

#[test]
fn asking_on_an_empty_data_home_creates_nothing() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let o = why(tmp.path(), &["/movies/Dune.mkv"])?;
    assert_eq!(o.code, 1);
    assert_eq!(o.err.trim(), "no record for /movies/Dune.mkv");
    assert_eq!(
        std::fs::read_dir(tmp.path())?.count(),
        0,
        "nothing was created"
    );
    Ok(())
}

#[test]
fn why_needs_exactly_one_path() -> TestResult {
    let tmp = tempfile::tempdir()?;
    assert_eq!(why(tmp.path(), &[])?.code, 2);
    assert_eq!(why(tmp.path(), &["a", "b"])?.code, 2);
    Ok(())
}
