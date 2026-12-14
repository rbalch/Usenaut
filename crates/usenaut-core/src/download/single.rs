//! One HTTPS stream per file, and the pieces the segmented transport shares with it.
//!
//! The first hop carries Basic auth. The farm URL it redirects to is a bearer secret and
//! needs none, so no later hop is sent the credentials, whatever host it names. Errors and
//! file names are built from the request's own fields, never from a URL.

use std::time::{Duration, Instant};

use reqwest::{StatusCode, header};
use tokio::io::AsyncWriteExt;
use url::Url;

use super::segmented::Throttle;
use super::{
    CancelHandle, FetchRequest, FetchedFile, FileProgress, ProgressEvent, ProgressSink, Transport,
};
use crate::easynews::request_error;
use crate::error::{Error, Result};
use crate::secrets::Secret;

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
#[derive(Clone)]
pub(super) struct CredentialHost {
    host: String,
    /// The configured base URL is plain http, so a plain-http first hop is allowed too.
    plain_http_ok: bool,
}

impl CredentialHost {
    /// The host of `base_url` (the configured `easynews.base_url`), over https unless that
    /// base URL is itself plain http.
    pub(super) fn of_base_url(base_url: &str) -> Result<CredentialHost> {
        let bad = || Error::EasynewsRequest {
            message: "the base URL is not a valid http(s) URL".to_owned(),
        };
        let base = Url::parse(base_url).map_err(|_| bad())?;
        let host = base.host_str().ok_or_else(bad)?.to_owned();
        Ok(CredentialHost {
            host,
            plain_http_ok: base.scheme() == "http",
        })
    }

    fn allows(&self, url: &Url) -> bool {
        url.host_str() == Some(self.host.as_str())
            && (url.scheme() == "https" || (self.plain_http_ok && url.scheme() == "http"))
    }
}

/// The HTTP client every transport uses. Redirects are followed by hand, so the credentials
/// stay on the first hop.
pub(super) fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()
        .map_err(request_error)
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
        Self::build(Some(CredentialHost::of_base_url(base_url)?))
    }

    fn build(credential_host: Option<CredentialHost>) -> Result<SingleStream> {
        Ok(SingleStream {
            http: http_client()?,
            credential_host,
        })
    }
}

/// The first-hop URL, if the Easynews login may be sent to it. Checked before any file is
/// made or any request goes out.
pub(super) fn check_first_hop(
    credential_host: Option<&CredentialHost>,
    req: &FetchRequest,
) -> Result<Url> {
    let url = Url::parse(req.url.expose()).map_err(|_| Error::EasynewsRequest {
        message: "the download URL is not a valid http(s) URL".to_owned(),
    })?;
    if credential_host.is_some_and(|c| !c.allows(&url)) {
        return Err(Error::EasynewsRequest {
            message: "refusing to send the Easynews login: the download URL is not on the \
                      configured Easynews host and scheme"
                .to_owned(),
        });
    }
    Ok(url)
}

/// The response to read a body from: the first hop with Basic auth, then each redirect
/// without it, and `range` (inclusive start and end) on every hop. A refusal on either hop is
/// `AuthOrStaleSig`; any other status that is not a success is `EasynewsHttp`. Alongside the
/// response comes the farm URL it was served from, when at least one redirect led to it: a
/// bearer URL, so a [`Secret`].
pub(super) async fn open_hops(
    http: &reqwest::Client,
    credential_host: Option<&CredentialHost>,
    req: &FetchRequest,
    range: Option<(u64, u64)>,
) -> Result<(reqwest::Response, Option<Secret>)> {
    let get = |url: &Url| ranged_get(http, url, range);
    let mut url = check_first_hop(credential_host, req)?;
    let mut resp = get(&url)
        .basic_auth(
            &req.credentials.username,
            Some(req.credentials.password.expose()),
        )
        .send()
        .await
        .map_err(request_error)?;
    let mut redirected = false;
    for _ in 0..MAX_REDIRECTS {
        if !resp.status().is_redirection() {
            break;
        }
        redirected = true;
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
        resp = get(&url).send().await.map_err(request_error)?;
    }
    let resp = check_status(resp)?;
    let farm = redirected.then(|| Secret::new(url));
    Ok((resp, farm))
}

fn ranged_get(
    http: &reqwest::Client,
    url: &Url,
    range: Option<(u64, u64)>,
) -> reqwest::RequestBuilder {
    let builder = http.get(url.clone());
    match range {
        Some((from, to)) => builder.header(header::RANGE, format!("bytes={from}-{to}")),
        None => builder,
    }
}

/// The response when its status is a success, else the error that status comes to.
fn check_status(resp: reqwest::Response) -> Result<reqwest::Response> {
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

/// What one request straight to a remembered farm URL came to.
pub(super) enum Farm {
    /// A success: read the body from it.
    Open(reqwest::Response),
    /// The URL no longer works (401, 403, 404, 410, a redirect, or no connection): carries the
    /// error a fresh pass would report for it.
    Refused(Error),
}

/// One `range` GET to the farm URL `url`, with no credentials. A refusal that a fresh first
/// hop might cure is [`Farm::Refused`]; any other failure is an error, with no URL in it.
pub(super) async fn open_farm(
    http: &reqwest::Client,
    url: &Secret,
    range: Option<(u64, u64)>,
) -> Result<Farm> {
    let url = Url::parse(url.expose()).map_err(|_| Error::EasynewsRequest {
        message: "the download URL is not a valid http(s) URL".to_owned(),
    })?;
    let resp = match ranged_get(http, &url, range).send().await {
        Ok(resp) => resp,
        Err(e) if e.is_connect() => return Ok(Farm::Refused(request_error(e))),
        Err(e) => return Err(request_error(e)),
    };
    let status = resp.status();
    let stale = status.is_redirection() || matches!(status.as_u16(), 401 | 403 | 404 | 410);
    match check_status(resp) {
        Ok(resp) => Ok(Farm::Open(resp)),
        Err(e) if stale => Ok(Farm::Refused(e)),
        Err(e) => Err(e),
    }
}

/// Write `resp`'s body to `file`, reporting progress as the file `req` names, and return the
/// bytes written. Stops with `SizeMismatch` once the body passes `req.expected_size` or ends
/// short of it, and with `Interrupted` when `cancel` fires; `throttle` paces the writes.
pub(super) async fn drain(
    mut resp: reqwest::Response,
    file: &mut tokio::fs::File,
    part: &std::path::Path,
    req: &FetchRequest,
    progress: &ProgressSink,
    cancel: &CancelHandle,
    throttle: Option<&Throttle>,
) -> Result<u64> {
    let io_err = |source| Error::Io {
        path: part.to_path_buf(),
        source,
    };
    let (expected, name) = (req.expected_size, req.file_name.as_str());
    let started = Instant::now();
    let mut done: u64 = 0;
    loop {
        let chunk = tokio::select! {
            () = cancel.cancelled() => {
                return Err(Error::Interrupted { bytes_done: done, total: expected });
            }
            chunk = resp.chunk() => chunk.map_err(request_error)?,
        };
        let Some(chunk) = chunk else { break };
        if let Some(throttle) = throttle {
            throttle.pay(chunk.len() as u64).await;
        }
        file.write_all(&chunk).await.map_err(io_err)?;
        done += chunk.len() as u64;
        let secs = started.elapsed().as_secs_f64();
        progress(ProgressEvent {
            bytes_done: done,
            total: expected,
            bytes_per_sec: if secs > 0.0 { done as f64 / secs } else { 0.0 },
            files: vec![FileProgress {
                name: name.to_owned(),
                bytes_done: done,
                total: expected,
            }],
        });
        if done > expected {
            // More than the row promised: stop now rather than fill the disk.
            return Err(Error::SizeMismatch {
                expected,
                actual: done,
            });
        }
    }
    file.flush().await.map_err(io_err)?;
    if done != expected {
        return Err(Error::SizeMismatch {
            expected,
            actual: done,
        });
    }
    Ok(done)
}

#[async_trait::async_trait]
impl Transport for SingleStream {
    async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> Result<FetchedFile> {
        let (resp, _) = open_hops(&self.http, self.credential_host.as_ref(), &req, None).await?;

        tokio::fs::create_dir_all(&req.dest_dir)
            .await
            .map_err(|source| Error::Io {
                path: req.dest_dir.clone(),
                source,
            })?;
        let (file, part, first) = create_part(&req.dest_dir, &req.file_name, true).await?;
        let mut file = tokio::fs::File::from_std(file);

        let done = drain(
            resp,
            &mut file,
            &part,
            &req,
            &progress,
            &CancelHandle::new(),
            None,
        )
        .await?;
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
/// other live download holds. A stale `.part` is emptied and reused when `truncate` is set, and
/// left as it is otherwise (for a resume to look at). The lock is held until the file is
/// dropped. Returns the file, its path and the number used.
pub(super) async fn create_part(
    dir: &std::path::Path,
    file_name: &str,
    truncate: bool,
) -> Result<(std::fs::File, std::path::PathBuf, u32)> {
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
                    // Ours: a stale `.part` from an earlier attempt is replaced, if asked.
                    if truncate {
                        file.set_len(0).map_err(io)?;
                    }
                    return Ok((file, part.clone(), n));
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
pub(super) async fn finalise(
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
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn farm_answer(status: u16) -> Result<Farm> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(status))
            .mount(&server)
            .await;
        let http = http_client()?;
        open_farm(&http, &Secret::new(server.uri()), Some((0, 9))).await
    }

    #[tokio::test]
    async fn a_farm_url_that_is_refused_or_gone_is_refused_not_failed() {
        for status in [401, 403, 404, 410, 302] {
            let answer = farm_answer(status).await;
            assert!(matches!(answer, Ok(Farm::Refused(_))), "{status}");
        }
        assert!(matches!(
            farm_answer(403).await,
            Ok(Farm::Refused(Error::AuthOrStaleSig))
        ));
    }

    #[tokio::test]
    async fn any_other_farm_answer_is_not_a_refusal() {
        assert!(matches!(farm_answer(206).await, Ok(Farm::Open(_))));
        for status in [416, 500, 503] {
            let answer = farm_answer(status).await;
            assert!(
                matches!(answer, Err(Error::EasynewsHttp { status: s }) if s == status),
                "{status}"
            );
        }
    }

    #[tokio::test]
    async fn no_connection_is_a_refusal_but_a_dropped_one_is_not() -> std::io::Result<()> {
        let http = http_client().map_err(std::io::Error::other)?;
        let gone = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
            listener.local_addr()?
        };
        let url = Secret::new(format!("http://{gone}/f?sig=SIGSENTINEL"));
        let answer = open_farm(&http, &url, None).await;
        assert!(
            matches!(&answer, Ok(Farm::Refused(e)) if !format!("{e} {e:?}").contains("SIGSENTINEL"))
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let hang_up = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                drop(socket);
            }
        });
        let url = Secret::new(format!("http://{addr}/f"));
        let answer = open_farm(&http, &url, None).await;
        hang_up.abort();
        assert!(answer.is_err());
        Ok(())
    }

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
