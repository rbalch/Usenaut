//! The `doctor` diagnostics: one [`Check`] per thing Usenaut depends on, each with a fix
//! hint. Everything that touches the outside (search, the LLM, free space) arrives through
//! [`Deps`], so tests substitute fakes.
//!
//! Details and hints never carry a secret or the LLM host: credentials are read only by
//! [`Secrets::load`], and the LLM check says `configured` or `unreachable`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use rustix::fs::{Access, access};

use crate::config::{Config, LlmConfig};
use crate::easynews::{FileType, SearchBackend, SearchQuery};
use crate::error::{Error, Result};
use crate::indexer::Indexer;
use crate::paths::{self, EnvLookup};
use crate::prefs::{MusicPrefs, VideoPrefs};
use crate::secrets::Secrets;

const USER_ENV: &str = "USENAUT_EASYNEWS_USER";
const PASS_ENV: &str = "USENAUT_EASYNEWS_PASS";
const INDEXER_ENV: &str = "USENAUT_INDEXER_API_KEY";
/// Below this much free space a destination gets a warning.
const MIN_FREE_BYTES: u64 = 50_000_000_000;
/// The live search asks for a single small page.
const PROBE_PER_PAGE: u32 = 5;
/// The film the live NZBGeek check looks up: the ordinary IMDb search, nothing special.
const PROBE_IMDB: &str = "tt1055369";
const SECRETS_SKIPPED: &str = "skipped: secrets did not load";
const CONFIG_SKIPPED: &str = "skipped: config did not load";

/// How bad a finding is. Only `Fail` makes `usenaut doctor` exit 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

/// One diagnosed thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub status: Status,
    pub detail: String,
    pub fix_hint: Option<String>,
}

impl Check {
    fn new(name: &str, status: Status, detail: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            status,
            detail: detail.into(),
            fix_hint: None,
        }
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.fix_hint = Some(hint.into());
        self
    }
}

/// Every check, in the order they are shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub checks: Vec<Check>,
}

impl Report {
    /// True when any check is a `Fail`.
    pub fn has_failures(&self) -> bool {
        self.checks.iter().any(|c| c.status == Status::Fail)
    }
}

/// What asking the LLM endpoint for its model list produced. Carries no URL, host or port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeResult {
    /// A 2xx answer.
    Answered,
    /// Some other HTTP status.
    NonSuccess(u16),
    /// No answer: refused, timed out, bad URL, anything else.
    Unreachable,
}

/// Asks whether the configured LLM endpoint answers.
#[async_trait]
pub trait LlmProbe: Send + Sync {
    async fn probe(&self) -> ProbeResult;
}

/// The HTTP probe: `GET {base_url}/models`, no auth header.
pub struct HttpLlmProbe {
    models_url: Option<url::Url>,
    client: Option<reqwest::Client>,
}

impl HttpLlmProbe {
    /// A probe against `base_url` (an OpenAI-compatible root such as `http://host/v1`).
    pub fn new(base_url: &str, connect_timeout_secs: u64) -> Self {
        let connect = Duration::from_secs(connect_timeout_secs.max(1));
        let client = reqwest::Client::builder()
            .connect_timeout(connect)
            .timeout(connect * 3)
            .build()
            .ok();
        let models_url = url::Url::parse(base_url).ok().and_then(|mut u| {
            if !matches!(u.scheme(), "http" | "https") {
                return None;
            }
            u.path_segments_mut().ok()?.pop_if_empty().push("models");
            Some(u)
        });
        Self { models_url, client }
    }
}

#[async_trait]
impl LlmProbe for HttpLlmProbe {
    async fn probe(&self) -> ProbeResult {
        let (Some(url), Some(client)) = (&self.models_url, &self.client) else {
            return ProbeResult::Unreachable;
        };
        match client.get(url.clone()).send().await {
            Ok(r) if r.status().is_success() => ProbeResult::Answered,
            Ok(r) => ProbeResult::NonSuccess(r.status().as_u16()),
            // The error text would name the host and port, so it is dropped.
            Err(_) => ProbeResult::Unreachable,
        }
    }
}

/// Builds the search backend from the loaded config and secrets.
pub type SearchFactory<'a> = &'a dyn Fn(&Config, &Secrets) -> Result<Box<dyn SearchBackend>>;

/// Builds the indexer client from the loaded config and secrets; called only on a live run
/// that has a key.
pub type IndexerFactory<'a> = &'a dyn Fn(&Config, &Secrets) -> Result<Box<dyn Indexer>>;

/// Everything `run` needs from outside.
pub struct Deps<'a> {
    pub search: SearchFactory<'a>,
    pub indexer: IndexerFactory<'a>,
    /// Builds the LLM probe from the loaded `[llm]` config; called only on a live run.
    pub llm: &'a dyn Fn(&LlmConfig) -> Box<dyn LlmProbe>,
    /// Bytes available to an unprivileged user at a path.
    pub free_space: &'a dyn Fn(&Path) -> std::io::Result<u64>,
}

/// Free bytes at `path` (via `statvfs`), for [`Deps::free_space`].
pub fn disk_free(path: &Path) -> std::io::Result<u64> {
    let s = rustix::fs::statvfs(path)?;
    Ok(s.f_bavail.saturating_mul(s.f_frsize))
}

/// Run every check; `live` adds the ones that touch the network.
pub async fn run(env: EnvLookup<'_>, live: bool, deps: &Deps<'_>) -> Report {
    let mut checks = Vec::new();
    let dir = match paths::config_dir(env) {
        Ok(dir) => dir,
        Err(e) => {
            checks.push(
                Check::new("config directory", Status::Fail, e.to_string())
                    .hint("set XDG_CONFIG_HOME or HOME"),
            );
            return Report { checks };
        }
    };

    let secrets = Secrets::load(&dir, env);
    checks.push(secrets_check(&dir, env, &secrets));

    let config = Config::load(&dir);
    checks.push(match &config {
        Ok(_) if !dir.join("config.toml").exists() => {
            Check::new("config", Status::Ok, "config.toml absent: using defaults")
        }
        Ok(_) => Check::new("config", Status::Ok, "config.toml is valid"),
        Err(e) => Check::new("config", Status::Fail, e.to_string())
            .hint(format!("fix {}", dir.join("config.toml").display())),
    });
    checks.push(prefs_check(&dir));

    match &config {
        Ok(config) => {
            let home = PathBuf::from(env("HOME").unwrap_or_default());
            for (kind, dest) in [
                ("tv", &config.downloads.tv),
                ("movies", &config.downloads.movies),
                ("music", &config.downloads.music),
            ] {
                let path = paths::expand_tilde(dest, &home);
                checks.push(if path.is_absolute() {
                    download_check(kind, &path, deps)
                } else {
                    Check::new(
                        &format!("downloads {kind}"),
                        Status::Fail,
                        format!("{} is not an absolute path", path.display()),
                    )
                    .hint("set an absolute path in [downloads], or set HOME for a ~ path")
                });
            }
        }
        Err(_) => checks.push(Check::new("downloads", Status::Warn, CONFIG_SKIPPED)),
    }

    checks.push(match &secrets {
        Err(_) => Check::new("tmdb key", Status::Warn, "skipped: secrets did not load"),
        Ok(s) if s.tmdb_api_key.is_some() => Check::new("tmdb key", Status::Ok, "present"),
        Ok(_) => Check::new(
            "tmdb key",
            Status::Warn,
            "not set: movie names come from the request",
        )
        .hint(format!(
            "add [tmdb] api_key to {}",
            dir.join("secrets.toml").display()
        )),
    });

    checks.push(nzbgeek_check(&dir, &config, &secrets, live, deps).await);

    if live {
        checks.push(easynews_check(&config, &secrets, deps).await);
        checks.push(llm_check(&config, deps).await);
    }
    Report { checks }
}

fn secrets_check(dir: &Path, env: EnvLookup<'_>, loaded: &Result<Secrets>) -> Check {
    let path = dir.join("secrets.toml");
    match loaded {
        Ok(_) => {
            let set = |k| env(k).is_some_and(|v| !v.is_empty());
            let env_count = usize::from(set(USER_ENV)) + usize::from(set(PASS_ENV));
            // The loader takes both credentials from the environment when both are set.
            let detail = match env_count {
                2 => "credentials from the environment",
                0 => "credentials from the file",
                _ => "credentials from the environment and the file (mixed)",
            };
            Check::new("secrets", Status::Ok, detail)
        }
        Err(e @ Error::InsecurePermissions { .. }) => {
            Check::new("secrets", Status::Fail, e.to_string())
                .hint(format!("chmod 600 {}", path.display()))
        }
        Err(e @ Error::Parse { .. }) => Check::new("secrets", Status::Fail, e.to_string()).hint(
            format!("fix the TOML in {} at the line reported", path.display()),
        ),
        Err(e @ Error::Io { source, .. }) if source.kind() != std::io::ErrorKind::NotFound => {
            Check::new("secrets", Status::Fail, e.to_string()).hint(format!(
                "check the ownership and permissions of {}",
                path.display()
            ))
        }
        Err(e) => Check::new("secrets", Status::Fail, e.to_string()).hint(format!(
            "put [easynews] username and password in {}, or set {USER_ENV} and {PASS_ENV}",
            path.display()
        )),
    }
}

fn prefs_check(dir: &Path) -> Check {
    let result = VideoPrefs::load(dir)
        .map(drop)
        .and_then(|()| MusicPrefs::load(dir).map(drop));
    match result {
        Ok(())
            if !dir.join("prefs/video.toml").exists() && !dir.join("prefs/music.toml").exists() =>
        {
            Check::new("prefs", Status::Ok, "no prefs files: using defaults")
        }
        Ok(()) => Check::new("prefs", Status::Ok, "prefs are valid"),
        Err(e) => Check::new("prefs", Status::Fail, e.to_string()).hint(format!(
            "fix the file under {}",
            dir.join("prefs").display()
        )),
    }
}

fn download_check(kind: &str, path: &Path, deps: &Deps<'_>) -> Check {
    let name = format!("downloads {kind}");
    let mkdir = || format!("mkdir -p {}", path.display());
    if !path.is_dir() {
        return Check::new(
            &name,
            Status::Fail,
            format!("{} is not a directory", path.display()),
        )
        .hint(mkdir());
    }
    if access(path, Access::WRITE_OK | Access::EXEC_OK).is_err() {
        return Check::new(
            &name,
            Status::Fail,
            format!("{} is not writable", path.display()),
        )
        .hint(format!("chmod u+w {}", path.display()));
    }
    match (deps.free_space)(path) {
        Ok(free) if free >= MIN_FREE_BYTES => Check::new(
            &name,
            Status::Ok,
            format!("{}, {} GB free", path.display(), free / 1_000_000_000),
        ),
        Ok(free) => Check::new(
            &name,
            Status::Warn,
            format!(
                "{}, only {} GB free (want 50 GB)",
                path.display(),
                free / 1_000_000_000
            ),
        )
        .hint("free some space or point [downloads] elsewhere"),
        Err(e) => Check::new(
            &name,
            Status::Warn,
            format!("cannot read free space of {}: {e}", path.display()),
        ),
    }
}

async fn easynews_check(
    config: &Result<Config>,
    secrets: &Result<Secrets>,
    deps: &Deps<'_>,
) -> Check {
    const NAME: &str = "easynews";
    let Ok(secrets) = secrets else {
        return Check::new(NAME, Status::Fail, SECRETS_SKIPPED);
    };
    let Ok(config) = config else {
        return Check::new(NAME, Status::Fail, CONFIG_SKIPPED);
    };
    let outcome = match (deps.search)(config, secrets) {
        Ok(backend) => {
            let mut q = SearchQuery::new("usenaut doctor", FileType::Video);
            q.per_page = PROBE_PER_PAGE;
            backend.search(&q).await.map(drop)
        }
        Err(e) => Err(e),
    };
    match outcome {
        Ok(()) => Check::new(NAME, Status::Ok, "search answered"),
        Err(e @ Error::EasynewsAuth) => Check::new(NAME, Status::Fail, e.to_string())
            .hint("check the username and password in secrets.toml (or the environment)"),
        Err(e) => Check::new(NAME, Status::Fail, e.to_string()),
    }
}

/// The `nzbgeek` line: a key is `configured` (or, live, tried with the ordinary IMDb search);
/// no key is only a warning, since nothing else needs it.
async fn nzbgeek_check(
    dir: &Path,
    config: &Result<Config>,
    secrets: &Result<Secrets>,
    live: bool,
    deps: &Deps<'_>,
) -> Check {
    const NAME: &str = "nzbgeek";
    let Ok(secrets) = secrets else {
        return Check::new(NAME, Status::Warn, SECRETS_SKIPPED);
    };
    if secrets.indexer_api_key.is_none() {
        return Check::new(NAME, Status::Warn, "not configured").hint(format!(
            "add [indexer] api_key to {}, or set {INDEXER_ENV}",
            dir.join("secrets.toml").display()
        ));
    }
    if !live {
        return Check::new(NAME, Status::Ok, "configured");
    }
    let Ok(config) = config else {
        return Check::new(NAME, Status::Warn, CONFIG_SKIPPED);
    };
    let outcome = match (deps.indexer)(config, secrets) {
        Ok(indexer) => indexer.movie_by_imdb(PROBE_IMDB).await.map(drop),
        Err(e) => Err(e),
    };
    match outcome {
        Ok(()) => Check::new(NAME, Status::Ok, "ok"),
        Err(e @ Error::Indexer { .. }) => {
            Check::new(NAME, Status::Fail, e.to_string()).hint(format!(
                "check [indexer] api_key in {}",
                dir.join("secrets.toml").display()
            ))
        }
        Err(e) => Check::new(NAME, Status::Fail, e.to_string()),
    }
}

async fn llm_check(config: &Result<Config>, deps: &Deps<'_>) -> Check {
    const NAME: &str = "llm";
    let Ok(config) = config else {
        return Check::new(NAME, Status::Warn, CONFIG_SKIPPED);
    };
    let degrade = "Usenaut ranks by rules alone without it; check [llm] base_url in config.toml";
    match (deps.llm)(&config.llm).probe().await {
        ProbeResult::Answered => Check::new(NAME, Status::Ok, "configured, answers"),
        ProbeResult::NonSuccess(status) => {
            Check::new(NAME, Status::Warn, format!("answered HTTP {status}")).hint(degrade)
        }
        ProbeResult::Unreachable => Check::new(NAME, Status::Warn, "unreachable").hint(degrade),
    }
}
