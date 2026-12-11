//! Config and data directory resolution.
//!
//! Functions take an environment lookup (`&dyn Fn(&str) -> Option<String>`) rather than
//! reading the process environment, so tests need no `set_var`. Production code passes
//! [`process_env`].

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// Look up an environment variable by name.
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The real process environment.
pub fn process_env(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

fn non_empty(env: EnvLookup<'_>, key: &str) -> Option<String> {
    env(key).filter(|v| !v.is_empty())
}

fn xdg_dir(
    env: EnvLookup<'_>,
    what: &'static str,
    var: &'static str,
    home_rel: &str,
) -> Result<PathBuf> {
    if let Some(base) = non_empty(env, var) {
        return Ok(PathBuf::from(base).join("usenaut"));
    }
    let home = non_empty(env, "HOME").ok_or(Error::NoHome { what, var })?;
    Ok(PathBuf::from(home).join(home_rel).join("usenaut"))
}

/// `$XDG_CONFIG_HOME/usenaut`, else `~/.config/usenaut`.
pub fn config_dir(env: EnvLookup<'_>) -> Result<PathBuf> {
    xdg_dir(env, "config", "XDG_CONFIG_HOME", ".config")
}

/// `$XDG_DATA_HOME/usenaut`, else `~/.local/share/usenaut`.
pub fn data_dir(env: EnvLookup<'_>) -> Result<PathBuf> {
    xdg_dir(env, "data", "XDG_DATA_HOME", ".local/share")
}

/// Expand a leading `~` or `~/` against `home`. Other paths are returned unchanged.
pub fn expand_tilde(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        home.to_path_buf()
    } else if let Some(rest) = path.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(path)
    }
}
