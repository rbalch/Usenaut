//! Acceptance tests for G-06, the history store: what is recorded, found and explained.

use std::error::Error;
use std::path::{Path, PathBuf};

use usenaut_core::config::OnClearWinner;
use usenaut_core::get::Authorisation;
use usenaut_core::history::{
    ChoiceRecord, DownloadRecord, History, MediaKind, PickedBy, PreviousDownload, ShownRow, Verdict,
};

type TestResult = Result<(), Box<dyn Error>>;

fn download(title: &str, year: Option<u16>, path: &str) -> DownloadRecord {
    DownloadRecord {
        at: "2026-12-10 09:30".to_owned(),
        choice: None,
        kind: MediaKind::Movie,
        title: title.to_owned(),
        year,
        season: None,
        episode: None,
        path: PathBuf::from(path),
        size: 24_700_140_865,
        release: "Dune.Part.Two.2160p-Kebab.mkv".to_owned(),
        group: Some("Kebab".to_owned()),
        score: 42,
        breakdown: vec!["+10 resolution 2160p".to_owned(), "= 42 total".to_owned()],
    }
}

fn choice(picked_rank: usize) -> ChoiceRecord {
    ChoiceRecord {
        at: "2026-12-10 09:29".to_owned(),
        request: "dune part two".to_owned(),
        shown: vec![
            ShownRow {
                name: "Dune.Part.Two.2160p-Kebab".to_owned(),
                score: 42,
            },
            ShownRow {
                name: "Dune.Part.Two.1080p-Other".to_owned(),
                score: 30,
            },
            ShownRow {
                name: "Dune.Part.Two.720p-Third".to_owned(),
                score: 12,
            },
        ],
        picked_rank,
        overrode: picked_rank != 0,
        top: ShownRow {
            name: "Dune.Part.Two.2160p-Kebab".to_owned(),
            score: 42,
        },
        margin: Some(12),
        clear_winner: true,
        on_clear_winner: OnClearWinner::Auto,
        authorisation: Authorisation::PreAuthorised,
        picked_by: PickedBy::PickFlag,
    }
}

fn user_version(path: &Path) -> Result<i64, Box<dyn Error>> {
    let conn = rusqlite::Connection::open(path)?;
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

#[test]
fn a_download_round_trips_and_is_found_whatever_the_titles_case() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    h.record_download(&download("Dune Part Two", Some(2024), "/m/Dune.mkv"))?;
    let want = PreviousDownload {
        at: "2026-12-10 09:30".to_owned(),
        path: PathBuf::from("/m/Dune.mkv"),
        release: "Dune.Part.Two.2160p-Kebab.mkv".to_owned(),
    };
    for title in ["Dune Part Two", "dune part two", "DUNE PART TWO"] {
        let got = h.previous_download(MediaKind::Movie, title, Some(2024), None, None)?;
        assert_eq!(got, Some(want.clone()), "{title}");
    }
    assert_eq!(
        h.previous_download(MediaKind::Movie, "dune part one", Some(2024), None, None)?,
        None
    );
    assert_eq!(
        h.previous_download(MediaKind::Movie, "dune part two", Some(2023), None, None)?,
        Some(want.clone()),
        "a year one off is a mistyped year, not another film"
    );
    assert_eq!(
        h.previous_download(MediaKind::Movie, "dune part two", Some(2021), None, None)?,
        None,
        "three years off is another film"
    );
    assert_eq!(
        h.previous_download(MediaKind::Tv, "dune part two", Some(2024), None, None)?,
        None,
        "the kind matters"
    );
    Ok(())
}

#[test]
fn an_unknown_year_on_either_side_matches_and_known_years_must_be_within_one() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    h.record_download(&download("Arrival", None, "/m/Arrival.mkv"))?;
    h.record_download(&download("Heat", Some(1995), "/m/Heat.mkv"))?;
    let path = |title, year| -> Result<Option<PathBuf>, Box<dyn Error>> {
        Ok(
            h.previous_download(MediaKind::Movie, title, year, None, None)?
                .map(|p| p.path),
        )
    };
    assert_eq!(
        path("arrival", None)?,
        Some(PathBuf::from("/m/Arrival.mkv"))
    );
    assert_eq!(
        path("arrival", Some(2016))?,
        Some(PathBuf::from("/m/Arrival.mkv")),
        "a stored film with no year is any year"
    );
    assert_eq!(path("heat", None)?, Some(PathBuf::from("/m/Heat.mkv")));
    assert_eq!(
        path("heat", Some(1996))?,
        Some(PathBuf::from("/m/Heat.mkv"))
    );
    assert_eq!(
        path("heat", Some(1994))?,
        Some(PathBuf::from("/m/Heat.mkv"))
    );
    assert_eq!(path("heat", Some(1997))?, None);
    Ok(())
}

#[test]
fn a_leading_the_does_not_matter_and_a_remake_is_another_film() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    h.record_download(&download("The Matrix", Some(1999), "/m/Matrix.mkv"))?;
    h.record_download(&download("Dune", Some(1984), "/m/Dune84.mkv"))?;
    let found = h.previous_download(MediaKind::Movie, "matrix", Some(1999), None, None)?;
    assert_eq!(found.map(|p| p.path), Some(PathBuf::from("/m/Matrix.mkv")));
    let found = h.previous_download(MediaKind::Movie, "The Matrix", Some(1999), None, None)?;
    assert!(found.is_some());
    assert_eq!(
        h.previous_download(MediaKind::Movie, "dune", Some(2021), None, None)?,
        None,
        "the 1984 film is not the 2021 one"
    );
    Ok(())
}

#[test]
fn season_and_episode_are_matched_exactly_with_none_meaning_null() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    let mut ep = download("Severance", Some(2022), "/tv/Severance S02E03.mkv");
    ep.kind = MediaKind::Tv;
    ep.season = Some(2);
    ep.episode = Some(3);
    h.record_download(&ep)?;
    let find = |s, e| h.previous_download(MediaKind::Tv, "severance", Some(2022), s, e);
    assert!(find(Some(2), Some(3))?.is_some());
    assert!(find(Some(2), Some(4))?.is_none());
    assert!(find(Some(1), Some(3))?.is_none());
    assert!(find(None, None)?.is_none());
    Ok(())
}

#[test]
fn an_override_comes_back_with_every_field_as_recorded() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    let overridden = choice(2);
    h.record_choice(&overridden)?;
    // A pick of #1 is not an override and is not listed.
    h.record_choice(&choice(0))?;

    let got = h.recent_overrides(10)?;
    assert_eq!(got, vec![overridden.clone()]);
    assert!(got[0].overrode);
    assert_eq!(got[0].picked_rank, 2);
    assert_eq!(got[0].shown.len(), 3);
    assert_eq!(got[0].top.name, "Dune.Part.Two.2160p-Kebab");
    assert_eq!(got[0].margin, Some(12));
    assert_eq!(got[0].picked_by, PickedBy::PickFlag);
    assert_eq!(got[0].on_clear_winner, OnClearWinner::Auto);
    assert_eq!(got[0].authorisation, Authorisation::PreAuthorised);
    assert_eq!(got[0].at, "2026-12-10 09:29");
    Ok(())
}

#[test]
fn every_enum_and_a_missing_margin_survive_the_round_trip() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    let mut stored = Vec::new();
    for by in [
        PickedBy::Typed,
        PickedBy::PickFlag,
        PickedBy::EnterOnPreselected,
        PickedBy::Auto,
    ] {
        for (ocw, auth) in [
            (OnClearWinner::Ask, Authorisation::Asked),
            (OnClearWinner::Auto, Authorisation::PreAuthorised),
        ] {
            let mut c = choice(1);
            c.picked_by = by;
            c.on_clear_winner = ocw;
            c.authorisation = auth;
            c.margin = None;
            c.clear_winner = false;
            h.record_choice(&c)?;
            stored.push(c);
        }
    }
    let mut got = h.recent_overrides(100)?;
    got.reverse();
    assert_eq!(got, stored, "oldest first once reversed");
    Ok(())
}

#[test]
fn recent_overrides_are_newest_first_and_capped() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    for (i, at) in ["2026-12-01 10:00", "2026-12-02 10:00", "2026-12-03 10:00"]
        .iter()
        .enumerate()
    {
        let mut c = choice(1);
        c.at = (*at).to_owned();
        c.request = format!("request {i}");
        h.record_choice(&c)?;
    }
    let got = h.recent_overrides(2)?;
    let requests: Vec<&str> = got.iter().map(|c| c.request.as_str()).collect();
    assert_eq!(requests, vec!["request 2", "request 1"]);
    assert!(h.recent_overrides(0)?.is_empty());
    Ok(())
}

#[test]
fn explain_finds_a_download_by_its_exact_stored_path_and_nothing_else() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    let id = h.record_choice(&choice(1))?;
    let mut d = download("Dune Part Two", Some(2024), "/m/Dune Part Two (2024).mkv");
    d.choice = Some(id);
    h.record_download(&d)?;
    h.record_download(&download("Heat", Some(1995), "/m/Heat (1995).mkv"))?;

    let e = h
        .explain(Path::new("/m/Dune Part Two (2024).mkv"))?
        .ok_or("no explanation")?;
    assert_eq!(e.release, "Dune.Part.Two.2160p-Kebab.mkv");
    assert_eq!(e.at, "2026-12-10 09:30");
    assert_eq!(e.request.as_deref(), Some("dune part two"));
    assert_eq!(e.overrode, Some(true));
    assert_eq!(
        e.breakdown,
        vec!["+10 resolution 2160p".to_owned(), "= 42 total".to_owned()]
    );

    // Without a linked choice there is no request and no verdict on an override.
    let e = h
        .explain(Path::new("/m/Heat (1995).mkv"))?
        .ok_or("no explanation")?;
    assert_eq!((e.request, e.overrode), (None, None));

    for other in [
        "/m/Dune Part Two (2024).MKV",
        "/m/Dune Part Two (2024).mkv/",
        "/m/dune part two (2024).mkv",
        "/other/Dune Part Two (2024).mkv",
        "/m",
        "",
    ] {
        assert_eq!(h.explain(Path::new(other))?, None, "{other:?}");
    }
    Ok(())
}

#[test]
fn reopening_keeps_the_rows_and_runs_no_migration_twice() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("history.sqlite");
    {
        let h = History::open(&path)?;
        h.record_choice(&choice(1))?;
        h.record_download(&download("Dune Part Two", Some(2024), "/m/Dune.mkv"))?;
    }
    assert_eq!(user_version(&path)?, 2);
    let h = History::open(&path)?;
    assert_eq!(user_version(&path)?, 2);
    assert_eq!(h.recent_overrides(10)?.len(), 1);
    assert!(
        h.previous_download(MediaKind::Movie, "dune part two", Some(2024), None, None)?
            .is_some()
    );
    // And it can still be written to.
    h.record_choice(&choice(2))?;
    assert_eq!(h.recent_overrides(10)?.len(), 2);
    Ok(())
}

#[test]
fn open_creates_a_missing_parent_and_open_in_names_the_file_history_sqlite() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let nested = tmp.path().join("a/b/history.sqlite");
    History::open(&nested)?;
    assert!(nested.is_file());

    let data_dir = tmp.path().join("data/usenaut");
    History::open_in(&data_dir)?;
    assert!(data_dir.join("history.sqlite").is_file());
    assert_eq!(user_version(&data_dir.join("history.sqlite"))?, 2);
    Ok(())
}

#[test]
fn history_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<History>();
}

#[test]
fn a_version_1_database_migrates_to_2_keeps_its_rows_and_gains_suggestions() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("history.sqlite");
    {
        let h = History::open(&path)?;
        h.record_choice(&choice(1))?;
        h.record_download(&download("Dune Part Two", Some(2024), "/m/Dune.mkv"))?;
    }
    // Put it back as version 1 left it: no `suggestions` table.
    {
        let conn = rusqlite::Connection::open(&path)?;
        conn.execute_batch("DROP TABLE suggestions; PRAGMA user_version = 1;")?;
    }
    assert_eq!(user_version(&path)?, 1);
    let h = History::open(&path)?;
    assert_eq!(user_version(&path)?, 2);
    assert_eq!(h.recent_overrides(10)?.len(), 1, "the choice survives");
    assert!(
        h.previous_download(MediaKind::Movie, "dune part two", Some(2024), None, None)?
            .is_some(),
        "the download survives"
    );
    h.record_verdict("codec:h264>av1", Verdict::Accepted)?;
    assert_eq!(h.verdicts()?.len(), 1);
    Ok(())
}

#[test]
fn a_fresh_database_has_the_suggestions_table() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("history.sqlite");
    History::open(&path)?;
    assert_eq!(user_version(&path)?, 2);
    let conn = rusqlite::Connection::open(&path)?;
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'suggestions'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(n, 1);
    Ok(())
}

#[test]
fn verdicts_lists_the_recorded_keys_with_their_answer_and_minute() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let h = History::open(&tmp.path().join("history.sqlite"))?;
    assert!(h.verdicts()?.is_empty());
    h.record_verdict("codec:h264>av1", Verdict::Rejected)?;
    h.record_verdict("resolution:720p>1080p", Verdict::Accepted)?;
    let mut got = h.verdicts()?;
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].0, "codec:h264>av1");
    assert_eq!(got[0].1, Verdict::Rejected);
    assert_eq!(got[1].0, "resolution:720p>1080p");
    assert_eq!(got[1].1, Verdict::Accepted);
    for (_, _, at) in &got {
        // `YYYY-MM-DD HH:MM`
        assert_eq!(at.len(), 16, "{at}");
        assert_eq!(at.as_bytes()[10], b' ', "{at}");
    }
    // Answering again replaces the earlier answer.
    h.record_verdict("codec:h264>av1", Verdict::Accepted)?;
    let again = h.verdicts()?;
    assert_eq!(again.len(), 2);
    assert!(
        again
            .iter()
            .any(|(k, v, _)| k == "codec:h264>av1" && *v == Verdict::Accepted)
    );
    Ok(())
}

#[test]
fn existing_history_opens_without_creating_or_migrating() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    let data = dir.path().join("data");
    assert!(History::open_existing(&data)?.is_none());
    assert!(!data.exists());
    std::fs::create_dir(&data)?;
    let db = data.join("history.sqlite");
    rusqlite::Connection::open(&db)?.execute_batch("CREATE TABLE legacy(id INTEGER)")?;
    let before = std::fs::read(&db)?;
    let history = History::open_existing(&data)?.ok_or("missing history")?;
    assert!(
        history
            .previous_download(MediaKind::Tv, "some show", None, Some(1), Some(1))
            .is_err()
    );
    assert_eq!(std::fs::read(db)?, before);
    Ok(())
}
