//! The one place credentials are read.
//!
//! Secret values live in [`Secret`], whose `Debug` and `Display` print `[redacted]`.
//! Parse errors report only a line number, never the offending text, because a TOML
//! diagnostic would otherwise quote the line holding the password.

use std::fmt;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::paths::EnvLookup;

const USER_ENV: &str = "USENAUT_EASYNEWS_USER";
const PASS_ENV: &str = "USENAUT_EASYNEWS_PASS";
const TMDB_ENV: &str = "USENAUT_TMDB_API_KEY";
const INDEXER_ENV: &str = "USENAUT_INDEXER_API_KEY";

/// A secret string. Never printed; use [`Secret::expose`] at the point of use.
#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The raw value. Call only where the credential is actually sent.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// Easynews account credentials.
#[derive(Debug, Clone)]
pub struct EasynewsCredentials {
    pub username: String,
    pub password: Secret,
}

/// Everything loaded from `secrets.toml` and the environment.
#[derive(Debug, Clone)]
pub struct Secrets {
    pub easynews: EasynewsCredentials,
    pub tmdb_api_key: Option<Secret>,
    pub indexer_api_key: Option<Secret>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSecrets {
    easynews: Option<RawEasynews>,
    tmdb: Option<RawTmdb>,
    indexer: Option<RawIndexer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEasynews {
    username: Option<String>,
    password: Option<Secret>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTmdb {
    api_key: Option<Secret>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIndexer {
    api_key: Option<Secret>,
}

impl Secrets {
    /// Load `<config_dir>/secrets.toml`, with `USENAUT_EASYNEWS_USER`,
    /// `USENAUT_EASYNEWS_PASS`, `USENAUT_TMDB_API_KEY` and `USENAUT_INDEXER_API_KEY` taking precedence. When both are set the file may be
    /// absent. An existing file must have mode exactly 0600.
    pub fn load(config_dir: &Path, env: EnvLookup<'_>) -> Result<Self> {
        let path = config_dir.join("secrets.toml");
        let env_user = env(USER_ENV).filter(|v| !v.is_empty());
        let env_pass = env(PASS_ENV).filter(|v| !v.is_empty());
        let env_tmdb = env(TMDB_ENV).filter(|v| !v.is_empty());
        let env_indexer = env(INDEXER_ENV).filter(|v| !v.is_empty());

        let raw = match std::fs::File::open(&path) {
            Ok(file) => {
                let io_err = |source| Error::Io {
                    path: path.clone(),
                    source,
                };
                let meta = file.metadata().map_err(io_err)?;
                let mode = meta.permissions().mode() & 0o777;
                if mode != 0o600 {
                    return Err(Error::InsecurePermissions { path, mode });
                }
                let mut text = String::new();
                (&file).read_to_string(&mut text).map_err(io_err)?;
                Some(
                    toml::from_str::<RawSecrets>(&text).map_err(|e| Error::Parse {
                        path: path.clone(),
                        message: redacted_parse_message(&text, &e),
                    })?,
                )
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if env_user.is_some() && env_pass.is_some() {
                    None
                } else {
                    return Err(Error::Io {
                        path,
                        source: std::io::Error::new(
                            std::io::ErrorKind::NotFound,
                            format!("not found (or set both {USER_ENV} and {PASS_ENV})"),
                        ),
                    });
                }
            }
            Err(source) => return Err(Error::Io { path, source }),
        };

        let (file_user, file_pass, tmdb, indexer) = match raw {
            Some(r) => {
                let (u, p) = r
                    .easynews
                    .map_or((None, None), |e| (e.username, e.password));
                (
                    u,
                    p,
                    r.tmdb
                        .and_then(|t| t.api_key)
                        .filter(|k| !k.expose().is_empty()),
                    r.indexer
                        .and_then(|i| i.api_key)
                        .filter(|k| !k.expose().is_empty()),
                )
            }
            None => (None, None, None, None),
        };

        let username =
            env_user
                .or(file_user.filter(|u| !u.is_empty()))
                .ok_or(Error::MissingSecret {
                    path: path.clone(),
                    key: "[easynews] username",
                    env_hint: USER_ENV,
                })?;
        let password = env_pass
            .map(Secret::new)
            .or(file_pass.filter(|p| !p.expose().is_empty()))
            .ok_or(Error::MissingSecret {
                path,
                key: "[easynews] password",
                env_hint: PASS_ENV,
            })?;

        Ok(Self {
            easynews: EasynewsCredentials { username, password },
            tmdb_api_key: env_tmdb.map(Secret::new).or(tmdb),
            indexer_api_key: env_indexer.map(Secret::new).or(indexer),
        })
    }
}

/// A parse message with no quoted source text: a line number only.
fn redacted_parse_message(text: &str, err: &toml::de::Error) -> String {
    match err.span() {
        Some(span) => {
            let line = text[..span.start.min(text.len())].matches('\n').count() + 1;
            format!("not valid secrets TOML at line {line} (text withheld)")
        }
        None => "not valid secrets TOML (text withheld)".to_owned(),
    }
}
