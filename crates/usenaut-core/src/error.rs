//! The one error type: load failures and Easynews search failures.
//!
//! Variants name the file and the key involved, and never carry a secret value, a
//! response body or a URL with a signature.

use std::path::PathBuf;

use crate::metadata::Date;

/// Result alias used across the core crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Why configuration, secrets or prefs could not be loaded, or a search failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file could not be read.
    #[error("cannot read {}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    /// A file is not valid TOML or does not match the schema (including unknown keys).
    #[error("invalid {}: {message}", path.display())]
    Parse { path: PathBuf, message: String },

    /// A value parsed but is not acceptable (zero segments, empty URL, ...).
    #[error("invalid {}: `{key}` {reason}", path.display())]
    Invalid {
        path: PathBuf,
        key: String,
        reason: String,
    },

    /// The secrets file is readable by group or others.
    #[error(
        "refusing to read {}: mode is {mode:04o}, it must be 0600 (run `chmod 600` on it)",
        path.display()
    )]
    InsecurePermissions { path: PathBuf, mode: u32 },

    /// A required secret is missing from both the environment and the file.
    #[error("missing {key} (set {env_hint} or add it to {})", path.display())]
    MissingSecret {
        path: PathBuf,
        key: &'static str,
        env_hint: &'static str,
    },

    /// A directory could not be resolved from the environment.
    #[error("cannot resolve the {what} directory: neither {var} nor HOME is set")]
    NoHome {
        what: &'static str,
        var: &'static str,
    },

    /// Easynews refused the credentials (401/403, or a login page instead of JSON).
    #[error("easynews rejected the credentials (check the username and password)")]
    EasynewsAuth,

    /// Easynews answered with an unexpected status.
    #[error("easynews answered with HTTP status {status}")]
    EasynewsHttp { status: u16 },

    /// The search response was not the JSON we expect. Carries a position, never the body.
    #[error("easynews sent a response that is not valid search JSON ({detail})")]
    EasynewsParse { detail: String },

    /// The request itself failed (connection, timeout, ...). The message has no URL.
    #[error("easynews request failed: {message}")]
    EasynewsRequest { message: String },

    /// Easynews refused a download (401/403 on either hop): the login, or the link's
    /// signature, is no longer accepted. Never carries the URL.
    #[error("easynews refused the download (the login or the link signature was not accepted)")]
    AuthOrStaleSig,

    /// A second refusal after a fresh search and one retry.
    #[error(
        "the Easynews login was rejected or has expired: check secrets.toml or run `usenaut doctor`"
    )]
    AuthExpired,

    /// The body's length is not the size the search row promised; the `.part` file stays.
    #[error(
        "downloaded {actual} bytes but the search promised {expected}; the partial file was kept"
    )]
    SizeMismatch { expected: u64, actual: u64 },

    /// A request this version cannot serve yet.
    #[error("{what}")]
    Unsupported { what: String },

    /// A choice number outside the shortlist on show.
    #[error("there is no choice {number} in this shortlist")]
    NoSuchChoice { number: usize },

    /// A refused download's row was missing from the fresh search.
    #[error("the release is no longer listed on Easynews")]
    ReleaseGone,

    /// The download was cancelled; the `.part` and its state stay so a rerun resumes.
    #[error("interrupted")]
    Interrupted { bytes_done: u64, total: u64 },

    /// The LLM did not answer: refused, reset, timed out or answered with an error status.
    /// The message never carries the URL.
    #[error("the LLM is unreachable: {message}")]
    LlmUnreachable { message: String },

    /// The LLM ran out of tokens before it answered: null content or `finish_reason` `length`.
    #[error("the LLM ran out of tokens before it answered")]
    LlmTruncated,

    /// The LLM answered, but not with JSON of the shape its schema asked for.
    #[error("the LLM's answer is not usable: {detail}")]
    LlmInvalid { detail: String },

    /// The history database could not be opened, read or written.
    #[error("{message}")]
    History { message: String },

    /// A single-episode request for an episode the show does not have.
    #[error("no such episode: {show} season {season} has episodes {first}-{last}")]
    NoSuchEpisode {
        show: String,
        season: u32,
        episode: u32,
        first: u32,
        last: u32,
    },

    /// A request for a season the show has not aired.
    #[error("no such season: {show} has seasons {first}-{last}")]
    NoSuchSeason {
        show: String,
        season: u32,
        first: u32,
        last: u32,
    },

    /// The episode exists but has not aired yet (or has no air date).
    #[error("{}", not_aired_text(show, *season, *episode, *airs))]
    NotAiredYet {
        show: String,
        season: u32,
        episode: u32,
        airs: Option<Date>,
    },

    /// NZBGeek answered with an error document. Carries NZBGeek's own words, never the key.
    #[error("{}", indexer_text(*code, description))]
    Indexer { code: u32, description: String },

    /// An NZBGeek request failed or its answer was not usable. The message never carries the
    /// URL, which holds the key.
    #[error("NZBGeek request failed: {message}")]
    IndexerRequest { message: String },

    /// TVmaze failed. The message never carries the URL.
    #[error("TVmaze failed: {message}")]
    Metadata { message: String },
}

/// NZBGeek's own words. Key refusals (107, and the 100-series) are named as such.
fn indexer_text(code: u32, description: &str) -> String {
    if (100..200).contains(&code) {
        format!("NZBGeek refused the API key ({description})")
    } else {
        format!("NZBGeek error {code}: {description}")
    }
}

fn not_aired_text(show: &str, season: u32, episode: u32, airs: Option<Date>) -> String {
    let which = format!("{show} S{season:02}E{episode:02}");
    match airs {
        Some(date) => format!("not aired yet: {which} airs {date}"),
        None => format!("not aired yet: {which} has no air date yet"),
    }
}
