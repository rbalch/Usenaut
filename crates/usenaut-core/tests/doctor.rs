//! Acceptance tests for G-09: `doctor::run` with fakes and temp dirs.

use std::error::Error as StdError;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use usenaut_core::config::{Config, LlmConfig};
use usenaut_core::doctor::{
    self, Check, Deps, HttpLlmProbe, LlmProbe, ProbeResult, Report, Status,
};
use usenaut_core::easynews::{SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::{Error, Result};
use usenaut_core::indexer::{Indexer, IndexerRelease, PostedFile};
use usenaut_core::secrets::Secrets;

type TestResult = std::result::Result<(), Box<dyn StdError>>;

const PASS: &str = "pw-SENTINEL";
const USER: &str = "user-SENTINEL";
const LLM_HOST: &str = "llm-sentinel-host.invalid";
const GB: u64 = 1_000_000_000;

struct Setup {
    root: tempfile::TempDir,
}

impl Setup {
    /// A config dir with a valid config (downloads under the temp dir, an unresolvable
    /// sentinel LLM host) and no secrets file.
    fn new() -> std::result::Result<Self, Box<dyn StdError>> {
        let root = tempfile::tempdir()?;
        let me = Self { root };
        for d in ["tv", "movies", "music"] {
            std::fs::create_dir_all(me.root.path().join("dl").join(d))?;
        }
        std::fs::create_dir_all(me.cfg_dir())?;
        me.write_config(&format!("http://{LLM_HOST}:9/v1"))?;
        Ok(me)
    }

    fn cfg_dir(&self) -> PathBuf {
        self.root.path().join("cfg/usenaut")
    }

    fn dl(&self, kind: &str) -> PathBuf {
        self.root.path().join("dl").join(kind)
    }

    fn write_config(&self, llm_url: &str) -> std::io::Result<()> {
        std::fs::write(
            self.cfg_dir().join("config.toml"),
            format!(
                "[llm]\nbase_url = \"{llm_url}\"\n[downloads]\ntv = \"{}\"\nmovies = \"{}\"\nmusic = \"{}\"\n",
                self.dl("tv").display(),
                self.dl("movies").display(),
                self.dl("music").display()
            ),
        )
    }

    fn write_secrets(&self, text: &str, mode: u32) -> std::io::Result<PathBuf> {
        let p = self.cfg_dir().join("secrets.toml");
        std::fs::write(&p, text)?;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode))?;
        Ok(p)
    }

    fn file_secrets(&self) -> std::io::Result<PathBuf> {
        self.write_secrets(
            &format!("[easynews]\nusername=\"{USER}\"\npassword=\"{PASS}\"\n"),
            0o600,
        )
    }

    fn env(&self, user: bool, pass: bool) -> impl Fn(&str) -> Option<String> + use<> {
        let xdg = self.root.path().join("cfg").to_string_lossy().into_owned();
        move |k: &str| match k {
            "XDG_CONFIG_HOME" => Some(xdg.clone()),
            "USENAUT_EASYNEWS_USER" if user => Some(USER.to_owned()),
            "USENAUT_EASYNEWS_PASS" if pass => Some(PASS.to_owned()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
enum Search {
    Page,
    Auth,
    Http(u16),
    FactoryFails,
}

struct FakeBackend(Search);

#[async_trait]
impl SearchBackend for FakeBackend {
    async fn search(&self, q: &SearchQuery) -> Result<SearchPage> {
        assert!(q.per_page <= 10, "doctor must ask for a small page");
        match self.0 {
            Search::Auth => Err(Error::EasynewsAuth),
            Search::Http(status) => Err(Error::EasynewsHttp { status }),
            _ => serde_json::from_str(
                r#"{"sid":"s","results":0,"numPages":1,"page":1,"perPage":1,"returned":0,
                    "downURL":"x","dlFarm":"f","dlPort":"1","data":[]}"#,
            )
            .map_err(|e| Error::EasynewsParse {
                detail: e.to_string(),
            }),
        }
    }
}

/// What the fake indexer answers to `movie_by_imdb`.
#[derive(Clone, Copy)]
enum Lookup {
    Answers,
    BadKey,
}

type Calls = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

struct FakeIndexer {
    lookup: Lookup,
    calls: Calls,
}

#[async_trait]
impl Indexer for FakeIndexer {
    async fn movie_by_imdb(&self, imdb_id: &str) -> Result<Vec<IndexerRelease>> {
        if let Ok(mut v) = self.calls.lock() {
            v.push(imdb_id.to_owned());
        }
        match self.lookup {
            Lookup::Answers => Ok(Vec::new()),
            Lookup::BadKey => Err(Error::Indexer {
                code: 107,
                description: "Account Flagged - Logon To View Reason".to_owned(),
            }),
        }
    }
    async fn movie_by_title(&self, _: &str) -> Result<Vec<IndexerRelease>> {
        Err(Error::Unsupported {
            what: "doctor must not search by title".to_owned(),
        })
    }
    async fn files(&self, _: &str) -> Result<Vec<PostedFile>> {
        Err(Error::Unsupported {
            what: "doctor must not fetch an NZB".to_owned(),
        })
    }
}

/// An indexer factory for the tests that are not about the indexer.
fn no_indexer(_: &Config, _: &Secrets) -> Result<Box<dyn Indexer>> {
    Err(Error::Unsupported {
        what: "no indexer in this test".to_owned(),
    })
}

struct FakeProbe(ProbeResult);

#[async_trait]
impl LlmProbe for FakeProbe {
    async fn probe(&self) -> ProbeResult {
        self.0.clone()
    }
}

async fn run_with(
    env: &dyn Fn(&str) -> Option<String>,
    live: bool,
    search: Search,
    probe: ProbeResult,
    free: u64,
) -> Report {
    run_counted(env, live, search, probe, free).await.0
}

/// As `run_with`, also returning how many search backends doctor built.
async fn run_counted(
    env: &dyn Fn(&str) -> Option<String>,
    live: bool,
    search: Search,
    probe: ProbeResult,
    free: u64,
) -> (Report, usize) {
    let built = AtomicUsize::new(0);
    let factory = |_: &Config, _: &Secrets| -> Result<Box<dyn SearchBackend>> {
        built.fetch_add(1, Ordering::SeqCst);
        match search {
            Search::FactoryFails => Err(Error::EasynewsRequest {
                message: "the base URL is not a valid http(s) URL".to_owned(),
            }),
            other => Ok(Box::new(FakeBackend(other))),
        }
    };
    let probe = move |_: &LlmConfig| -> Box<dyn LlmProbe> { Box::new(FakeProbe(probe.clone())) };
    let free_space = move |_: &Path| -> std::io::Result<u64> { Ok(free) };
    let report = doctor::run(
        env,
        live,
        &Deps {
            search: &factory,
            indexer: &no_indexer,
            llm: &probe,
            free_space: &free_space,
        },
    )
    .await;
    (report, built.load(Ordering::SeqCst))
}

async fn healthy(s: &Setup, live: bool) -> Report {
    let env = s.env(true, true);
    run_with(&env, live, Search::Page, ProbeResult::Answered, 500 * GB).await
}

fn check<'a>(r: &'a Report, name: &str) -> std::result::Result<&'a Check, String> {
    r.checks
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("no check named {name}: {:?}", names(r)))
}

fn names(r: &Report) -> Vec<&str> {
    r.checks.iter().map(|c| c.name.as_str()).collect()
}

fn hint(c: &Check) -> &str {
    c.fix_hint.as_deref().unwrap_or("")
}

#[tokio::test]
async fn healthy_setup_with_env_has_no_failures() -> TestResult {
    let s = Setup::new()?;
    let r = healthy(&s, false).await;
    assert!(!r.has_failures(), "{r:?}");
    for n in [
        "secrets",
        "config",
        "prefs",
        "downloads tv",
        "downloads movies",
        "downloads music",
    ] {
        assert_eq!(check(&r, n)?.status, Status::Ok, "{n}: {r:?}");
    }
    assert_eq!(check(&r, "tmdb key")?.status, Status::Warn);
    assert!(check(&r, "easynews").is_err(), "easynews is live only");
    assert!(check(&r, "llm").is_err(), "llm is live only");
    Ok(())
}

#[tokio::test]
async fn secrets_file_at_0644_fails_with_chmod_hint() -> TestResult {
    let s = Setup::new()?;
    let p = s.write_secrets("[easynews]\nusername=\"u\"\npassword=\"p\"\n", 0o644)?;
    let env = s.env(false, false);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Fail);
    assert_eq!(hint(c), format!("chmod 600 {}", p.display()));
    assert!(c.detail.contains("0644"), "{}", c.detail);
    assert!(r.has_failures());
    Ok(())
}

#[tokio::test]
async fn a_0644_file_fails_even_with_both_env_overrides() -> TestResult {
    let s = Setup::new()?;
    s.write_secrets("", 0o644)?;
    let env = s.env(true, true);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    assert_eq!(check(&r, "secrets")?.status, Status::Fail, "{r:?}");
    assert!(r.has_failures());
    Ok(())
}

#[tokio::test]
async fn env_overrides_without_a_file_are_ok_and_say_environment() -> TestResult {
    let s = Setup::new()?;
    let r = healthy(&s, false).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Ok);
    assert!(c.detail.contains("environment"), "{}", c.detail);
    Ok(())
}

#[tokio::test]
async fn file_only_says_file_and_partial_env_says_mixed() -> TestResult {
    let s = Setup::new()?;
    s.file_secrets()?;
    let none = s.env(false, false);
    let r = run_with(&none, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Ok, "{r:?}");
    assert!(c.detail.contains("file"), "{}", c.detail);
    assert!(!c.detail.contains("environment") && !c.detail.contains("mixed"));

    let some = s.env(true, false);
    let r = run_with(&some, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Ok);
    assert!(c.detail.contains("mixed"), "{}", c.detail);
    Ok(())
}

#[tokio::test]
async fn missing_secrets_fail_naming_the_file_and_the_env_vars() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(false, false);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Fail);
    let text = format!("{} {}", c.detail, hint(c));
    assert!(text.contains("secrets.toml"), "{text}");
    assert!(text.contains("USENAUT_EASYNEWS_USER"), "{text}");
    assert!(text.contains("USENAUT_EASYNEWS_PASS"), "{text}");
    assert!(r.has_failures());
    Ok(())
}

#[tokio::test]
async fn a_secrets_file_that_does_not_parse_fails_without_its_text() -> TestResult {
    let s = Setup::new()?;
    s.write_secrets(&format!("password = \"{PASS}\" oops"), 0o600)?;
    let env = s.env(false, false);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Fail);
    assert!(!c.detail.contains(PASS) && !hint(c).contains(PASS));
    Ok(())
}

#[tokio::test]
async fn bad_config_and_bad_prefs_fail_with_the_loader_error() -> TestResult {
    let s = Setup::new()?;
    std::fs::write(s.cfg_dir().join("config.toml"), "bogus_key = 1\n")?;
    std::fs::create_dir_all(s.cfg_dir().join("prefs"))?;
    std::fs::write(s.cfg_dir().join("prefs/video.toml"), "bogus_pref = 1\n")?;
    let r = healthy(&s, true).await;
    let c = check(&r, "config")?;
    assert_eq!(c.status, Status::Fail);
    assert!(c.detail.contains("bogus_key"), "{}", c.detail);
    let p = check(&r, "prefs")?;
    assert_eq!(p.status, Status::Fail);
    assert!(p.detail.contains("bogus_pref"), "{}", p.detail);
    assert!(r.has_failures());
    // Checks that need the config say they were skipped rather than guessing.
    assert_eq!(check(&r, "easynews")?.status, Status::Fail);
    assert!(check(&r, "easynews")?.detail.starts_with("skipped"));
    assert_eq!(check(&r, "llm")?.status, Status::Warn);
    assert!(check(&r, "llm")?.detail.starts_with("skipped"));
    Ok(())
}

#[tokio::test]
async fn a_bad_music_prefs_file_fails_prefs() -> TestResult {
    let s = Setup::new()?;
    std::fs::create_dir_all(s.cfg_dir().join("prefs"))?;
    std::fs::write(s.cfg_dir().join("prefs/music.toml"), "bogus = 1\n")?;
    let r = healthy(&s, false).await;
    assert_eq!(check(&r, "prefs")?.status, Status::Fail);
    Ok(())
}

#[tokio::test]
async fn a_missing_download_directory_fails_with_an_mkdir_hint() -> TestResult {
    let s = Setup::new()?;
    std::fs::remove_dir(s.dl("tv"))?;
    let r = healthy(&s, false).await;
    let c = check(&r, "downloads tv")?;
    assert_eq!(c.status, Status::Fail);
    assert_eq!(hint(c), format!("mkdir -p {}", s.dl("tv").display()));
    assert_eq!(check(&r, "downloads movies")?.status, Status::Ok);
    assert!(r.has_failures());
    Ok(())
}

#[tokio::test]
async fn a_download_path_that_is_a_file_fails() -> TestResult {
    let s = Setup::new()?;
    std::fs::remove_dir(s.dl("music"))?;
    std::fs::write(s.dl("music"), "x")?;
    let r = healthy(&s, false).await;
    assert_eq!(check(&r, "downloads music")?.status, Status::Fail);
    Ok(())
}

#[tokio::test]
async fn a_read_only_download_directory_fails() -> TestResult {
    let s = Setup::new()?;
    std::fs::set_permissions(s.dl("movies"), std::fs::Permissions::from_mode(0o500))?;
    let r = healthy(&s, false).await;
    std::fs::set_permissions(s.dl("movies"), std::fs::Permissions::from_mode(0o700))?;
    let c = check(&r, "downloads movies")?;
    assert_eq!(c.status, Status::Fail, "{c:?}");
    assert!(c.detail.contains("writable"), "{}", c.detail);
    Ok(())
}

#[tokio::test]
async fn under_50_gb_free_warns_and_exactly_50_is_ok() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(true, true);
    let low = run_with(
        &env,
        false,
        Search::Page,
        ProbeResult::Answered,
        50 * GB - 1,
    )
    .await;
    for n in ["downloads tv", "downloads movies", "downloads music"] {
        assert_eq!(check(&low, n)?.status, Status::Warn, "{n}");
    }
    assert!(!low.has_failures(), "low space is a warning");
    let edge = run_with(&env, false, Search::Page, ProbeResult::Answered, 50 * GB).await;
    assert_eq!(check(&edge, "downloads tv")?.status, Status::Ok);
    Ok(())
}

#[tokio::test]
async fn a_free_space_error_warns() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(true, true);
    let factory = |_: &Config, _: &Secrets| -> Result<Box<dyn SearchBackend>> {
        Ok(Box::new(FakeBackend(Search::Page)))
    };
    let probe = |_: &LlmConfig| -> Box<dyn LlmProbe> { Box::new(FakeProbe(ProbeResult::Answered)) };
    let free = |_: &Path| -> std::io::Result<u64> { Err(std::io::Error::other("boom")) };
    let r = doctor::run(
        &env,
        false,
        &Deps {
            search: &factory,
            indexer: &no_indexer,
            llm: &probe,
            free_space: &free,
        },
    )
    .await;
    assert_eq!(check(&r, "downloads tv")?.status, Status::Warn);
    assert!(!r.has_failures());
    Ok(())
}

#[tokio::test]
async fn tmdb_key_present_is_ok_and_absent_warns_about_movie_names() -> TestResult {
    let s = Setup::new()?;
    s.write_secrets(
        &format!(
            "[easynews]\nusername=\"{USER}\"\npassword=\"{PASS}\"\n[tmdb]\napi_key=\"k-SENTINEL\"\n"
        ),
        0o600,
    )?;
    let env = s.env(false, false);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "tmdb key")?;
    assert_eq!(c.status, Status::Ok);
    assert!(!c.detail.contains("k-SENTINEL"));

    let s2 = Setup::new()?;
    let r = healthy(&s2, false).await;
    let c = check(&r, "tmdb key")?;
    assert_eq!(c.status, Status::Warn);
    assert!(
        c.detail.contains("movie names come from the request"),
        "{}",
        c.detail
    );
    Ok(())
}

#[tokio::test]
async fn tmdb_key_is_skipped_when_secrets_did_not_load() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(false, false);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "tmdb key")?;
    assert_eq!(c.status, Status::Warn);
    assert_eq!(c.detail, "skipped: secrets did not load");
    Ok(())
}

#[tokio::test]
async fn live_easynews_ok_and_no_backend_is_built_without_live() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(true, true);
    let (r, built) = run_counted(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    assert_eq!(built, 0, "none built offline");
    assert!(!r.has_failures());
    let (r, built) = run_counted(&env, true, Search::Page, ProbeResult::Answered, 500 * GB).await;
    assert_eq!(built, 1);
    assert_eq!(check(&r, "easynews")?.status, Status::Ok, "{r:?}");
    assert_eq!(check(&r, "llm")?.status, Status::Ok);
    Ok(())
}

#[tokio::test]
async fn live_auth_error_fails_with_a_secrets_toml_hint() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(true, true);
    let r = run_with(&env, true, Search::Auth, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "easynews")?;
    assert_eq!(c.status, Status::Fail);
    assert!(hint(c).contains("secrets.toml"), "{}", hint(c));
    assert!(r.has_failures());
    Ok(())
}

#[tokio::test]
async fn live_other_search_errors_fail_with_the_errors_own_text() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(true, true);
    let r = run_with(
        &env,
        true,
        Search::Http(503),
        ProbeResult::Answered,
        500 * GB,
    )
    .await;
    let c = check(&r, "easynews")?;
    assert_eq!(c.status, Status::Fail);
    assert!(c.detail.contains("503"), "{}", c.detail);
    assert!(
        !hint(c).contains("secrets.toml"),
        "only auth points at secrets"
    );
    let r = run_with(
        &env,
        true,
        Search::FactoryFails,
        ProbeResult::Answered,
        500 * GB,
    )
    .await;
    assert_eq!(check(&r, "easynews")?.status, Status::Fail);
    assert!(r.has_failures());
    Ok(())
}

#[tokio::test]
async fn live_easynews_is_skipped_when_secrets_failed() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(false, false);
    let (r, built) = run_counted(&env, true, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "easynews")?;
    assert_eq!(c.status, Status::Fail);
    assert_eq!(c.detail, "skipped: secrets did not load");
    assert_eq!(built, 0);
    Ok(())
}

#[tokio::test]
async fn an_unreachable_llm_warns_with_exactly_unreachable() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(true, true);
    let r = run_with(&env, true, Search::Page, ProbeResult::Unreachable, 500 * GB).await;
    let c = check(&r, "llm")?;
    assert_eq!(c.status, Status::Warn);
    assert_eq!(c.detail, "unreachable");
    assert!(
        !r.has_failures(),
        "an LLM outage degrades, it does not fail"
    );
    Ok(())
}

#[tokio::test]
async fn an_llm_answering_non_2xx_warns() -> TestResult {
    let s = Setup::new()?;
    let env = s.env(true, true);
    let r = run_with(
        &env,
        true,
        Search::Page,
        ProbeResult::NonSuccess(503),
        500 * GB,
    )
    .await;
    let c = check(&r, "llm")?;
    assert_eq!(c.status, Status::Warn);
    assert!(c.detail.contains("503"), "{}", c.detail);
    assert!(!r.has_failures());
    Ok(())
}

fn closed_port() -> std::result::Result<u16, Box<dyn StdError>> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(l.local_addr()?.port())
}

#[tokio::test]
async fn http_probe_on_a_closed_port_is_unreachable_and_doctor_leaks_nothing() -> TestResult {
    let s = Setup::new()?;
    let port = closed_port()?;
    s.write_config(&format!("http://127.0.0.1:{port}/v1"))?;
    let direct = HttpLlmProbe::new(&format!("http://127.0.0.1:{port}/v1"), 2);
    assert_eq!(direct.probe().await, ProbeResult::Unreachable);
    let probe = |c: &LlmConfig| -> Box<dyn LlmProbe> {
        Box::new(HttpLlmProbe::new(&c.base_url, c.connect_timeout_secs))
    };

    let env = s.env(true, true);
    let factory = |_: &Config, _: &Secrets| -> Result<Box<dyn SearchBackend>> {
        Ok(Box::new(FakeBackend(Search::Page)))
    };
    let free = |_: &Path| -> std::io::Result<u64> { Ok(500 * GB) };
    let r = doctor::run(
        &env,
        true,
        &Deps {
            search: &factory,
            indexer: &no_indexer,
            llm: &probe,
            free_space: &free,
        },
    )
    .await;
    let c = check(&r, "llm")?;
    assert_eq!(c.status, Status::Warn);
    assert_eq!(c.detail, "unreachable");
    for c in &r.checks {
        let text = format!("{} {}", c.detail, hint(c));
        assert!(!text.contains(&port.to_string()), "{text}");
        assert!(!text.contains("127.0.0.1"), "{text}");
    }
    Ok(())
}

#[tokio::test]
async fn http_probe_gets_models_without_auth_and_maps_statuses() -> TestResult {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
        .mount(&server)
        .await;
    let ok = HttpLlmProbe::new(&format!("{}/v1/", server.uri()), 2);
    assert_eq!(ok.probe().await, ProbeResult::Answered);
    let seen = server.received_requests().await.ok_or("no request log")?;
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].headers.contains_key("authorization"));

    let other = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&other)
        .await;
    let bad = HttpLlmProbe::new(&format!("{}/v1", other.uri()), 2);
    assert_eq!(bad.probe().await, ProbeResult::NonSuccess(503));

    // A path the server does not know answers 404, which is a non-2xx answer too.
    let nf = HttpLlmProbe::new(&format!("{}/nope", server.uri()), 2);
    assert_eq!(nf.probe().await, ProbeResult::NonSuccess(404));

    let garbage = HttpLlmProbe::new("not a url", 2);
    assert_eq!(garbage.probe().await, ProbeResult::Unreachable);
    Ok(())
}

#[tokio::test]
async fn no_detail_or_hint_carries_the_password_or_the_llm_host() -> TestResult {
    let s = Setup::new()?;
    // Exercise as many failure paths as possible at once.
    s.write_secrets(
        &format!("[easynews]\nusername=\"{USER}\"\npassword=\"{PASS}\"\n"),
        0o644,
    )?;
    std::fs::remove_dir(s.dl("tv"))?;
    let env = s.env(true, true);
    let r = run_with(&env, true, Search::Auth, ProbeResult::Unreachable, 1).await;
    assert!(r.checks.len() >= 8, "{:?}", names(&r));
    for c in &r.checks {
        let text = format!("{} {} {}", c.name, c.detail, hint(c));
        for needle in [PASS, USER, LLM_HOST] {
            assert!(!text.contains(needle), "{needle} in {text}");
        }
    }
    // And with a file-based setup the loader accepts.
    let s = Setup::new()?;
    s.file_secrets()?;
    let env = s.env(false, false);
    let r = run_with(
        &env,
        true,
        Search::Http(500),
        ProbeResult::NonSuccess(500),
        1,
    )
    .await;
    assert!(r.checks.len() >= 8, "{:?}", names(&r));
    for c in &r.checks {
        let text = format!("{} {} {}", c.name, c.detail, hint(c));
        for needle in [PASS, USER, LLM_HOST] {
            assert!(!text.contains(needle), "{needle} in {text}");
        }
    }
    Ok(())
}

// ---- fix round 1 ----

#[tokio::test]
async fn both_env_vars_with_a_valid_file_still_say_environment() -> TestResult {
    let s = Setup::new()?;
    s.file_secrets()?;
    let r = healthy(&s, false).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Ok);
    assert!(c.detail.contains("environment"), "{}", c.detail);
    assert!(!c.detail.contains("mixed"), "{}", c.detail);
    Ok(())
}

#[tokio::test]
async fn absent_config_and_prefs_are_ok_and_say_defaults() -> TestResult {
    let s = Setup::new()?;
    std::fs::remove_file(s.cfg_dir().join("config.toml"))?;
    let r = healthy(&s, false).await;
    let c = check(&r, "config")?;
    assert_eq!(c.status, Status::Ok);
    assert!(
        c.detail.contains("absent") && c.detail.contains("defaults"),
        "{}",
        c.detail
    );
    let p = check(&r, "prefs")?;
    assert_eq!(p.status, Status::Ok);
    assert!(p.detail.contains("defaults"), "{}", p.detail);
    // With a prefs file present the detail goes back to saying they were read.
    std::fs::create_dir_all(s.cfg_dir().join("prefs"))?;
    std::fs::write(s.cfg_dir().join("prefs/music.toml"), "")?;
    let r = healthy(&s, false).await;
    assert!(!check(&r, "prefs")?.detail.contains("defaults"));
    Ok(())
}

#[tokio::test]
async fn secrets_hint_follows_the_cause() -> TestResult {
    // Parse error: fix the TOML, not "add credentials".
    let s = Setup::new()?;
    s.write_secrets("[easynews\n", 0o600)?;
    let env = s.env(false, false);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Fail);
    assert!(
        hint(c).contains("TOML") && hint(c).contains("line"),
        "{}",
        hint(c)
    );
    assert!(!hint(c).contains("username"), "{}", hint(c));

    // Unreadable (a symlink loop): check ownership and permissions.
    let s = Setup::new()?;
    let p = s.cfg_dir().join("secrets.toml");
    std::os::unix::fs::symlink(&p, &p)?;
    let env = s.env(false, false);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let c = check(&r, "secrets")?;
    assert_eq!(c.status, Status::Fail);
    assert!(hint(c).contains("permissions"), "{}", hint(c));
    assert!(!hint(c).contains("USENAUT_EASYNEWS_USER"), "{}", hint(c));

    // Missing: the hint names the file and the env vars (as before).
    let s = Setup::new()?;
    let env = s.env(false, false);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    let h = hint(check(&r, "secrets")?).to_owned();
    assert!(
        h.contains("secrets.toml") && h.contains("USENAUT_EASYNEWS_PASS"),
        "{h}"
    );
    Ok(())
}

#[tokio::test]
async fn a_tilde_destination_without_home_fails_instead_of_going_relative() -> TestResult {
    let s = Setup::new()?;
    // `.` exists in any cwd, so a relative path that quietly passed would pass here.
    std::fs::write(
        s.cfg_dir().join("config.toml"),
        "[downloads]\ntv = \"~/Downloads/tv\"\nmovies = \".\"\nmusic = \"~\"\n",
    )?;
    let env = s.env(true, true);
    let r = run_with(&env, false, Search::Page, ProbeResult::Answered, 500 * GB).await;
    for n in ["downloads tv", "downloads movies", "downloads music"] {
        let c = check(&r, n)?;
        assert_eq!(c.status, Status::Fail, "{n}: {c:?}");
        assert!(hint(c).contains("absolute"), "{}", hint(c));
    }
    assert!(r.has_failures());
    Ok(())
}

#[tokio::test]
async fn the_llm_probe_is_built_only_for_a_live_run_with_a_loaded_config() -> TestResult {
    let s = Setup::new()?;
    let built = AtomicUsize::new(0);
    let factory = |_: &Config, _: &Secrets| -> Result<Box<dyn SearchBackend>> {
        Ok(Box::new(FakeBackend(Search::Page)))
    };
    let probe = |_: &LlmConfig| -> Box<dyn LlmProbe> {
        built.fetch_add(1, Ordering::SeqCst);
        Box::new(FakeProbe(ProbeResult::Answered))
    };
    let free = |_: &Path| -> std::io::Result<u64> { Ok(500 * GB) };
    let env = s.env(true, true);
    let deps = Deps {
        search: &factory,
        indexer: &no_indexer,
        llm: &probe,
        free_space: &free,
    };
    doctor::run(&env, false, &deps).await;
    assert_eq!(built.load(Ordering::SeqCst), 0);
    doctor::run(&env, true, &deps).await;
    assert_eq!(built.load(Ordering::SeqCst), 1);
    std::fs::write(s.cfg_dir().join("config.toml"), "bogus = 1\n")?;
    doctor::run(&env, true, &deps).await;
    assert_eq!(
        built.load(Ordering::SeqCst),
        1,
        "no probe when config failed"
    );
    Ok(())
}

#[tokio::test]
async fn the_llm_probe_factory_receives_the_loaded_llm_config() -> TestResult {
    let s = Setup::new()?;
    std::fs::write(
        s.cfg_dir().join("config.toml"),
        format!(
            "[llm]\nbase_url = \"http://{LLM_HOST}:9/v1\"\nconnect_timeout_secs = 7\n[downloads]\ntv = \"{}\"\nmovies = \"{}\"\nmusic = \"{}\"\n",
            s.dl("tv").display(),
            s.dl("movies").display(),
            s.dl("music").display()
        ),
    )?;
    let seen = std::sync::Mutex::new(Vec::new());
    let factory = |_: &Config, _: &Secrets| -> Result<Box<dyn SearchBackend>> {
        Ok(Box::new(FakeBackend(Search::Page)))
    };
    let probe = |c: &LlmConfig| -> Box<dyn LlmProbe> {
        if let Ok(mut v) = seen.lock() {
            v.push((c.base_url.clone(), c.connect_timeout_secs));
        }
        Box::new(FakeProbe(ProbeResult::Answered))
    };
    let free = |_: &Path| -> std::io::Result<u64> { Ok(500 * GB) };
    let env = s.env(true, true);
    doctor::run(
        &env,
        true,
        &Deps {
            search: &factory,
            indexer: &no_indexer,
            llm: &probe,
            free_space: &free,
        },
    )
    .await;
    let seen = seen.lock().map_err(|e| e.to_string())?;
    assert_eq!(
        *seen,
        vec![(format!("http://{LLM_HOST}:9/v1"), 7)],
        "the probe must be built from the loaded [llm] config"
    );
    Ok(())
}

// HTF-05: the `nzbgeek` check.

/// Run doctor with an indexer fake; returns the report, how many clients were built and
/// the IMDb ids it was asked for.
async fn run_indexer(
    key_env: Option<&str>,
    key_file: bool,
    live: bool,
    lookup: Lookup,
) -> std::result::Result<(Report, usize, Vec<String>), Box<dyn StdError>> {
    let s = Setup::new()?;
    if key_file {
        s.write_secrets(
            &format!(
                "[easynews]\nusername=\"{USER}\"\npassword=\"{PASS}\"\n[indexer]\napi_key=\"file-key\"\n"
            ),
            0o600,
        )?;
    }
    let base = s.env(true, true);
    let key = key_env.map(str::to_owned);
    let env = move |k: &str| match k {
        "USENAUT_INDEXER_API_KEY" => key.clone(),
        other => base(other),
    };
    let calls = Calls::default();
    let built = AtomicUsize::new(0);
    let indexer = |_: &Config, _: &Secrets| -> Result<Box<dyn Indexer>> {
        built.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeIndexer {
            lookup,
            calls: calls.clone(),
        }))
    };
    let search = |_: &Config, _: &Secrets| -> Result<Box<dyn SearchBackend>> {
        Ok(Box::new(FakeBackend(Search::Page)))
    };
    let probe = |_: &LlmConfig| -> Box<dyn LlmProbe> { Box::new(FakeProbe(ProbeResult::Answered)) };
    let free = |_: &Path| -> std::io::Result<u64> { Ok(500 * GB) };
    let report = doctor::run(
        &env,
        live,
        &Deps {
            search: &search,
            indexer: &indexer,
            llm: &probe,
            free_space: &free,
        },
    )
    .await;
    let asked = calls.lock().map_err(|e| e.to_string())?.clone();
    Ok((report, built.load(Ordering::SeqCst), asked))
}

#[tokio::test]
async fn no_key_the_nzbgeek_check_warns_not_configured_and_is_no_failure() -> TestResult {
    for live in [false, true] {
        let (r, built, asked) = run_indexer(None, false, live, Lookup::Answers).await?;
        let c = check(&r, "nzbgeek")?;
        assert_eq!(c.status, Status::Warn, "live={live}");
        assert_eq!(c.detail, "not configured", "live={live}");
        assert!(!r.has_failures(), "live={live}: {r:?}");
        assert_eq!(
            (built, asked.len()),
            (0, 0),
            "no call without a key, live={live}"
        );
        assert_eq!(
            r.checks.iter().filter(|c| c.name == "nzbgeek").count(),
            1,
            "one nzbgeek line, live={live}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_key_without_live_is_configured_and_calls_nothing() -> TestResult {
    for (env_key, file_key) in [(Some("env-key"), false), (None, true)] {
        let (r, built, asked) = run_indexer(env_key, file_key, false, Lookup::Answers).await?;
        let c = check(&r, "nzbgeek")?;
        assert_eq!(c.status, Status::Ok);
        assert_eq!(c.detail, "configured");
        assert_eq!((built, asked.len()), (0, 0), "no network without --live");
    }
    Ok(())
}

#[tokio::test]
async fn live_with_a_key_asks_the_ordinary_imdb_search_and_reports_ok() -> TestResult {
    let (r, built, asked) = run_indexer(Some("k"), false, true, Lookup::Answers).await?;
    let c = check(&r, "nzbgeek")?;
    assert_eq!((c.status, c.detail.as_str()), (Status::Ok, "ok"));
    assert_eq!(built, 1);
    assert_eq!(asked, vec!["tt1055369"]);
    assert_eq!(r.checks.iter().filter(|c| c.name == "nzbgeek").count(), 1);
    Ok(())
}

#[tokio::test]
async fn live_with_the_bad_key_answer_fails_with_the_refusal_text() -> TestResult {
    let (r, _, _) = run_indexer(Some("k"), false, true, Lookup::BadKey).await?;
    let c = check(&r, "nzbgeek")?;
    assert_eq!(c.status, Status::Fail);
    assert!(
        c.detail
            .contains("NZBGeek refused the API key (Account Flagged - Logon To View Reason)"),
        "{c:?}"
    );
    assert!(r.has_failures());
    assert!(!format!("{r:?}").contains("file-key"));
    Ok(())
}
