//! Acceptance tests for TL-05: where a pick will land, asked before it is fetched. Over fakes
//! only; each set-up is the one of the test file it is copied from. The fakes are local rather
//! than `tests/support`'s: that module is compiled into each test file whole, and lints every
//! item this file does not use.

use std::error::Error;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use usenaut_core::config::Config;
use usenaut_core::download::{
    CancelHandle, FetchRequest, FetchedFile, ProgressEvent, ProgressSink, Transport,
};
use usenaut_core::easynews::{Clock, FileType, SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::{Error as CoreError, Result as CoreResult};
use usenaut_core::get::{Action, Authorisation, Deps, SeasonSession, State, Usenaut};
use usenaut_core::history::{DownloadRecord, History, MediaKind, PickedBy};
use usenaut_core::metadata::{Date, Episode, MetadataProvider, ShowMatch};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::secrets::{EasynewsCredentials, Secret, Secrets};

type TestResult = Result<(), Box<dyn Error>>;

fn noop() -> ProgressSink {
    Arc::new(|_| {})
}

fn secrets() -> Secrets {
    Secrets {
        easynews: EasynewsCredentials {
            username: "tester".to_owned(),
            password: Secret::new("pw-SENTINEL"),
        },
        tmdb_api_key: None,
        indexer_api_key: None,
    }
}

// --- fakes ------------------------------------------------------------------------------------

fn fixture_page(name: &str) -> Result<SearchPage, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?)
}

/// Answers `page` to the query `only`, or to any query when that is `None`, and an empty page
/// to the others.
struct PageSearch {
    page: SearchPage,
    only: Option<&'static str>,
}

impl PageSearch {
    fn new(mut page: SearchPage, only: Option<&'static str>) -> Self {
        page.num_pages = 1;
        page.page = 1;
        Self { page, only }
    }
}

#[async_trait]
impl SearchBackend for PageSearch {
    async fn search(&self, q: &SearchQuery) -> CoreResult<SearchPage> {
        if self
            .only
            .is_some_and(|only| !q.text.eq_ignore_ascii_case(only))
        {
            let mut empty = self.page.clone();
            empty.rows.clear();
            empty.total = 0;
            empty.returned = 0;
            return Ok(empty);
        }
        Ok(self.page.clone())
    }
}

/// Records the folder each fetch is asked to write into, and writes a small file there.
struct Recorder {
    dirs: Mutex<Vec<PathBuf>>,
}

impl Recorder {
    fn new() -> Self {
        Self {
            dirs: Mutex::new(Vec::new()),
        }
    }

    fn dirs(&self) -> Vec<PathBuf> {
        self.dirs.lock().map(|d| d.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl Transport for Recorder {
    async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> CoreResult<FetchedFile> {
        if let Ok(mut dirs) = self.dirs.lock() {
            dirs.push(req.dest_dir.clone());
        }
        progress(ProgressEvent {
            bytes_done: 4,
            total: 4,
            bytes_per_sec: 0.0,
            files: Vec::new(),
        });
        let io = |path: &std::path::Path| {
            let path = path.to_path_buf();
            move |source| CoreError::Io { path, source }
        };
        std::fs::create_dir_all(&req.dest_dir).map_err(io(&req.dest_dir))?;
        let path = req.dest_dir.join(&req.file_name);
        std::fs::write(&path, b"fake").map_err(io(&path))?;
        Ok(FetchedFile { path, bytes: 4 })
    }
}

/// Knows no show: a movie `get` never asks.
struct NoMetadata;

#[async_trait]
impl MetadataProvider for NoMetadata {
    async fn find_show(&self, _: &str, _: Option<u16>) -> CoreResult<Vec<ShowMatch>> {
        Ok(Vec::new())
    }
    async fn episodes(&self, _: u32, _: u32) -> CoreResult<Vec<Episode>> {
        Ok(Vec::new())
    }
    async fn seasons(&self, _: u32) -> CoreResult<Vec<u32>> {
        Ok(Vec::new())
    }
    async fn latest_aired_season(&self, _: u32) -> CoreResult<Option<u32>> {
        Ok(None)
    }
}

/// Babylon 5 (1993), whose season 5 has 22 aired episodes.
struct Babylon5;

fn babylon_episodes() -> Vec<Episode> {
    let past = Date {
        year: 1998,
        month: 3,
        day: 1,
    };
    (1..=22)
        .map(|number| Episode {
            season: 5,
            number,
            name: format!("Episode {number}"),
            airdate: Some(past),
            runtime_mins: Some(45),
            aired: true,
        })
        .collect()
}

#[async_trait]
impl MetadataProvider for Babylon5 {
    async fn find_show(&self, _: &str, _: Option<u16>) -> CoreResult<Vec<ShowMatch>> {
        Ok(vec![ShowMatch {
            tvmaze_id: 475,
            name: "Babylon 5".to_owned(),
            premiered_year: Some(1993),
            status: "Ended".to_owned(),
        }])
    }
    async fn episodes(&self, _: u32, season: u32) -> CoreResult<Vec<Episode>> {
        Ok(babylon_episodes()
            .into_iter()
            .filter(|e| e.season == season)
            .collect())
    }
    async fn seasons(&self, _: u32) -> CoreResult<Vec<u32>> {
        Ok(vec![5])
    }
    async fn latest_aired_season(&self, _: u32) -> CoreResult<Option<u32>> {
        Ok(Some(5))
    }
}

struct Ticks(AtomicUsize);

#[async_trait]
impl Clock for Ticks {
    fn now(&self) -> Duration {
        Duration::from_secs(self.0.fetch_add(1, Ordering::SeqCst) as u64)
    }
    async fn sleep(&self, _d: Duration) {}
}

// --- a movie ----------------------------------------------------------------------------------

struct MovieRig {
    app: Usenaut,
    transport: Arc<Recorder>,
    tmp: tempfile::TempDir,
}

fn movie_rig() -> Result<MovieRig, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\nmovies = \"{}/movies\"\n",
        tmp.path().display()
    ))?;
    let transport = Arc::new(Recorder::new());
    let app = Usenaut::new(
        config,
        secrets(),
        VideoPrefs::defaults()?,
        Deps {
            search: Arc::new(PageSearch::new(
                fixture_page("movie-dune-part-two.json")?,
                None,
            )),
            transport: transport.clone(),
            clock: Arc::new(Ticks(AtomicUsize::new(0))),
            home: tmp.path().join("home"),
            llm: None,
            metadata: Arc::new(NoMetadata),
        },
    );
    Ok(MovieRig {
        app,
        transport,
        tmp,
    })
}

#[tokio::test]
async fn a_movie_rows_destination_is_the_folder_its_fetch_writes_into() -> TestResult {
    let r = movie_rig()?;
    let mut s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let want = r.app.destination(&s, 0);
    assert_eq!(
        want,
        Some(r.tmp.path().join("movies").join("Dune Part Two (2024)"))
    );
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    let seen = r.transport.dirs();
    assert_eq!(seen.len(), 1);
    assert_eq!(want, Some(seen[0].clone()));
    Ok(())
}

#[tokio::test]
async fn a_row_that_is_not_on_the_page_has_no_destination() -> TestResult {
    let r = movie_rig()?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(r.app.destination(&s, s.shortlist.len()), None);
    assert_eq!(r.app.destination(&s, 99), None);
    assert!(r.app.destination(&s, s.shortlist.len() - 1).is_some());
    Ok(())
}

#[tokio::test]
async fn asking_where_a_pick_lands_fetches_and_writes_nothing() -> TestResult {
    let r = movie_rig()?;
    let s = r
        .app
        .start_get("dune part two", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let _ = r.app.destination(&s, 0);
    assert!(r.transport.dirs().is_empty());
    assert!(!r.tmp.path().join("movies").exists());
    Ok(())
}

// --- a RAR set --------------------------------------------------------------------------------

const TRYIT: [&str; 3] = [
    "tryit.rar.movie.part1.rar",
    "tryit.rar.movie.part2.rar",
    "tryit.rar.movie.part3.rar",
];

fn rar_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/rar")
        .join(name)
}

fn archive_page(files: &[&str]) -> Result<SearchPage, Box<dyn Error>> {
    let mut rows = Vec::new();
    for file in files {
        let size = std::fs::metadata(rar_fixture(file))?.len();
        let (name, ext) = file.rsplit_once('.').ok_or("no extension")?;
        rows.push(serde_json::json!({
            "hash": format!("hash-{file}"), "fn": name, "extension": format!(".{ext}"),
            "rawSize": size, "runtime": 0, "xres": 0, "yres": 0, "vcodec": "NONE",
            "alangs": null, "passwd": false, "virus": false, "poster": "poster@example.com",
            "subject": format!("\"{file}\" yEnc (1/1)"), "ts": 1_700_000_000,
            "type": "ARCHIVE", "sig": "sig",
        }));
    }
    Ok(serde_json::from_value(serde_json::json!({
        "sid": "sid", "results": rows.len(), "numPages": 1, "page": 1, "perPage": 250,
        "returned": rows.len(), "downURL": "https://farm.invalid/dl", "dlFarm": "auto",
        "dlPort": 443, "data": rows,
    }))?)
}

/// Serves fixture volumes by the file name asked for, and remembers where each was asked to go.
struct ArchiveTransport {
    dirs: Mutex<Vec<PathBuf>>,
}

#[async_trait]
impl Transport for ArchiveTransport {
    async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> CoreResult<FetchedFile> {
        let io = |path: &std::path::Path| {
            let path = path.to_path_buf();
            move |source| CoreError::Io { path, source }
        };
        if let Ok(mut dirs) = self.dirs.lock() {
            dirs.push(req.dest_dir.clone());
        }
        let bytes = std::fs::read(rar_fixture(&req.file_name)).map_err(io(&req.dest_dir))?;
        progress(ProgressEvent {
            bytes_done: bytes.len() as u64,
            total: bytes.len() as u64,
            bytes_per_sec: 0.0,
            files: Vec::new(),
        });
        std::fs::create_dir_all(&req.dest_dir).map_err(io(&req.dest_dir))?;
        let path = req.dest_dir.join(&req.file_name);
        std::fs::write(&path, &bytes).map_err(io(&path))?;
        Ok(FetchedFile {
            path,
            bytes: bytes.len() as u64,
        })
    }
}

/// What the archive tests assert: the destination asked for before the pick is the folder the
/// unpacked file is in after it, and not where the volumes went.
async fn archive_destination_matches_the_unpacked_file(
    templates: &str,
    folder: &str,
) -> TestResult {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\nmovies = \"{}/movies\"\n{templates}",
        tmp.path().display()
    ))?;
    let transport = Arc::new(ArchiveTransport {
        dirs: Mutex::new(Vec::new()),
    });
    let app = Usenaut::new(
        config,
        secrets(),
        VideoPrefs::defaults()?,
        Deps {
            search: Arc::new(PageSearch::new(archive_page(&TRYIT)?, None)),
            transport: transport.clone(),
            clock: Arc::new(Ticks(AtomicUsize::new(0))),
            home: tmp.path().join("home"),
            llm: None,
            metadata: Arc::new(NoMetadata),
        },
    )
    .with_file_type(FileType::Archive);
    let mut s = app
        .start_get("tryit rar movie", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    let dest = app.destination(&s, 0).ok_or("no destination")?;
    assert_eq!(app.destination(&s, 99), None);

    app.act(&mut s, Action::Pick(0), noop()).await?;
    let State::Done(path) = &s.state else {
        return Err(format!("not done: {:?}", s.state).into());
    };
    assert_eq!(path.parent(), Some(dest.as_path()));
    assert_eq!(dest, tmp.path().join("movies").join(folder));
    assert!(!dest.to_string_lossy().ends_with(".partial"), "{dest:?}");
    let dirs = transport.dirs.lock().map(|d| d.clone()).unwrap_or_default();
    assert!(!dirs.is_empty());
    assert!(
        dirs.iter().all(|d| *d != dest),
        "the volumes go to the partial folder, not {dest:?}: {dirs:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_rar_sets_destination_is_where_the_unpacked_file_ends_up_not_the_partial_folder()
-> TestResult {
    archive_destination_matches_the_unpacked_file("", "Tryit Rar Movie").await
}

#[tokio::test]
async fn a_rar_sets_destination_uses_the_fallback_extension_which_is_the_inner_files_here()
-> TestResult {
    archive_destination_matches_the_unpacked_file(
        "[downloads.templates]\nmovie = \"{title} [{ext}]/{title}.{ext}\"\n",
        "Tryit Rar Movie [mkv]",
    )
    .await
}

// --- a season ---------------------------------------------------------------------------------

struct SeasonRig {
    app: Usenaut,
    transport: Arc<Recorder>,
    tmp: tempfile::TempDir,
}

fn season_rig(extra: &str) -> Result<SeasonRig, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\ntv = \"{}/tv\"\n{extra}",
        tmp.path().display()
    ))?;
    let transport = Arc::new(Recorder::new());
    std::fs::create_dir_all(tmp.path().join("data"))?;
    let app = Usenaut::new(
        config,
        secrets(),
        VideoPrefs::defaults()?,
        Deps {
            search: Arc::new(PageSearch::new(
                fixture_page("season-babylon5-s05-p1.json")?,
                Some("babylon 5 s05"),
            )),
            transport: transport.clone(),
            clock: Arc::new(Ticks(AtomicUsize::new(0))),
            home: tmp.path().join("home"),
            llm: None,
            metadata: Arc::new(Babylon5),
        },
    )
    .with_history(History::open_in(&tmp.path().join("data"))?);
    Ok(SeasonRig {
        app,
        transport,
        tmp,
    })
}

async fn babylon(r: &SeasonRig) -> Result<SeasonSession, Box<dyn Error>> {
    Ok(r.app
        .start_get("babylon 5 s05", Authorisation::Asked, noop())
        .await?
        .into_season()?)
}

async fn pick_plan(r: &SeasonRig, s: SeasonSession, redownload: bool) -> TestResult {
    s.pick(
        0,
        PickedBy::Typed,
        redownload,
        &r.app,
        noop(),
        &CancelHandle::new(),
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn a_seasons_destination_is_the_folder_of_the_plans_first_episode_fetch() -> TestResult {
    let r = season_rig("")?;
    let season = babylon(&r).await?;
    let dest = r
        .app
        .season_destination(&season, 0)
        .ok_or("no destination")?;
    assert_eq!(
        dest,
        r.tmp
            .path()
            .join("tv")
            .join("Babylon 5 (1993)")
            .join("Season 05")
    );
    assert_eq!(r.app.season_destination(&season, 99), None);
    pick_plan(&r, season, false).await?;
    let seen = r.transport.dirs();
    assert_eq!(seen.len(), 22);
    assert_eq!(dest, seen[0]);
    Ok(())
}

#[tokio::test]
async fn the_seasons_destination_is_the_first_episodes_folder_not_the_last() -> TestResult {
    let r = season_rig("[downloads.templates]\ntv = \"{show}/E{episode:02}/{show}.{ext}\"\n")?;
    let season = babylon(&r).await?;
    let dest = r
        .app
        .season_destination(&season, 0)
        .ok_or("no destination")?;
    assert_eq!(dest, r.tmp.path().join("tv").join("Babylon 5").join("E01"));
    pick_plan(&r, season, false).await?;
    let seen = r.transport.dirs();
    assert_eq!(seen.len(), 22);
    assert!(seen.contains(&dest), "{seen:?}");
    assert!(
        seen.contains(&r.tmp.path().join("tv/Babylon 5/E22")),
        "{seen:?}"
    );
    Ok(())
}

#[tokio::test]
async fn the_fetch_count_leaves_out_what_history_has_unless_redownloading() -> TestResult {
    let r = season_rig("")?;
    let history = History::open_in(&r.tmp.path().join("data"))?;
    for n in 1..=3 {
        history.record_download(&DownloadRecord {
            at: "2026-12-09 20:00".to_owned(),
            choice: None,
            kind: MediaKind::Tv,
            title: "Babylon 5".to_owned(),
            year: Some(1993),
            season: Some(5),
            episode: Some(n),
            path: r.tmp.path().join(format!("old{n}.mkv")),
            size: 4,
            release: "earlier.mkv".to_owned(),
            group: None,
            score: 1,
            breakdown: Vec::new(),
        })?;
    }
    let season = babylon(&r).await?;
    assert_eq!(season.plans[0].already_have, [1, 2, 3]);
    assert_eq!(season.fetch_count(0, false), 19);
    assert_eq!(season.fetch_count(0, true), 22);
    assert_eq!(season.fetch_count(99, false), 0);
    pick_plan(&r, season, false).await?;
    assert_eq!(r.transport.dirs().len(), 19);
    let again = babylon(&r).await?;
    assert_eq!(again.fetch_count(0, true), 22);
    pick_plan(&r, again, true).await?;
    assert_eq!(r.transport.dirs().len(), 19 + 22);
    Ok(())
}
