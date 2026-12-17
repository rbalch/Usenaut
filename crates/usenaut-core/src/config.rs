//! `config.toml` loading: LLM endpoint, download destinations and tuning, behaviour.
//!
//! Every field has a default, so a missing file or section is fine. Unknown keys are an
//! error that names the key.

use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::error::{Error, Result};

/// Read `path` as TOML into `T`. A missing file yields `T::default()`.
///
/// Parse errors keep the key name and line but never quote the offending value; see
/// [`describe_toml_error`].
pub(crate) fn load_toml_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_toml(path, &text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(source) => Err(Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

pub(crate) fn parse_toml<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T> {
    toml::from_str(text).map_err(|e| Error::Parse {
        path: path.to_path_buf(),
        message: describe_toml_error(text, &e),
    })
}

/// Turn a TOML error into a message with the key and line but without value text.
///
/// Serde type errors read `invalid type: string "..."`, which would echo the value, so
/// those payloads are replaced. Unknown-field errors already name the key and are kept.
pub(crate) fn describe_toml_error(text: &str, e: &toml::de::Error) -> String {
    let msg = withhold_value(e.message());
    if let Some(span) = e.span() {
        let start = span.start.min(text.len());
        let line_no = text[..start].matches('\n').count() + 1;
        let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
        let line = text[line_start..].lines().next().unwrap_or("");
        let key = line
            .split_once('=')
            .map(|(k, _)| k.trim())
            .filter(|k| !k.is_empty());
        return match key {
            Some(k) => format!("{msg} (line {line_no}, key `{k}`)"),
            None => format!("{msg} (line {line_no})"),
        };
    }
    // Errors from an already-parsed table carry a key path on the last line: "in `a.b`".
    let display = e.to_string();
    let path = display
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("in `")?.strip_suffix('`'));
    match path {
        Some(k) => format!("{msg} (key `{k}`)"),
        None => msg,
    }
}

fn withhold_value(msg: &str) -> String {
    for prefix in ["invalid type: ", "invalid value: "] {
        if msg.starts_with(prefix) {
            let tail = msg.rfind(", expected ").map_or("", |i| &msg[i..]);
            return format!("{prefix}(value withheld){tail}");
        }
    }
    msg.to_owned()
}

/// Parse a rate such as `"20MB/s"` into bytes per second. Units are `B`, `KB`, `MB`,
/// `GB` (decimal) and `KiB`, `MiB`, `GiB` (binary); the `/s` suffix is optional. The
/// rate must be positive.
pub fn parse_rate(text: &str) -> Option<u64> {
    let t = text.trim();
    let t = t.strip_suffix("/s").unwrap_or(t).trim();
    let idx = t.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let (num, unit) = t.split_at(idx);
    let n: f64 = num.parse().ok()?;
    let mult: f64 = match unit.trim().to_ascii_lowercase().as_str() {
        "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let bytes = n * mult;
    (bytes.is_finite() && bytes >= 1.0).then_some(bytes as u64)
}

fn invalid(path: &Path, key: &str, reason: &str) -> Error {
    Error::Invalid {
        path: path.to_path_buf(),
        key: key.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Is `text` an `http` or `https` URL with a host?
pub(crate) fn is_http_url(text: &str) -> bool {
    url::Url::parse(text.trim())
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

/// The whole of `config.toml`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub easynews: EasynewsConfig,
    pub llm: LlmConfig,
    pub downloads: DownloadsConfig,
    pub behaviour: BehaviourConfig,
    pub metadata: MetadataConfig,
    pub indexer: IndexerConfig,
}

impl Config {
    /// Load `<config_dir>/config.toml`; a missing file gives the defaults.
    pub fn load(config_dir: &Path) -> Result<Self> {
        let path = config_dir.join("config.toml");
        let config: Self = load_toml_or_default(&path)?;
        config.validate(&path)?;
        Ok(config)
    }

    /// Parse config from TOML text (used by tests and tooling).
    pub fn from_toml_str(text: &str) -> Result<Self> {
        let path = Path::new("config.toml");
        let config: Self = parse_toml(path, text)?;
        config.validate(path)?;
        Ok(config)
    }

    fn validate(&self, path: &Path) -> Result<()> {
        if self.easynews.base_url.trim().is_empty() {
            return Err(invalid(path, "easynews.base_url", "must not be empty"));
        }
        if !is_http_url(&self.easynews.base_url) {
            return Err(invalid(
                path,
                "easynews.base_url",
                "must be an http:// or https:// URL",
            ));
        }
        if !is_http_url(&self.metadata.tvmaze_base_url) {
            return Err(invalid(
                path,
                "metadata.tvmaze_base_url",
                "must be an http:// or https:// URL",
            ));
        }
        if !is_http_url(&self.metadata.tmdb_base_url) {
            return Err(invalid(
                path,
                "metadata.tmdb_base_url",
                "must be an http:// or https:// URL",
            ));
        }
        if !is_http_url(&self.indexer.base_url) {
            return Err(invalid(
                path,
                "indexer.base_url",
                "must be an http:// or https:// URL",
            ));
        }
        if self.llm.base_url.trim().is_empty() {
            return Err(invalid(path, "llm.base_url", "must not be empty"));
        }
        if self.downloads.segments == 0 {
            return Err(invalid(path, "downloads.segments", "must be at least 1"));
        }
        if self.downloads.concurrent_files == 0 {
            return Err(invalid(
                path,
                "downloads.concurrent_files",
                "must be at least 1",
            ));
        }
        if let Some(limit) = &self.downloads.bandwidth_limit
            && parse_rate(limit).is_none()
        {
            return Err(invalid(
                path,
                "downloads.bandwidth_limit",
                "must be a positive rate such as \"20MB/s\"",
            ));
        }
        let margin = self.behaviour.clear_winner_margin;
        if margin.is_nan() || margin < 0.0 {
            return Err(invalid(
                path,
                "behaviour.clear_winner_margin",
                "must not be negative",
            ));
        }
        Ok(())
    }
}

/// `[easynews]`: where the members site lives (the Try it points it at a fixture server).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EasynewsConfig {
    pub base_url: String,
}

impl Default for EasynewsConfig {
    fn default() -> Self {
        Self {
            base_url: "https://members.easynews.com".to_owned(),
        }
    }
}

/// `[indexer]`: where the NZBGeek API lives.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IndexerConfig {
    pub base_url: String,
}

impl Default for IndexerConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.nzbgeek.info".to_owned(),
        }
    }
}

/// `[metadata]`: where show and film names, episode lists and runtimes come from.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetadataConfig {
    pub tvmaze_base_url: String,
    pub tmdb_base_url: String,
}

impl Default for MetadataConfig {
    fn default() -> Self {
        Self {
            tvmaze_base_url: "https://api.tvmaze.com".to_owned(),
            tmdb_base_url: "https://api.themoviedb.org/3".to_owned(),
        }
    }
}

/// `[llm]`: an OpenAI-compatible endpoint. No auth header is ever sent.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LlmConfig {
    pub base_url: String,
    pub model: String,
    pub max_tokens: u32,
    pub timeout_secs: u64,
    pub connect_timeout_secs: u64,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:8000/v1".to_owned(),
            model: "inkling-2-mini".to_owned(),
            max_tokens: 4000,
            timeout_secs: 120,
            connect_timeout_secs: 3,
        }
    }
}

/// `[downloads]`: destinations per kind (with `~` unexpanded; see
/// [`crate::paths::expand_tilde`]) and downloader tuning.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadsConfig {
    pub tv: String,
    pub movies: String,
    pub music: String,
    pub segments: u32,
    pub concurrent_files: u32,
    /// For example `"20MB/s"`. Absent means unlimited.
    pub bandwidth_limit: Option<String>,
    pub templates: Templates,
}

impl DownloadsConfig {
    /// `bandwidth_limit` as bytes per second: `Ok(None)` only when no limit is set. A
    /// malformed string is an error, so a config built without `load` can never read
    /// a bad limit as "unlimited".
    pub fn bandwidth_limit_bytes_per_sec(&self) -> Result<Option<u64>> {
        match self.bandwidth_limit.as_deref() {
            None => Ok(None),
            Some(text) => parse_rate(text).map(Some).ok_or_else(|| {
                invalid(
                    Path::new("config.toml"),
                    "downloads.bandwidth_limit",
                    "must be a positive rate such as \"20MB/s\"",
                )
            }),
        }
    }
}

impl Default for DownloadsConfig {
    fn default() -> Self {
        Self {
            tv: "~/Downloads/tv".to_owned(),
            movies: "~/Downloads/movies".to_owned(),
            music: "~/Downloads/music".to_owned(),
            segments: 4,
            concurrent_files: 2,
            bandwidth_limit: None,
            templates: Templates::default(),
        }
    }
}

/// `[downloads.templates]`: Plex-style naming templates.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Templates {
    pub movie: String,
    pub tv: String,
}

impl Default for Templates {
    fn default() -> Self {
        Self {
            movie: "{title} ({year})/{title} ({year}).{ext}".to_owned(),
            tv: "{show} ({year})/Season {season:02}/{show} ({year}) - s{season:02}e{episode:02}.{ext}"
                .to_owned(),
        }
    }
}

/// What to do when ranking finds one clear winner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnClearWinner {
    /// Show the shortlist with the winner preselected.
    #[default]
    Ask,
    /// Download without asking (off unless the user opts in).
    Auto,
}

/// `[behaviour]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BehaviourConfig {
    pub on_clear_winner: OnClearWinner,
    pub max_choices: usize,
    pub max_agent_steps: usize,
    /// How far #1 must beat #2 (in score points) to count as a clear winner.
    pub clear_winner_margin: f64,
    /// The most queries one rung of the title ladder runs (and phrases the LLM may suggest).
    pub max_variant_queries: usize,
}

impl Default for BehaviourConfig {
    fn default() -> Self {
        Self {
            on_clear_winner: OnClearWinner::Ask,
            max_choices: 5,
            max_agent_steps: 8,
            clear_winner_margin: 10.0,
            max_variant_queries: 4,
        }
    }
}
