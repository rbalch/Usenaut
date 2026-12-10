//! One HTTPS stream per file.
//!
//! The first hop carries Basic auth. The farm URL it redirects to is a bearer secret and
//! needs none, so no later hop is sent the credentials, whatever host it names. Errors and
//! file names are built from the request's own fields, never from a URL.

use std::time::{Duration, Instant};

use reqwest::{StatusCode, header};
use tokio::io::AsyncWriteExt;
use url::Url;

use super::{FetchRequest, FetchedFile, ProgressEvent, ProgressSink, Transport};
use crate::easynews::request_error;
use crate::error::{Error, Result};

const USER_AGENT: &str = concat!("usenaut/", env!("CARGO_PKG_VERSION"));
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a stalled stream may stay silent before the download fails.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// Redirects followed after the first hop.
const MAX_REDIRECTS: usize = 5;

/// The single-stream HTTPS transport.
pub struct SingleStream {
    http: reqwest::Client,
    /// Where Basic auth may go; `None` sends it to whatever host the first hop names.
    credential_host: Option<CredentialHost>,
}

/// The one host the Easynews credentials may be sent to.
struct CredentialHost {
    host: String,
    /// The configured base URL is plain http, so a plain-http first hop is allowed too.
    plain_http_ok: bool,
}

impl SingleStream {
    /// A transport that sends the credentials to whatever host the first-hop URL names. For
    /// fakes and tests; production code uses [`SingleStream::for_base_url`].
    pub fn new() -> Result<SingleStream> {
        Self::build(None)
    }

    /// A transport that sends the credentials only to the host of `base_url` (the configured
    /// `easynews.base_url`), and only over https unless that base URL is itself plain http.
    pub fn for_base_url(base_url: &str) -> Result<SingleStream> {
        let bad = || Error::EasynewsRequest {
            message: "the base URL is not a valid http(s) URL".to_owned(),
        };
        let base = Url::parse(base_url).map_err(|_| bad())?;
        let host = base.host_str().ok_or_else(bad)?.to_owned();
        Self::build(Some(CredentialHost {
            host,
            plain_http_ok: base.scheme() == "http",
        }))
    }

    fn may_send_credentials(&self, url: &Url) -> bool {
        match &self.credential_host {
            None => true,
            Some(c) => {
                url.host_str() == Some(c.host.as_str())
                    && (url.scheme() == "https" || (c.plain_http_ok && url.scheme() == "http"))
            }
        }
    }

    fn build(credential_host: Option<CredentialHost>) -> Result<SingleStream> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            // Redirects are followed by hand so the credentials stay on the first hop.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .map_err(request_error)?;
        Ok(SingleStream {
            http,
            credential_host,
        })
    }

    /// The response to read the body from: the first hop with Basic auth, then each redirect
    /// without it.
    async fn open(&self, req: &FetchRequest) -> Result<reqwest::Response> {
        let bad_url = || Error::EasynewsRequest {
            message: "the download URL is not a valid http(s) URL".to_owned(),
        };
        let mut url = Url::parse(req.url.expose()).map_err(|_| bad_url())?;
        if !self.may_send_credentials(&url) {
            return Err(Error::EasynewsRequest {
                message: "refusing to send the Easynews login: the download URL is not on the \
                          configured Easynews host and scheme"
                    .to_owned(),
            });
        }
        let mut resp = self
            .http
            .get(url.clone())
            .basic_auth(
                &req.credentials.username,
                Some(req.credentials.password.expose()),
            )
            .send()
            .await
            .map_err(request_error)?;
        for _ in 0..MAX_REDIRECTS {
            if !resp.status().is_redirection() {
                break;
            }
            let location = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| Error::EasynewsRequest {
                    message: "a redirect arrived without a usable location".to_owned(),
                })?;
            url = url.join(location).map_err(|_| Error::EasynewsRequest {
                message: "a redirect pointed at an invalid URL".to_owned(),
            })?;
            resp = self
                .http
                .get(url.clone())
                .send()
                .await
                .map_err(request_error)?;
        }
        let status = resp.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(Error::AuthOrStaleSig);
        }
        if status.is_redirection() {
            return Err(Error::EasynewsRequest {
                message: "too many redirects".to_owned(),
            });
        }
        if !status.is_success() {
            return Err(Error::EasynewsHttp {
                status: status.as_u16(),
            });
        }
        Ok(resp)
    }
}

#[async_trait::async_trait]
impl Transport for SingleStream {
    async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> Result<FetchedFile> {
        let mut resp = self.open(&req).await?;

        let io_err = |path: &std::path::Path| {
            let path = path.to_path_buf();
            move |source| Error::Io { path, source }
        };
        tokio::fs::create_dir_all(&req.dest_dir)
            .await
            .map_err(io_err(&req.dest_dir))?;
        let (mut file, part, first) = create_part(&req.dest_dir, &req.file_name).await?;

        let started = Instant::now();
        let mut done: u64 = 0;
        while let Some(chunk) = resp.chunk().await.map_err(request_error)? {
            file.write_all(&chunk).await.map_err(io_err(&part))?;
            done += chunk.len() as u64;
            let secs = started.elapsed().as_secs_f64();
            progress(ProgressEvent {
                bytes_done: done,
                total: req.expected_size,
                bytes_per_sec: if secs > 0.0 { done as f64 / secs } else { 0.0 },
            });
            if done > req.expected_size {
                // More than the row promised: stop now rather than fill the disk.
                return Err(Error::SizeMismatch {
                    expected: req.expected_size,
                    actual: done,
                });
            }
        }
        file.flush().await.map_err(io_err(&part))?;

        if done != req.expected_size {
            return Err(Error::SizeMismatch {
                expected: req.expected_size,
                actual: done,
            });
        }
        let target = finalise(&part, &req.dest_dir, &req.file_name, first).await?;
        // Held to here, so no other download takes this `.part` while it is being finalised.
        drop(file);
        Ok(FetchedFile {
            path: target,
            bytes: done,
        })
    }
}

/// Open `<name>.part` and take its lock: the first of `name`, `name (2)`, ... whose `.part` no
/// other live download holds. A stale `.part` is emptied and reused. The lock is held until the
/// file is dropped. Returns the file, its path and the number used.
async fn create_part(
    dir: &std::path::Path,
    file_name: &str,
) -> Result<(tokio::fs::File, std::path::PathBuf, u32)> {
    for n in 1.. {
        let part = dir.join(format!("{}.part", super::numbered(file_name, n)));
        let io = |source| Error::Io {
            path: part.clone(),
            source,
        };
        // Retry the same number while the file we locked turns out to be a ghost.
        loop {
            // No truncate yet: a `.part` another download holds must stay as it is.
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(&part)
                .map_err(io)?;
            match file.try_lock() {
                Ok(()) if is_still_at(&file, &part) => {
                    // Ours: a stale `.part` from an earlier attempt is replaced.
                    file.set_len(0).map_err(io)?;
                    return Ok((tokio::fs::File::from_std(file), part.clone(), n));
                }
                // The holder finalised and removed the path between our open and our lock:
                // this handle is on an unlinked file. Open the path again.
                Ok(()) => {}
                Err(std::fs::TryLockError::WouldBlock) => break,
                Err(std::fs::TryLockError::Error(e)) => return Err(io(e)),
            }
        }
    }
    unreachable!("the numbers never run out")
}

/// Is `file` still what `path` names? False when the path is gone or names another file.
fn is_still_at(file: &std::fs::File, path: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (file.metadata(), std::fs::metadata(path)) {
        (Ok(open), Ok(named)) => open.dev() == named.dev() && open.ino() == named.ino(),
        _ => false,
    }
}

/// Give the finished `part` its final name without replacing a file that is there: a hard
/// link fails if the name is taken (and the next number is tried). Where the filesystem has
/// no hard links, fall back to a rename guarded by an existence check.
async fn finalise(
    part: &std::path::Path,
    dir: &std::path::Path,
    file_name: &str,
    first: u32,
) -> Result<std::path::PathBuf> {
    for n in first.. {
        let target = dir.join(super::numbered(file_name, n));
        match tokio::fs::hard_link(part, &target).await {
            Ok(()) => {
                // The data is safe under its final name; a leftover `.part` is only clutter.
                let _ = tokio::fs::remove_file(part).await;
                return Ok(target);
            }
            // The name is taken (or the link failed and the name is taken all the same).
            Err(_) if target.exists() => {}
            Err(_) => {
                tokio::fs::rename(part, &target)
                    .await
                    .map_err(|source| Error::Io {
                        path: target.clone(),
                        source,
                    })?;
                return Ok(target);
            }
        }
    }
    unreachable!("the numbers never run out")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_file_is_still_at_its_path_until_the_path_is_removed_or_reused() -> std::io::Result<()>
    {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.part");
        let file = std::fs::File::create(&path)?;
        assert!(is_still_at(&file, &path));

        // Another download finalised: the path is gone.
        std::fs::remove_file(&path)?;
        assert!(!is_still_at(&file, &path));

        // And a newcomer created a different file under the same name.
        std::fs::write(&path, "new")?;
        assert!(!is_still_at(&file, &path));
        Ok(())
    }
}
