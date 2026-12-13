//! A RAR set in the `get` flow: fetch its volumes, unpack the one file inside, name it as any
//! movie and clear the volumes away.
//!
//! Volumes land in `<movies>/.usenaut-partial/<set name>/`, fetched one after another by the
//! ordinary [`Transport`](crate::download::Transport) (so its resume, segments and bandwidth cap
//! apply). The first volume is fetched and looked into before the rest: a set that cannot be
//! unpacked stops there. Set and file names come from outside and are sanitised before they
//! make a path.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{Found, Usenaut, naming};
use crate::download::{FetchedFile, ProgressEvent, ProgressSink};
use crate::easynews::Row;
use crate::error::{Error, Result};
use crate::ladder::RowSource;
use crate::paths::expand_tilde;
use crate::rank::ArchiveSet;
use crate::unrar::{self, Inner};

/// Where the volumes of sets being fetched are kept, under the movies directory.
const PARTIAL: &str = ".usenaut-partial";

/// What the unpacked file is called while it is written, inside the set's directory. No volume
/// can have this name: [`naming::sanitise`] trims leading dots from every volume's.
const UNPACKING: &str = ".unpacking.tmp";

/// The extension a file gets when the set's inner file has none.
const FALLBACK_EXTENSION: &str = "mkv";

fn cannot_unpack(set: &str, why: impl std::fmt::Display) -> Error {
    Error::Unsupported {
        what: format!("cannot unpack {set}: {why}"),
    }
}

/// The directory a set's volumes are kept in: its sanitised name under the partial directory.
fn partial_dir(root: &Path, set: &ArchiveSet) -> PathBuf {
    root.join(PARTIAL).join(naming::sanitise(&set.name))
}

/// A file name for each volume, safe to join to a directory and distinct from the others.
fn volume_names(volumes: &[Row]) -> Vec<String> {
    let mut seen = HashSet::new();
    volumes
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let name = naming::sanitise(&format!("{}{}", row.name, row.extension));
            if seen.insert(name.clone()) {
                name
            } else {
                format!("{i}-{name}")
            }
        })
        .collect()
}

impl Usenaut {
    /// Fetch `set`, unpack it and give the file the movie's name. On success the volumes are
    /// gone; on failure they stay in the directory the error names, so a rerun resumes.
    pub(super) async fn fetch_archive(
        &self,
        found: &Found,
        set: &ArchiveSet,
        source: &RowSource,
        progress: ProgressSink,
    ) -> Result<FetchedFile> {
        let downloads = &self.config.downloads;
        let root = expand_tilde(&downloads.movies, &self.deps.home);
        let dir = partial_dir(&root, set);
        let names = volume_names(&set.volumes);
        let total: u64 = set.volumes.iter().map(|v| v.raw_size).sum();
        let count = set.volumes.len();
        let timed = self.timed(progress);

        let mut paths: Vec<PathBuf> = Vec::new();
        let mut inner: Option<Inner> = None;
        let mut done = 0_u64;
        for (i, (row, name)) in set.volumes.iter().zip(&names).enumerate() {
            self.note(format!("volume {} of {count}", i + 1));
            let sink = shifted(&timed, done, total);
            // Each volume comes from the search that returned it; the set's first volume's
            // search stands in for one the climb did not record.
            let own = found
                .climb
                .as_ref()
                .and_then(|c| c.sources.get(&row.hash))
                .unwrap_or(source);
            let path = self.fetch_volume(own, &dir, name, row, sink).await?;
            done += row.raw_size;
            if i == 0 {
                // The peek: what is inside, before the bulk of the set is fetched.
                match unrar::inspect(&path) {
                    Ok(found_inside) => inner = Some(found_inside),
                    Err(e) => {
                        // `tidy` clears the whole directory; the refusal is the news.
                        tidy(&dir, &root);
                        return Err(cannot_unpack(&set.name, e));
                    }
                }
            }
            paths.push(path);
        }
        let inner = inner.ok_or_else(|| cannot_unpack(&set.name, "no volumes"))?;

        self.note("unpacking".to_owned());
        let extension = Path::new(&inner.name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(FALLBACK_EXTENSION);
        let mut target = naming::movie_target(
            &downloads.templates.movie,
            &root,
            &found.title,
            found.year,
            extension,
        );
        target.file = naming::unused_name(&target.dir, &target.file);
        let unpacked = dir.join(UNPACKING);
        let (volumes, out) = (paths.clone(), unpacked.clone());
        let result = tokio::task::spawn_blocking(move || unrar::extract(&volumes, &out))
            .await
            .map_err(|e| cannot_unpack(&set.name, e))?;
        if let Err(e) = result {
            // A rerun reuses the volumes it finds, so one that fails its CRC would fail again.
            let again = if e == unrar::UnpackError::CrcMismatch {
                "; delete it to download again"
            } else {
                ""
            };
            return Err(Error::Unsupported {
                what: format!(
                    "cannot unpack {}: {e} (the volumes are kept in {}{again})",
                    set.name,
                    dir.display()
                ),
            });
        }
        let io = |path: &Path| {
            let path = path.to_path_buf();
            move |source| Error::Io { path, source }
        };
        std::fs::create_dir_all(&target.dir).map_err(io(&target.dir))?;
        let path = target.dir.join(&target.file);
        std::fs::rename(&unpacked, &path).map_err(io(&path))?;
        let bytes = std::fs::metadata(&path).map_err(io(&path))?.len();
        tidy(&dir, &root);
        Ok(FetchedFile { path, bytes })
    }

    /// One volume into `dir`: as it is when a complete one is already there, else fetched.
    async fn fetch_volume(
        &self,
        source: &RowSource,
        dir: &Path,
        name: &str,
        row: &Row,
        progress: ProgressSink,
    ) -> Result<PathBuf> {
        let path = dir.join(name);
        match std::fs::metadata(&path) {
            Ok(m) if m.len() == row.raw_size => return Ok(path),
            // A volume of another size is not one to resume from.
            Ok(_) => {
                // Ignored on purpose: if it cannot be removed, the fetch says so.
                let _ = std::fs::remove_file(&path);
            }
            Err(_) => {}
        }
        let target = naming::Target {
            dir: dir.to_path_buf(),
            file: name.to_owned(),
        };
        let fetched = self.fetch_from(&target, source, row, progress).await?;
        Ok(fetched.path)
    }

    /// Tell whoever listens that the set is at a new stage.
    fn note(&self, line: String) {
        if let Some(sink) = &self.notes {
            sink(line);
        }
    }
}

/// `inner` seeing a fetch of one volume as part of the whole set: `done` bytes already in,
/// `total` bytes to fetch.
fn shifted(inner: &ProgressSink, done: u64, total: u64) -> ProgressSink {
    let inner = Arc::clone(inner);
    Arc::new(move |event: ProgressEvent| {
        inner(ProgressEvent {
            bytes_done: done + event.bytes_done,
            total,
            ..event
        });
    })
}

/// Remove a set's directory, and the partial directory too when nothing else is in it.
fn tidy(dir: &Path, root: &Path) {
    // Ignored on purpose: a leftover directory is clutter, not a failure of a finished get.
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir(root.join(PARTIAL));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(name: &str, ext: &str, hash: &str) -> std::result::Result<Row, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "hash": hash, "fn": name, "extension": ext, "rawSize": 10, "sig": "s"
        }))
    }

    fn set(name: &str, first_hash: &str) -> std::result::Result<ArchiveSet, serde_json::Error> {
        Ok(ArchiveSet {
            name: name.to_owned(),
            poster: "p".to_owned(),
            volumes: vec![volume(name, ".rar", first_hash)?],
            size_bytes: 10,
            passworded: false,
        })
    }

    #[test]
    fn a_hostile_set_name_stays_one_path_component_in_the_partial_directory()
    -> std::result::Result<(), serde_json::Error> {
        let root = Path::new("/movies");
        let plain = partial_dir(root, &set("Film", "h")?);
        assert_eq!(plain, root.join(PARTIAL).join("Film"));
        let evil = partial_dir(root, &set("../../x/y", "h")?);
        assert_eq!(evil.parent(), Some(root.join(PARTIAL).as_path()));
        Ok(())
    }

    #[test]
    fn no_volume_can_be_named_like_the_file_being_written()
    -> std::result::Result<(), serde_json::Error> {
        // `sanitise` trims leading dots, so this volume is `unpacking.tmp`, not `.unpacking.tmp`.
        let names = volume_names(&[volume(".unpacking", ".tmp", "h")?]);
        assert_eq!(names, vec!["unpacking.tmp".to_owned()]);
        assert!(names.iter().all(|n| n != UNPACKING));
        assert!(UNPACKING.starts_with('.'));
        Ok(())
    }

    #[test]
    fn volumes_that_sanitise_alike_are_told_apart() -> std::result::Result<(), serde_json::Error> {
        let names = volume_names(&[volume("a/b", ".rar", "1")?, volume("ab", ".rar", "2")?]);
        assert_eq!(names[0], "ab.rar");
        assert_ne!(names[0], names[1]);
        Ok(())
    }
}
