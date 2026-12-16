//! Acceptance tests for HTF-04: `get` of a RAR set, over fakes only. The transport serves the
//! committed fixture volumes (`tests/fixtures/rar/`) by file name, so the set really is
//! unpacked; nothing here touches the network.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use usenaut_core::config::Config;
use usenaut_core::download::{FetchRequest, FetchedFile, ProgressEvent, ProgressSink, Transport};
use usenaut_core::easynews::{Clock, FileType, SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::{Error as CoreError, Result as CoreResult};
use usenaut_core::get::{Action, Authorisation, Deps, Session, State, Usenaut};
use usenaut_core::history::History;
use usenaut_core::metadata::{Episode, MetadataProvider, MovieMatch, ShowMatch};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::secrets::{EasynewsCredentials, Secret, Secrets};

type TestResult = Result<(), Box<dyn Error>>;

const TRYIT: [&str; 3] = [
    "tryit.rar.movie.part1.rar",
    "tryit.rar.movie.part2.rar",
    "tryit.rar.movie.part3.rar",
];
/// The resolution tag the "meets the bar" sets carry in their names; the transport drops it to
/// find the fixture volume.
const RES_TAG: &str = ".1080p";
const SET4: [&str; 3] = ["set4.rar", "set4.r00", "set4.r01"];
const COMP: [&str; 3] = ["comp5.part1.rar", "comp5.part2.rar", "comp5.part3.rar"];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/rar")
        .join(name)
}

fn payload() -> Vec<u8> {
    (0..262_144_u64).map(|i| (i % 251) as u8).collect()
}

/// A search page whose rows are the volumes in `files`, each as big as its file.
fn page_of(files: &[&str]) -> Result<SearchPage, Box<dyn Error>> {
    page_named(files, "", None)
}

/// As [`page_of`], but each row's name carries `tag` after the title (`tryit.rar.movie` + tag),
/// and each volume claims `size` bytes when given. The transport still serves the fixture.
fn page_named(
    files: &[&str],
    tag: &str,
    size_each: Option<u64>,
) -> Result<SearchPage, Box<dyn Error>> {
    let mut rows = Vec::new();
    for file in files {
        let size = match size_each {
            Some(size) => size,
            None => std::fs::metadata(fixture(file))?.len(),
        };
        let shown = file.replacen("tryit.rar.movie", &format!("tryit.rar.movie{tag}"), 1);
        let file = shown.as_str();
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

struct FakeSearch {
    page: SearchPage,
    seen: Mutex<Vec<(String, FileType)>>,
}

#[async_trait]
impl SearchBackend for FakeSearch {
    async fn search(&self, q: &SearchQuery) -> CoreResult<SearchPage> {
        if let Ok(mut seen) = self.seen.lock() {
            seen.push((q.text.clone(), q.file_type));
        }
        Ok(self.page.clone())
    }
}

/// Serves fixture volumes by the file name asked for.
struct ArchiveTransport {
    fetched: Mutex<Vec<String>>,
    urls: Mutex<Vec<Secret>>,
    /// Fails the first fetch of this file with a stale signature.
    stale_once: Mutex<Option<String>>,
    /// Flips the byte at this offset of this file as it is served.
    corrupt: Option<(String, usize)>,
}

impl ArchiveTransport {
    fn new() -> Self {
        Self {
            fetched: Mutex::new(Vec::new()),
            urls: Mutex::new(Vec::new()),
            stale_once: Mutex::new(None),
            corrupt: None,
        }
    }

    fn fetched(&self) -> Vec<String> {
        self.fetched.lock().map(|f| f.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl Transport for ArchiveTransport {
    async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> CoreResult<FetchedFile> {
        let io = |path: &Path| {
            let path = path.to_path_buf();
            move |source| CoreError::Io { path, source }
        };
        let stale = self
            .stale_once
            .lock()
            .ok()
            .and_then(|mut s| s.take_if(|f| *f == req.file_name));
        if let Ok(mut fetched) = self.fetched.lock() {
            fetched.push(req.file_name.clone());
        }
        if let Ok(mut urls) = self.urls.lock() {
            urls.push(req.url.clone());
        }
        if stale.is_some() {
            return Err(CoreError::AuthOrStaleSig);
        }
        let served = req.file_name.replace(RES_TAG, "");
        let mut bytes = std::fs::read(fixture(&served)).map_err(io(&req.dest_dir))?;
        if let Some((file, at)) = &self.corrupt
            && *file == req.file_name
        {
            bytes[*at] ^= 1;
        }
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

struct Ticks(AtomicUsize);

#[async_trait]
impl Clock for Ticks {
    fn now(&self) -> Duration {
        Duration::from_secs(self.0.fetch_add(1, Ordering::SeqCst) as u64)
    }
    async fn sleep(&self, _d: Duration) {}
}

struct Rig {
    app: Usenaut,
    search: Arc<FakeSearch>,
    transport: Arc<ArchiveTransport>,
    tmp: tempfile::TempDir,
}

impl Rig {
    fn movies(&self) -> PathBuf {
        self.tmp.path().join("movies")
    }

    fn partial(&self) -> PathBuf {
        self.movies().join(".usenaut-partial")
    }

    /// Every file under `dir`, relative to it, sorted.
    fn files_under(dir: &Path) -> Vec<String> {
        fn walk(dir: &Path, base: &Path, into: &mut Vec<String>) {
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
}

fn rig(files: &[&str], transport: ArchiveTransport) -> Result<Rig, Box<dyn Error>> {
    rig_with(page_of(files)?, transport, "", Arc::new(NoMetadata))
}

/// A rig over `page`, with `extra` TOML appended to the config and `metadata` for the film.
fn rig_with(
    page: SearchPage,
    transport: ArchiveTransport,
    extra: &str,
    metadata: Arc<dyn MetadataProvider>,
) -> Result<Rig, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\nmovies = \"{}/movies\"\n{extra}",
        tmp.path().display()
    ))?;
    let secrets = Secrets {
        easynews: EasynewsCredentials {
            username: "tester".to_owned(),
            password: Secret::new("pw-SENTINEL"),
        },
        tmdb_api_key: None,
        indexer_api_key: None,
    };
    let search = Arc::new(FakeSearch {
        page,
        seen: Mutex::new(Vec::new()),
    });
    let transport = Arc::new(transport);
    let app = Usenaut::new(
        config,
        secrets,
        VideoPrefs::defaults()?,
        Deps {
            search: search.clone(),
            transport: transport.clone(),
            clock: Arc::new(Ticks(AtomicUsize::new(0))),
            home: tmp.path().join("home"),
            llm: None,
            metadata,
        },
    )
    .with_file_type(FileType::Archive);
    Ok(Rig {
        app,
        search,
        transport,
        tmp,
    })
}

fn noop() -> ProgressSink {
    Arc::new(|_| {})
}

async fn session(r: &Rig, text: &str) -> Result<Session, Box<dyn Error>> {
    Ok(r.app
        .start_get(text, Authorisation::Asked, noop())
        .await?
        .into_session()?)
}

#[tokio::test]
async fn picking_a_rar5_set_leaves_one_movie_file_with_the_payload_and_no_partial_directory()
-> TestResult {
    let r = rig(&TRYIT, ArchiveTransport::new())?;
    let mut s = session(&r, "tryit rar movie").await?;
    assert_eq!(s.state, State::Choosing);
    assert_eq!(s.shortlist.len(), 1, "one set, not three volumes");
    r.app.act(&mut s, Action::Pick(0), noop()).await?;

    let want = r
        .movies()
        .join("Tryit Rar Movie")
        .join("Tryit Rar Movie.mkv");
    assert_eq!(s.state, State::Done(want.clone()));
    assert_eq!(std::fs::read(&want)?, payload());
    assert_eq!(
        Rig::files_under(&r.movies()),
        vec!["Tryit Rar Movie/Tryit Rar Movie.mkv".to_owned()]
    );
    assert!(!r.partial().exists(), "the partial directory is gone");
    // Searched for archives, and the volumes came in order.
    let seen = r.search.seen.lock().map(|s| s.clone()).unwrap_or_default();
    assert!(
        seen.iter().all(|(_, t)| *t == FileType::Archive),
        "{seen:?}"
    );
    assert_eq!(r.transport.fetched(), TRYIT.map(str::to_owned).to_vec());
    Ok(())
}

#[tokio::test]
async fn picking_a_rar4_set_with_old_volume_names_unpacks_it_too() -> TestResult {
    let r = rig(&SET4, ArchiveTransport::new())?;
    let mut s = session(&r, "set4").await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    let want = r.movies().join("Set4").join("Set4.mkv");
    assert_eq!(s.state, State::Done(want.clone()));
    assert_eq!(std::fs::read(&want)?, payload());
    assert!(!r.partial().exists());
    Ok(())
}

#[tokio::test]
async fn a_compressed_set_stops_after_one_fetch_and_says_why() -> TestResult {
    let r = rig(&COMP, ArchiveTransport::new())?;
    let mut s = session(&r, "comp5").await?;
    let err = r
        .app
        .act(&mut s, Action::Pick(0), noop())
        .await
        .err()
        .ok_or("the pick should fail")?;
    let said = err.to_string();
    assert!(said.contains("cannot unpack comp5: compressed"), "{said}");
    assert_eq!(r.transport.fetched(), vec![COMP[0].to_owned()]);
    assert!(matches!(s.state, State::Failed(_)));
    assert!(
        Rig::files_under(&r.movies()).is_empty(),
        "nothing is left behind: {:?}",
        Rig::files_under(&r.movies())
    );
    Ok(())
}

#[tokio::test]
async fn a_failed_extract_leaves_the_volumes_and_names_their_directory() -> TestResult {
    let mut transport = ArchiveTransport::new();
    transport.corrupt = Some((TRYIT[1].to_owned(), 50_000));
    let r = rig(&TRYIT, transport)?;
    let mut s = session(&r, "tryit rar movie").await?;
    let err = r
        .app
        .act(&mut s, Action::Pick(0), noop())
        .await
        .err()
        .ok_or("the pick should fail")?;
    let said = err.to_string();
    assert!(said.contains("CRC mismatch"), "{said}");
    let dir = r.partial().join("tryit.rar.movie");
    assert!(said.contains(&dir.display().to_string()), "{said}");
    assert_eq!(Rig::files_under(&r.movies()).len(), 3);
    for volume in TRYIT {
        assert!(dir.join(volume).exists(), "{volume} stays for a rerun");
    }
    Ok(())
}

#[tokio::test]
async fn a_rerun_fetches_only_the_volumes_not_already_there() -> TestResult {
    let r = rig(&TRYIT, ArchiveTransport::new())?;
    let dir = r.partial().join("tryit.rar.movie");
    std::fs::create_dir_all(&dir)?;
    std::fs::copy(fixture(TRYIT[0]), dir.join(TRYIT[0]))?;
    let mut s = session(&r, "tryit rar movie").await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(
        r.transport.fetched(),
        vec![TRYIT[1].to_owned(), TRYIT[2].to_owned()]
    );
    assert_eq!(
        std::fs::read(r.movies().join("Tryit Rar Movie/Tryit Rar Movie.mkv"))?,
        payload()
    );
    Ok(())
}

#[tokio::test]
async fn a_stale_signature_on_a_volume_is_retried_once_after_a_fresh_archive_search() -> TestResult
{
    let transport = ArchiveTransport::new();
    if let Ok(mut stale) = transport.stale_once.lock() {
        *stale = Some(TRYIT[1].to_owned());
    }
    let r = rig(&TRYIT, transport)?;
    let mut s = session(&r, "tryit rar movie").await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert!(matches!(s.state, State::Done(_)));
    let seen = r.search.seen.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(
        seen.len(),
        2,
        "the first search and one fresh one: {seen:?}"
    );
    assert!(seen.iter().all(|(_, t)| *t == FileType::Archive));
    assert_eq!(r.transport.fetched().len(), 4);
    Ok(())
}

#[tokio::test]
async fn history_records_the_set_name_as_the_release_and_the_final_path() -> TestResult {
    let mut r = rig(&TRYIT, ArchiveTransport::new())?;
    let db = r.tmp.path().join("history.sqlite");
    r.app = r.app.with_history(History::open(&db)?);
    let mut s = session(&r, "tryit rar movie").await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    let State::Done(path) = &s.state else {
        return Err("not done".into());
    };
    let e = History::open(&db)?.explain(path)?.ok_or("no explanation")?;
    assert_eq!(e.release, "tryit.rar.movie");
    Ok(())
}

#[tokio::test]
async fn a_tv_request_is_refused_before_anything_is_searched() -> TestResult {
    let r = rig(&TRYIT, ArchiveTransport::new())?;
    let err = r
        .app
        .start_get("babylon 5 s03e01", Authorisation::Asked, noop())
        .await
        .err()
        .ok_or("a TV request should be refused")?;
    assert!(err.to_string().contains("movies only"), "{err}");
    assert!(r.search.seen.lock().map(|s| s.is_empty()).unwrap_or(false));
    Ok(())
}

#[tokio::test]
async fn a_volume_of_the_wrong_size_in_the_directory_is_fetched_again() -> TestResult {
    let r = rig(&TRYIT, ArchiveTransport::new())?;
    let dir = r.partial().join("tryit.rar.movie");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(TRYIT[1]), b"short and wrong")?;
    let mut s = session(&r, "tryit rar movie").await?;
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    assert_eq!(r.transport.fetched(), TRYIT.map(str::to_owned).to_vec());
    assert_eq!(
        std::fs::read(r.movies().join("Tryit Rar Movie/Tryit Rar Movie.mkv"))?,
        payload()
    );
    Ok(())
}

#[tokio::test]
async fn a_crc_mismatch_says_to_delete_the_directory_to_download_again() -> TestResult {
    let mut transport = ArchiveTransport::new();
    transport.corrupt = Some((TRYIT[1].to_owned(), 50_000));
    let r = rig(&TRYIT, transport)?;
    let mut s = session(&r, "tryit rar movie").await?;
    let said = r
        .app
        .act(&mut s, Action::Pick(0), noop())
        .await
        .err()
        .ok_or("the pick should fail")?
        .to_string();
    assert!(said.contains("delete it to download again"), "{said}");
    // Another kind of failure does not say so.
    let r = rig(&COMP, ArchiveTransport::new())?;
    let mut s = session(&r, "comp5").await?;
    let said = r
        .app
        .act(&mut s, Action::Pick(0), noop())
        .await
        .err()
        .ok_or("the pick should fail")?
        .to_string();
    assert!(!said.contains("delete"), "{said}");
    Ok(())
}

/// Knows one film, whatever the title it is asked for.
struct OneFilm;

#[async_trait]
impl MetadataProvider for OneFilm {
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
    async fn find_movie(&self, _: &str, _: Option<u16>) -> CoreResult<Option<Vec<MovieMatch>>> {
        Ok(Some(vec![MovieMatch {
            released: true,
            tmdb_id: 1,
            title: "Tryit Rar Movie".to_owned(),
            year: Some(2001),
            popularity: 1.0,
            runtime_mins: Some(100),
        }]))
    }
}

#[tokio::test]
async fn tmdbs_title_for_the_film_is_what_the_sets_are_matched_and_named_by() -> TestResult {
    let mut r = rig(&TRYIT, ArchiveTransport::new())?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\nmovies = \"{}/movies\"\n",
        r.tmp.path().display()
    ))?;
    r.app = Usenaut::new(
        config,
        Secrets {
            easynews: EasynewsCredentials {
                username: "tester".to_owned(),
                password: Secret::new("pw-SENTINEL"),
            },
            tmdb_api_key: None,
            indexer_api_key: None,
        },
        VideoPrefs::defaults()?,
        Deps {
            search: r.search.clone(),
            transport: r.transport.clone(),
            clock: Arc::new(Ticks(AtomicUsize::new(0))),
            home: r.tmp.path().join("home"),
            llm: None,
            metadata: Arc::new(OneFilm),
        },
    )
    .with_file_type(FileType::Archive);
    // The typed words match no set; the film TMDB names does.
    let mut s = session(&r, "zzz").await?;
    assert_eq!(s.shortlist.len(), 1, "{:?}", s.state);
    r.app.act(&mut s, Action::Pick(0), noop()).await?;
    let want = r
        .movies()
        .join("Tryit Rar Movie (2001)")
        .join("Tryit Rar Movie (2001).mkv");
    assert_eq!(s.state, State::Done(want));
    Ok(())
}

#[tokio::test]
async fn a_dropped_set_is_named_by_the_set_in_an_explanation() -> TestResult {
    let both: Vec<&str> = TRYIT.iter().chain(SET4.iter()).copied().collect();
    let r = rig(&both, ArchiveTransport::new())?;
    let mut s = session(&r, "tryit rar movie").await?;
    assert_eq!(s.shortlist.len(), 1);
    r.app.act(&mut s, Action::Explain(0), noop()).await?;
    let lines = s.explanation.clone().ok_or("no explanation")?;
    let dropped = lines
        .iter()
        .find(|l| l.contains("title mismatch"))
        .ok_or_else(|| format!("no dropped set in {lines:?}"))?;
    assert_eq!(dropped.trim(), "set4  [title mismatch]", "{lines:?}");
    Ok(())
}

// HTF-10: `--yes` with `on_clear_winner = "auto"` takes a set only when it meets the bar.

const AUTO: &str = "[behaviour]\non_clear_winner = \"auto\"\nclear_winner_margin = 0.0\n";

#[tokio::test]
async fn a_set_below_the_bar_is_not_fetched_under_auto_and_says_why() -> TestResult {
    // No resolution in the name: graded below every bar.
    let r = rig_with(
        page_of(&TRYIT)?,
        ArchiveTransport::new(),
        AUTO,
        Arc::new(OneFilm),
    )?;
    let s = r
        .app
        .start_get("tryit rar movie", Authorisation::PreAuthorised, noop())
        .await?
        .into_session()?;
    assert_eq!(s.state, State::Choosing, "{:?}", s.banners);
    assert!(r.transport.fetched().is_empty(), "nothing is downloaded");
    assert!(
        s.banners
            .iter()
            .any(|b| b == "--yes ignored: the best pick is below your 1080p bar"),
        "{:?}",
        s.banners
    );
    assert!(!r.app.would_fetch_at_once(&s));
    Ok(())
}

#[tokio::test]
async fn a_set_that_meets_the_bar_is_fetched_at_once_under_auto() -> TestResult {
    let r = rig_with(
        page_named(&TRYIT, RES_TAG, Some(3_000_000_000))?,
        ArchiveTransport::new(),
        AUTO,
        Arc::new(OneFilm),
    )?;
    let s = r
        .app
        .start_get("tryit rar movie", Authorisation::PreAuthorised, noop())
        .await?
        .into_session()?;
    assert!(
        matches!(s.state, State::Done(_)),
        "{:?} {:?}",
        s.state,
        s.banners
    );
    assert!(
        !s.banners.iter().any(|b| b.contains("--yes ignored")),
        "{:?}",
        s.banners
    );
    assert!(r.app.would_fetch_at_once(&s));
    Ok(())
}

struct SearchByType {
    empty: SearchPage,
    volumes: SearchPage,
    original: SearchPage,
    queries: Mutex<Vec<(String, FileType)>>,
}
#[async_trait]
impl SearchBackend for SearchByType {
    async fn search(&self, q: &SearchQuery) -> CoreResult<SearchPage> {
        if let Ok(mut seen) = self.queries.lock() {
            seen.push((q.text.clone(), q.file_type));
        }
        if q.file_type == FileType::Archive && q.text == "tryit rar movie 2001" {
            Ok(self.volumes.clone())
        } else if q.file_type == FileType::Archive && q.text == "tryit rar movie" {
            Ok(self.original.clone())
        } else {
            Ok(self.empty.clone())
        }
    }
}

struct PickArchiveMove;
#[async_trait]
impl usenaut_core::llm::LlmClient for PickArchiveMove {
    async fn chat_json(
        &self,
        _: &usenaut_core::llm::Job,
        _: &str,
        _: &str,
        schema_name: &str,
        schema: &serde_json::Value,
    ) -> CoreResult<serde_json::Value> {
        match schema_name {
            "next_move" => {
                let id = schema["properties"]["move"]["enum"]
                    .as_array()
                    .and_then(|ids| ids.iter().rev().nth(1))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("stop");
                Ok(
                    serde_json::json!({"move":id,"reason":"try the remaining archive title","question":"","options":[]}),
                )
            }
            "advice" => Ok(serde_json::json!({"order":[]})),
            _ => Err(CoreError::LlmInvalid {
                detail: "unused fixture schema".into(),
            }),
        }
    }
}

#[tokio::test]
async fn confirmed_archive_move_keeps_the_signing_source_of_each_volume() -> TestResult {
    assert_archive_move(&[], &TRYIT, "tryit rar movie 2001").await
}

#[tokio::test]
async fn split_and_overlapping_archive_routes_keep_every_volume() -> TestResult {
    assert_archive_move(&TRYIT[..1], &TRYIT, "tryit rar movie").await?;
    assert_archive_move(&TRYIT[..1], &TRYIT[1..], "tryit rar movie").await
}

async fn assert_archive_move(original: &[&str], extra: &[&str], head_query: &str) -> TestResult {
    let temp = tempfile::tempdir()?;
    let config = Config::from_toml_str(&format!(
        "[downloads]\nmovies=\"{}/movies\"\n[behaviour]\nmax_agent_steps=1",
        temp.path().display()
    ))?;
    let volumes = page_of(extra)?;
    let mut original = page_of(original)?;
    for row in &mut original.rows {
        row.sig = Secret::new("first-volume-sig");
    }
    let mut empty = volumes.clone();
    empty.rows.clear();
    let search = Arc::new(SearchByType {
        empty,
        volumes,
        original,
        queries: Mutex::new(vec![]),
    });
    let transport = Arc::new(ArchiveTransport::new());
    let app = Usenaut::new(
        config,
        Secrets {
            easynews: EasynewsCredentials {
                username: "tester".into(),
                password: Secret::new("pw-SENTINEL"),
            },
            tmdb_api_key: None,
            indexer_api_key: None,
        },
        VideoPrefs::defaults()?,
        Deps {
            search: search.clone(),
            transport: transport.clone(),
            clock: Arc::new(Ticks(AtomicUsize::new(0))),
            home: temp.path().into(),
            llm: Some(Arc::new(PickArchiveMove)),
            metadata: Arc::new(OneFilm),
        },
    );
    let mut session = app
        .start_get("tryit rar movie", Authorisation::Asked, noop())
        .await?
        .into_session()?;
    assert_eq!(session.shortlist.len(), 1);
    assert_eq!(session.provenance(0).map(|p| p.query()), Some(head_query));
    assert_eq!(
        session.shortlist[0]
            .candidate
            .archive
            .as_ref()
            .map(|a| a.volumes.len()),
        Some(3)
    );
    if head_query.ends_with("2001") {
        assert!(matches!(
            session.provenance(0),
            Some(usenaut_core::ladder::Provenance::Inkling { step: 1, .. })
        ));
    }
    assert!(transport.fetched().is_empty());
    app.act(&mut session, Action::Pick(0), noop()).await?;
    assert_eq!(transport.fetched(), TRYIT);
    if head_query == "tryit rar movie" {
        let urls = transport.urls.lock().map_err(|_| "missing download log")?;
        assert!(urls[0].expose().contains("first-volume-sig"));
        assert!(
            urls[1..]
                .iter()
                .all(|url| !url.expose().contains("first-volume-sig"))
        );
    }
    let queries = search.queries.lock().map_err(|_| "missing search log")?;
    for name in ["tryit rar movie", "tryit rar movie 2001"] {
        assert_eq!(
            queries
                .iter()
                .filter(|(q, kind)| q == name && *kind == FileType::Archive)
                .count(),
            1
        );
    }
    Ok(())
}
