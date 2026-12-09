//! The one error type: load failures and Easynews search failures.
//!
//! Variants name the file and the key involved, and never carry a secret value, a
//! response body or a URL with a signature.

use std::path::PathBuf;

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
}
