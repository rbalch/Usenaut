//! Parallel `Range` segments into a `.part` file: resumable, with a bandwidth cap.
//!
//! The file is fetched in chunks (8 MiB in production), each its own `Range` request; `segments` workers pull
//! the next chunk to fetch from one queue. A chunk counts as done once all its bytes are
//! written, and the done ranges go to the sidecar `<name>.part.state` after every chunk, so a
//! rerun fetches only what is missing. The sidecar holds the size, the row hash and the done
//! ranges: never a URL or a sig. A server that will not honour `Range` (a 416, or a 200 with
//! the whole body) sends the download back to one plain stream from the start.
//!
//! Basic auth and the credential-host pin are `single.rs`'s, shared and not copied.

use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::{StatusCode, header};
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use super::single::{
    CredentialHost, Farm, check_first_hop, create_part, drain, finalise, http_client, open_farm,
    open_hops,
};
use super::{
    CancelHandle, FetchRequest, FetchedFile, FileProgress, ProgressEvent, ProgressSink, Transport,
};
use crate::easynews::{Clock, request_error};
use crate::error::{Error, Result};
use crate::secrets::Secret;

/// What a `chunk_bytes` of 0 is read as.
const MIN_CHUNK_BYTES: u64 = 1024 * 1024;

/// Bytes per `Range` request in production: 8 MiB.
pub const DOWNLOAD_CHUNK_BYTES: u64 = 8 * 1024 * 1024;

/// How a segmented fetch runs.
#[derive(Clone)]
pub struct SegmentOptions {
    /// Chunks fetched at once (`downloads.segments`).
    pub segments: u32,
    /// Bytes per `Range` request, and the most a resume refetches per segment; 0 is read as
    /// 1 MiB.
    pub chunk_bytes: u64,
    /// The cap shared by every segment; `None` is no cap.
    pub bytes_per_sec: Option<u64>,
    /// Stops the fetch, keeping what it has.
    pub cancel: CancelHandle,
}

/// The default transport: parallel, resumable, throttled.
pub struct SegmentedTransport {
    http: reqwest::Client,
    credential_host: Option<CredentialHost>,
    segments: usize,
    chunk_bytes: u64,
    cancel: CancelHandle,
    throttle: Option<Arc<Throttle>>,
    clock: Arc<dyn Clock>,
}

impl SegmentedTransport {
    /// A transport that sends the credentials to whatever host the first-hop URL names. For
    /// fakes and tests; production code uses [`SegmentedTransport::for_base_url`].
    pub fn new(opts: SegmentOptions, clock: Arc<dyn Clock>) -> Result<SegmentedTransport> {
        Self::build(None, opts, clock)
    }

    /// A transport that sends the credentials only to the host of `base_url`, and only over
    /// https unless that base URL is itself plain http: the same pin as
    /// [`super::SingleStream::for_base_url`].
    pub fn for_base_url(
        base_url: &str,
        opts: SegmentOptions,
        clock: Arc<dyn Clock>,
    ) -> Result<SegmentedTransport> {
        Self::build(Some(CredentialHost::of_base_url(base_url)?), opts, clock)
    }

    fn build(
        credential_host: Option<CredentialHost>,
        opts: SegmentOptions,
        clock: Arc<dyn Clock>,
    ) -> Result<SegmentedTransport> {
        Ok(SegmentedTransport {
            http: http_client()?,
            credential_host,
            segments: opts.segments.max(1) as usize,
            chunk_bytes: if opts.chunk_bytes == 0 {
                MIN_CHUNK_BYTES
            } else {
                opts.chunk_bytes
            },
            cancel: opts.cancel,
            throttle: opts
                .bytes_per_sec
                .map(|rate| Arc::new(Throttle::new(rate, clock.clone()))),
            clock,
        })
    }
}

#[async_trait::async_trait]
impl Transport for SegmentedTransport {
    async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> Result<FetchedFile> {
        let total = req.expected_size;
        // A Ctrl-C handler cancels the handle only while a fetch is running.
        let _armed = self.cancel.armed();
        // The cap counts from here, not from when the transport was built.
        if let Some(throttle) = &self.throttle {
            throttle.reset();
        }
        // Refused before any file is made or any request goes out.
        check_first_hop(self.credential_host.as_ref(), &req)?;
        tokio::fs::create_dir_all(&req.dest_dir)
            .await
            .map_err(|source| Error::Io {
                path: req.dest_dir.clone(),
                source,
            })?;
        // Not truncated: what a resume wants is in there.
        let (file, part, first) = create_part(&req.dest_dir, &req.file_name, false).await?;
        let state_path = state_path_of(&part);
        let done = match resumable(&file, &state_path, total, &req.hash) {
            Some(done) => done,
            None => {
                start_over(&file, &part, &state_path, total, &req.hash)?;
                RangeSet::default()
            }
        };
        let began = self.clock.now();
        let resumed = done.covered();
        let cursor = Cursor::new(done.missing(total), self.chunk_bytes);
        let job = Arc::new(Job {
            http: self.http.clone(),
            credential_host: self.credential_host.clone(),
            file: Arc::new(file),
            part,
            state_path,
            record_lock: Arc::new(tokio::sync::Mutex::new(())),
            throttle: self.throttle.clone(),
            cancel: self.cancel.clone(),
            clock: self.clock.clone(),
            progress,
            began,
            resumed,
            bytes: Mutex::new(resumed),
            done: Mutex::new(done),
            cursor,
            farm: FarmCache::default(),
            req,
        });
        job.report(0);

        let ran = job.run(self.segments).await;
        // A record dropped mid-flight keeps running and holds this lock until it is done: wait
        // for it, so nothing below touches the part or the sidecar under a stray save.
        drop(job.record_lock.clone().lock_owned().await);
        let flow = match ran {
            Ok(flow) => flow,
            Err(e) => {
                job.discard_if_nothing_fetched();
                return Err(e);
            }
        };
        match flow {
            Flow::Finished => job.finish(first).await,
            Flow::Fallback => job.stream_from_start(first).await,
            Flow::Cancelled => Err(Error::Interrupted {
                bytes_done: job.lock_done().covered(),
                total,
            }),
        }
    }
}

/// How a worker (or the whole fetch) ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    /// Every chunk this worker could take is done.
    Finished,
    /// The cancel handle fired.
    Cancelled,
    /// The server will not honour `Range`.
    Fallback,
}

/// What one chunk's request came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Done,
    Fallback,
}

/// One fetch in flight, shared by its workers.
struct Job {
    http: reqwest::Client,
    credential_host: Option<CredentialHost>,
    req: FetchRequest,
    /// Locked for the whole fetch; chunks are written at their own offsets.
    file: Arc<std::fs::File>,
    part: PathBuf,
    state_path: PathBuf,
    throttle: Option<Arc<Throttle>>,
    cancel: CancelHandle,
    clock: Arc<dyn Clock>,
    progress: ProgressSink,
    began: Duration,
    /// Bytes already on disk when this fetch began.
    resumed: u64,
    /// Bytes on disk now, in-flight chunks included. Held while progress is reported, so
    /// the events come out in order.
    bytes: Mutex<u64>,
    done: Mutex<RangeSet>,
    /// Held across one record, so the sidecars of one file are saved in the order they were
    /// snapshotted.
    record_lock: Arc<tokio::sync::Mutex<()>>,
    /// What is left to fetch; workers take the next chunk from it when they are free.
    cursor: Cursor,
    /// The farm URL the first hop redirected to: a bearer URL, so a `Secret`. Shared by the
    /// workers; never held across an `.await`.
    farm: FarmCache,
}

impl Job {
    fn lock_done(&self) -> std::sync::MutexGuard<'_, RangeSet> {
        // A poisoned lock means a worker panicked; the ranges are still what was written.
        self.done.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Add `more` bytes to the count and report it.
    fn report(&self, more: u64) {
        let mut bytes = self.bytes.lock().unwrap_or_else(|e| e.into_inner());
        *bytes += more;
        let secs = self.clock.now().saturating_sub(self.began).as_secs_f64();
        let moved = bytes.saturating_sub(self.resumed);
        (self.progress)(ProgressEvent {
            bytes_done: *bytes,
            total: self.req.expected_size,
            bytes_per_sec: if secs > 0.0 { moved as f64 / secs } else { 0.0 },
            files: vec![FileProgress {
                name: self.req.file_name.clone(),
                bytes_done: *bytes,
                total: self.req.expected_size,
            }],
        });
    }

    /// Run `segments` workers over the chunk queue until it is empty, one fails, the handle
    /// fires, or the server refuses `Range`.
    async fn run(self: &Arc<Self>, segments: usize) -> Result<Flow> {
        let mut workers = JoinSet::new();
        for _ in 0..segments.min(self.cursor.chunk_count()) {
            workers.spawn(self.clone().worker());
        }
        while let Some(joined) = workers.join_next().await {
            let flow = match joined {
                Ok(Ok(flow)) => flow,
                Ok(Err(e)) => {
                    stop(&mut workers).await;
                    return Err(e);
                }
                Err(_) => {
                    stop(&mut workers).await;
                    return Err(Error::EasynewsRequest {
                        message: "a download task failed".to_owned(),
                    });
                }
            };
            match flow {
                Flow::Fallback => {
                    stop(&mut workers).await;
                    return Ok(Flow::Fallback);
                }
                // A worker that saw the handle fire leaves the chunks it did not take; the
                // handle itself says so below.
                Flow::Cancelled | Flow::Finished => {}
            }
        }
        let missing = self.lock_done().missing(self.req.expected_size);
        Ok(if missing.is_empty() {
            Flow::Finished
        } else if self.cancel.is_cancelled() {
            Flow::Cancelled
        } else {
            // Every worker ended and chunks are still missing: refuse to call that done.
            return Err(Error::SizeMismatch {
                expected: self.req.expected_size,
                actual: self.lock_done().covered(),
            });
        })
    }

    /// Take chunks from the queue, one request at a time.
    async fn worker(self: Arc<Self>) -> Result<Flow> {
        loop {
            if self.cancel.is_cancelled() {
                return Ok(Flow::Cancelled);
            }
            let Some((from, to)) = self.cursor.next() else {
                return Ok(Flow::Finished);
            };
            let step = tokio::select! {
                () = self.cancel.cancelled() => return Ok(Flow::Cancelled),
                step = self.fetch_chunk(from, to) => step?,
            };
            if step == Step::Fallback {
                return Ok(Flow::Fallback);
            }
        }
    }

    /// The first hop and its redirects, remembering the farm URL they lead to.
    async fn open_first(&self, range: Option<(u64, u64)>) -> Result<reqwest::Response> {
        let (resp, farm) =
            open_hops(&self.http, self.credential_host.as_ref(), &self.req, range).await?;
        if let Some(farm) = farm {
            self.farm.set(farm);
        }
        Ok(resp)
    }

    /// The response for `range`: straight from the remembered farm URL when there is one. A
    /// refusal forgets it and tries once more, on whatever another worker has remembered
    /// meanwhile or else through the first hop.
    async fn open_chunk(&self, range: (u64, u64)) -> Result<reqwest::Response> {
        let range = Some(range);
        let Some(url) = self.farm.get() else {
            return self.open_first(range).await;
        };
        if let Farm::Open(resp) = open_farm(&self.http, &url, range).await? {
            return Ok(resp);
        }
        self.farm.forget(&url);
        let Some(next) = self.farm.get() else {
            return self.open_first(range).await;
        };
        match open_farm(&self.http, &next, range).await? {
            Farm::Open(resp) => Ok(resp),
            Farm::Refused(e) => {
                self.farm.forget(&next);
                Err(e)
            }
        }
    }

    /// Fetch bytes `from..to` into the file and record them as done.
    async fn fetch_chunk(&self, from: u64, to: u64) -> Result<Step> {
        let total = self.req.expected_size;
        let opened = self.open_chunk((from, to - 1)).await;
        let mut resp = match opened {
            Ok(resp) => resp,
            Err(Error::EasynewsHttp { status: 416 }) => return Ok(Step::Fallback),
            Err(e) => return Err(e),
        };
        if resp.status() != StatusCode::PARTIAL_CONTENT {
            // A 200: the whole body, whatever was asked.
            return Ok(Step::Fallback);
        }
        check_content_range(resp.headers(), from, to, total)?;

        let mut at = from;
        while let Some(bytes) = resp.chunk().await.map_err(request_error)? {
            let len = bytes.len() as u64;
            if at + len > to {
                return Err(Error::SizeMismatch {
                    expected: total,
                    actual: at + len,
                });
            }
            if let Some(throttle) = &self.throttle {
                throttle.pay(len).await;
            }
            let file = self.file.clone();
            blocking(&self.part, move || file.write_all_at(&bytes, at)).await?;
            at += len;
            self.report(len);
        }
        if at != to {
            return Err(Error::SizeMismatch {
                expected: total,
                actual: at,
            });
        }
        self.lock_done().insert(from, to);
        // The snapshot is read only once the previous record has finished, so a later record
        // never saves an older snapshot than an earlier one.
        let serial = self.record_lock.clone().lock_owned().await;
        let snapshot = self.lock_done().clone();
        record(
            serial,
            self.file.clone(),
            &self.part,
            &self.state_path,
            total,
            &self.req.hash,
            snapshot,
        )
        .await?;
        Ok(Step::Done)
    }

    /// Everything is on disk: check it, give it its final name, drop the sidecar.
    async fn finish(&self, first: u32) -> Result<FetchedFile> {
        let total = self.req.expected_size;
        let on_disk = self.file.metadata().map_err(|e| self.io(e))?.len();
        if on_disk != total {
            return Err(Error::SizeMismatch {
                expected: total,
                actual: on_disk,
            });
        }
        let path = finalise(&self.part, &self.req.dest_dir, &self.req.file_name, first).await?;
        // Ignored on purpose: the file is safe under its name; a stray sidecar is discarded
        // by the next download that finds no `.part` beside it.
        let _ = tokio::fs::remove_file(&self.state_path).await;
        Ok(FetchedFile { path, bytes: total })
    }

    /// The fallback: discard the `.part` and its state and take one plain stream.
    async fn stream_from_start(&self, first: u32) -> Result<FetchedFile> {
        let total = self.req.expected_size;
        self.file.set_len(0).map_err(|e| self.io(e))?;
        // Ignored on purpose: no sidecar to remove is as good as one removed.
        let _ = std::fs::remove_file(&self.state_path);
        let (resp, _) =
            open_hops(&self.http, self.credential_host.as_ref(), &self.req, None).await?;
        let mut file = tokio::fs::File::from_std(self.file.try_clone().map_err(|e| self.io(e))?);
        drain(
            resp,
            &mut file,
            &self.part,
            &self.req,
            &self.progress,
            &self.cancel,
            self.throttle.as_deref(),
        )
        .await?;
        let path = finalise(&self.part, &self.req.dest_dir, &self.req.file_name, first).await?;
        Ok(FetchedFile { path, bytes: total })
    }

    /// A fetch that failed before a single chunk was on disk leaves nothing worth resuming:
    /// remove the empty `.part` and its sidecar rather than a full-size file of zeros.
    fn discard_if_nothing_fetched(&self) {
        if self.lock_done().covered() == 0 {
            // Ignored on purpose: a leftover is discarded by the next download that finds it.
            let _ = std::fs::remove_file(&self.state_path);
            let _ = std::fs::remove_file(&self.part);
        }
    }

    fn io(&self, source: std::io::Error) -> Error {
        Error::Io {
            path: self.part.clone(),
            source,
        }
    }
}

/// The farm URL shared by a file's workers. Its lock is held only to copy or swap the value,
/// never across an `.await`.
#[derive(Default)]
struct FarmCache(Mutex<Option<Secret>>);

impl FarmCache {
    fn get(&self) -> Option<Secret> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, url: Secret) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(url);
    }

    /// Forget `failed`, unless another worker has already replaced it.
    fn forget(&self, failed: &Secret) {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if held.as_ref().is_some_and(|f| f.expose() == failed.expose()) {
            *held = None;
        }
    }
}

/// Abort what is still running and wait for it to be gone.
async fn stop(workers: &mut JoinSet<Result<Flow>>) {
    workers.abort_all();
    while workers.join_next().await.is_some() {}
}

/// The `Content-Range` of a 206, when it has one, must be the range asked for in a file of
/// the size the row promised.
fn check_content_range(headers: &header::HeaderMap, from: u64, to: u64, total: u64) -> Result<()> {
    let Some(value) = headers.get(header::CONTENT_RANGE) else {
        return Ok(());
    };
    let wrong = || Error::EasynewsRequest {
        message: "the server answered a different range than the one asked for".to_owned(),
    };
    let text = value.to_str().map_err(|_| wrong())?;
    let (span, size) = text
        .strip_prefix("bytes ")
        .and_then(|t| t.split_once('/'))
        .ok_or_else(wrong)?;
    let (start, end) = span.split_once('-').ok_or_else(wrong)?;
    let (start, end): (u64, u64) = (
        start.parse().map_err(|_| wrong())?,
        end.parse().map_err(|_| wrong())?,
    );
    if (start, end) != (from, to - 1) {
        return Err(wrong());
    }
    match size.parse::<u64>() {
        Ok(size) if size != total => Err(Error::SizeMismatch {
            expected: total,
            actual: size,
        }),
        _ => Ok(()),
    }
}

/// `<part>.state`.
fn state_path_of(part: &Path) -> PathBuf {
    let mut name = part.as_os_str().to_owned();
    name.push(".state");
    PathBuf::from(name)
}

/// The sidecar: no URL, no sig.
#[derive(Serialize, Deserialize)]
struct State {
    total: u64,
    hash: String,
    done: Vec<[u64; 2]>,
}

/// The done ranges of a download this one may resume: a sidecar that agrees on size and row
/// hash, beside a `.part` long enough to hold everything the sidecar calls done (and no longer
/// than the file). `None` for anything else.
fn resumable(file: &std::fs::File, state_path: &Path, total: u64, hash: &str) -> Option<RangeSet> {
    let state: State = serde_json::from_str(&std::fs::read_to_string(state_path).ok()?).ok()?;
    if state.total != total || state.hash != hash {
        return None;
    }
    let done = RangeSet::from_pairs(&state.done, total)?;
    let len = file.metadata().ok()?.len();
    let held = done.0.last().map_or(0, |r| r.1);
    (held <= len && len <= total).then_some(done)
}

/// Empty the `.part` and write a sidecar with nothing done. The `.part` is not sized up front: it
/// grows as chunks land, so a row that promises an absurd size costs nothing until bytes arrive.
fn start_over(
    file: &std::fs::File,
    part: &Path,
    state_path: &Path,
    total: u64,
    hash: &str,
) -> Result<()> {
    let io = |source| Error::Io {
        path: part.to_path_buf(),
        source,
    };
    file.set_len(0).map_err(io)?;
    save_state(state_path, total, hash, &RangeSet::default())
}

/// Make what is in `file` durable, and only then write the sidecar that says it is there: a
/// power cut can lose the sidecar's newest line, never leave it claiming bytes that did not land.
///
/// The sync-before-save order is not tested, by design: no test can cut the power, and a fake
/// file would test the fake. The tests check what the sidecar says, not when it was written.
///
/// `serial` is held by the blocking work itself until the save is done, even when the awaiting
/// future is dropped.
async fn record(
    serial: tokio::sync::OwnedMutexGuard<()>,
    file: Arc<std::fs::File>,
    part: &Path,
    state_path: &Path,
    total: u64,
    hash: &str,
    done: RangeSet,
) -> Result<()> {
    let state_path = state_path.to_path_buf();
    let hash = hash.to_owned();
    let owned = part.to_path_buf();
    run_holding(serial, part, move || {
        file.sync_data().map_err(|source| Error::Io {
            path: owned,
            source,
        })?;
        save_state(&state_path, total, &hash, &done)
    })
    .await
}

/// [`run_blocking`], with `serial` moved into the work: it is released only when `op` ends.
async fn run_holding<T: Send + 'static>(
    serial: tokio::sync::OwnedMutexGuard<()>,
    path: &Path,
    op: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    run_blocking(path, move || {
        let _serial = serial;
        op()
    })
    .await
}

/// Run blocking disk work off the runtime thread.
///
/// Dropped work runs to completion: dropping the future does not stop `op`. An orphaned chunk
/// write is harmless, because its range never entered the done set, so nothing claims it. An
/// orphaned record is harmless, because it holds the record lock that `fetch` waits on before it
/// touches the part or the sidecar.
async fn run_blocking<T: Send + 'static>(
    path: &Path,
    op: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    // A `JoinError` is a panic in `op`, or a runtime going away: an error, never the caller's panic.
    tokio::task::spawn_blocking(op)
        .await
        .map_err(|e| Error::Io {
            path: path.to_path_buf(),
            source: std::io::Error::other(format!("disk work did not finish: {e}")),
        })?
}

/// [`run_blocking`] for work that fails with an `io::Error`, named after `path`.
async fn blocking<T: Send + 'static>(
    path: &Path,
    op: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T> {
    let owned = path.to_path_buf();
    run_blocking(path, move || {
        op().map_err(|source| Error::Io {
            path: owned,
            source,
        })
    })
    .await
}

/// Write the sidecar through a temporary file, so a reader never sees half of it.
fn save_state(path: &Path, total: u64, hash: &str, done: &RangeSet) -> Result<()> {
    let state = State {
        total,
        hash: hash.to_owned(),
        done: done.0.iter().map(|&(a, b)| [a, b]).collect(),
    };
    let io = |source| Error::Io {
        path: path.to_path_buf(),
        source,
    };
    let text = serde_json::to_string(&state).map_err(|e| Error::Parse {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

/// Sorted, non-overlapping, non-adjacent byte ranges, each `(start, end_exclusive)`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct RangeSet(Vec<(u64, u64)>);

impl RangeSet {
    /// The ranges of a sidecar, if they are sane: each non-empty, inside `total`, in order and
    /// apart.
    fn from_pairs(pairs: &[[u64; 2]], total: u64) -> Option<RangeSet> {
        let mut last_end = None;
        for &[a, b] in pairs {
            if a >= b || b > total || last_end.is_some_and(|e| a <= e) {
                return None;
            }
            last_end = Some(b);
        }
        Some(RangeSet(pairs.iter().map(|&[a, b]| (a, b)).collect()))
    }

    fn insert(&mut self, from: u64, to: u64) {
        self.0.push((from, to));
        self.0.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(self.0.len());
        for &(a, b) in &self.0 {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        self.0 = merged;
    }

    /// Bytes in the set.
    fn covered(&self) -> u64 {
        self.0.iter().map(|(a, b)| b - a).sum()
    }

    /// The gaps in `0..total`.
    fn missing(&self, total: u64) -> Vec<(u64, u64)> {
        let mut gaps = Vec::new();
        let mut at = 0;
        for &(a, b) in &self.0 {
            if a > at {
                gaps.push((at, a));
            }
            at = at.max(b);
        }
        if at < total {
            gaps.push((at, total));
        }
        gaps
    }
}

/// What is left to fetch, handed out one chunk at a time: the next piece of the missing ranges,
/// cut at the chunk-size marks of the file. Nothing is listed up front, so what it costs does not
/// depend on the size of the file.
struct Cursor {
    ranges: Vec<(u64, u64)>,
    /// Bytes per chunk; never 0.
    chunk: u64,
    /// Which range, and where in it the next chunk starts.
    at: Mutex<(usize, u64)>,
}

impl Cursor {
    fn new(ranges: Vec<(u64, u64)>, chunk: u64) -> Cursor {
        let start = ranges.first().map_or(0, |r| r.0);
        Cursor {
            ranges,
            chunk,
            at: Mutex::new((0, start)),
        }
    }

    /// How many chunks the ranges hold in all.
    fn chunk_count(&self) -> usize {
        let marks: u64 = self
            .ranges
            .iter()
            .map(|&(from, to)| (to - 1) / self.chunk - from / self.chunk + 1)
            .sum();
        usize::try_from(marks).unwrap_or(usize::MAX)
    }

    /// The next chunk, or `None` once every range is used up.
    fn next(&self) -> Option<(u64, u64)> {
        let mut at = self.at.lock().unwrap_or_else(|e| e.into_inner());
        let (mut i, mut from) = *at;
        while let Some(&(_, to)) = self.ranges.get(i) {
            if from < to {
                let end = to.min((from / self.chunk + 1) * self.chunk);
                *at = (i, end);
                return Some((from, end));
            }
            i += 1;
            from = self.ranges.get(i).map_or(0, |r| r.0);
        }
        *at = (i, from);
        None
    }
}

/// A token bucket shared by every segment, driven by the injected clock. It starts empty,
/// so N bytes a second is at most N bytes in the first second too, and holds at most one
/// second's worth, so an idle spell is no licence to burst.
pub(super) struct Throttle {
    rate: u64,
    clock: Arc<dyn Clock>,
    tokens: Mutex<Tokens>,
}

/// Nanoseconds in a second, which is also how many token units make one byte.
const NANOS: u128 = 1_000_000_000;

/// The bucket's fill, in byte-nanoseconds so that no rounding creeps in.
struct Tokens {
    units: u128,
    at: Duration,
}

impl Tokens {
    /// Grant up to `want` bytes at time `now`, or say how long to wait before asking again.
    /// Nothing is granted until at least `min(want, rate / 10)` bytes are in the bucket, so a
    /// waiting segment sleeps in tenth-of-a-second steps and not byte by byte.
    fn take(&mut self, now: Duration, rate: u64, want: u64) -> std::result::Result<u64, Duration> {
        if now > self.at {
            let idle = (now - self.at).as_nanos();
            self.units = (self.units + idle * u128::from(rate)).min(u128::from(rate) * NANOS);
            self.at = now;
        }
        let need = u128::from(want.min((rate / 10).max(1))) * NANOS;
        if self.units >= need {
            let grant = want.min((self.units / NANOS) as u64);
            self.units -= u128::from(grant) * NANOS;
            Ok(grant)
        } else {
            let wait = (need - self.units).div_ceil(u128::from(rate));
            Err(Duration::from_nanos(wait as u64))
        }
    }
}

impl Throttle {
    /// Empty the bucket and start its clock now, so a pause before a fetch is no credit.
    fn reset(&self) {
        let now = self.clock.now();
        let mut tokens = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
        *tokens = Tokens { units: 0, at: now };
    }

    fn new(rate: u64, clock: Arc<dyn Clock>) -> Throttle {
        let at = clock.now();
        Throttle {
            rate: rate.max(1),
            clock,
            tokens: Mutex::new(Tokens { units: 0, at }),
        }
    }

    /// Wait until `bytes` may be written.
    pub(super) async fn pay(&self, bytes: u64) {
        let mut owed = bytes;
        while owed > 0 {
            let granted = {
                let now = self.clock.now();
                let mut tokens = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
                tokens.take(now, self.rate, owed)
            };
            match granted {
                Ok(n) => owed -= n,
                Err(wait) => self.clock.sleep(wait).await,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgetting_a_farm_url_clears_it_only_while_it_is_the_one_held() {
        let cache = FarmCache::default();
        assert!(cache.get().is_none());
        let old = Secret::new("https://farm/old");
        cache.set(old.clone());
        cache.set(Secret::new("https://farm/new"));
        cache.forget(&old);
        assert_eq!(
            cache.get().map(|s| s.expose().to_owned()).as_deref(),
            Some("https://farm/new")
        );
        cache.forget(&Secret::new("https://farm/new"));
        assert!(cache.get().is_none());
    }

    fn set(ranges: &[(u64, u64)]) -> RangeSet {
        RangeSet(ranges.to_vec())
    }

    #[test]
    fn inserting_merges_overlapping_and_adjacent_ranges_in_order() {
        let mut s = RangeSet::default();
        s.insert(10, 20);
        s.insert(0, 5);
        assert_eq!(s, set(&[(0, 5), (10, 20)]));
        s.insert(5, 10);
        assert_eq!(s, set(&[(0, 20)]));
        s.insert(3, 7);
        assert_eq!(s, set(&[(0, 20)]));
        s.insert(30, 40);
        s.insert(18, 31);
        assert_eq!(s, set(&[(0, 40)]));
        s.insert(50, 60);
        s.insert(41, 42);
        assert_eq!(s, set(&[(0, 40), (41, 42), (50, 60)]));
    }

    #[test]
    fn covered_and_missing_describe_the_gaps_up_to_the_total() {
        let s = set(&[(2, 4), (6, 8)]);
        assert_eq!(s.covered(), 4);
        assert_eq!(s.missing(10), vec![(0, 2), (4, 6), (8, 10)]);
        assert_eq!(s.missing(8), vec![(0, 2), (4, 6)]);
        assert_eq!(set(&[(0, 8)]).missing(8), Vec::<(u64, u64)>::new());
        assert_eq!(RangeSet::default().missing(5), vec![(0, 5)]);
        assert_eq!(RangeSet::default().missing(0), Vec::<(u64, u64)>::new());
    }

    #[test]
    fn a_sidecar_with_odd_ranges_is_not_trusted() {
        assert!(RangeSet::from_pairs(&[[0, 5], [6, 10]], 10).is_some());
        assert!(RangeSet::from_pairs(&[], 10).is_some());
        assert!(RangeSet::from_pairs(&[[5, 5]], 10).is_none(), "empty");
        assert!(RangeSet::from_pairs(&[[6, 5]], 10).is_none(), "backwards");
        assert!(
            RangeSet::from_pairs(&[[0, 11]], 10).is_none(),
            "past the end"
        );
        assert!(
            RangeSet::from_pairs(&[[6, 8], [0, 3]], 10).is_none(),
            "unordered"
        );
        assert!(
            RangeSet::from_pairs(&[[0, 5], [4, 8]], 10).is_none(),
            "overlapping"
        );
        assert!(
            RangeSet::from_pairs(&[[0, 5], [5, 8]], 10).is_none(),
            "adjacent"
        );
    }

    const M: u64 = 1024 * 1024;

    fn chunks_of(ranges: &[(u64, u64)], chunk: u64) -> Vec<(u64, u64)> {
        let cursor = Cursor::new(ranges.to_vec(), chunk);
        let mut out = Vec::new();
        while let Some(chunk) = cursor.next() {
            out.push(chunk);
            assert!(out.len() < 100, "the cursor never ends");
        }
        assert_eq!(cursor.next(), None, "and stays ended");
        out
    }

    #[test]
    fn chunks_are_cut_at_the_chunk_size_marks_of_the_file() {
        let m = M;
        assert_eq!(
            chunks_of(&[(0, 3 * m)], m),
            vec![(0, m), (m, 2 * m), (2 * m, 3 * m)]
        );
        assert_eq!(chunks_of(&[(0, 10)], m), vec![(0, 10)]);
        assert_eq!(
            chunks_of(&[(m - 5, m + 5)], m),
            vec![(m - 5, m), (m, m + 5)]
        );
        assert_eq!(
            chunks_of(&[(m, 2 * m), (3 * m, 3 * m + 7)], m),
            vec![(m, 2 * m), (3 * m, 3 * m + 7)]
        );
        assert_eq!(chunks_of(&[], m), Vec::<(u64, u64)>::new());
        // 8 MiB marks: a resume that has 3 MiB done starts at 3 MiB and ends at the mark.
        let big = 8 * m;
        assert_eq!(
            chunks_of(&[(3 * m, 20 * m)], big),
            vec![(3 * m, big), (big, 2 * big), (2 * big, 20 * m)]
        );
    }

    #[test]
    fn the_chunk_count_matches_what_the_cursor_hands_out() {
        let m = M;
        for chunk in [1, 7, m, 8 * m] {
            for ranges in [
                vec![],
                vec![(0, 10)],
                vec![(0, m)],
                vec![(0, m + 1)],
                vec![(m - 5, m + 5)],
                vec![(0, 3 * m), (4 * m + 3, 6 * m)],
            ] {
                if chunk < m && ranges.iter().any(|&(a, b)| b - a > 90 * chunk) {
                    continue;
                }
                let cursor = Cursor::new(ranges.clone(), chunk);
                assert_eq!(
                    cursor.chunk_count(),
                    chunks_of(&ranges, chunk).len(),
                    "{ranges:?} at {chunk}"
                );
            }
        }
    }

    #[test]
    fn a_huge_file_costs_the_cursor_nothing_until_chunks_are_taken() {
        let total = 1_u64 << 50;
        let cursor = Cursor::new(vec![(0, total)], M);
        assert_eq!(cursor.chunk_count(), (total / M) as usize);
        assert_eq!(cursor.next(), Some((0, M)));
        assert_eq!(cursor.next(), Some((M, 2 * M)));
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_bucket_starts_empty_and_says_how_long_until_a_wanted_amount_exists() {
        let mut t = Tokens {
            units: 0,
            at: ms(0),
        };
        // 1000 B/s, want 50 B: need 50 B, which takes 50 ms.
        assert_eq!(t.take(ms(0), 1000, 50), Err(ms(50)));
        // Want 5000: need is capped at a tenth of a second's worth, 100 B: 100 ms.
        assert_eq!(t.take(ms(0), 1000, 5000), Err(ms(100)));
        // Half way there, half the wait is left.
        assert_eq!(t.take(ms(40), 1000, 50), Err(ms(10)));
        // A rate under 10 B/s still asks for one byte at a time.
        let mut slow = Tokens {
            units: 0,
            at: ms(0),
        };
        assert_eq!(slow.take(ms(0), 4, 100), Err(ms(250)));
    }

    #[test]
    fn a_bucket_grants_what_it_holds_and_never_more_than_a_second_of_rate() {
        let mut t = Tokens {
            units: 0,
            at: ms(0),
        };
        assert_eq!(t.take(ms(500), 1000, 300), Ok(300));
        // 200 B are left; asking for 1000 takes the 200 (the need is 100 B, which exists).
        assert_eq!(t.take(ms(500), 1000, 1000), Ok(200));
        assert_eq!(t.take(ms(500), 1000, 1000), Err(ms(100)));
        // A long idle spell fills one second's worth and no more.
        assert_eq!(t.take(ms(60_000), 1000, 5000), Ok(1000));
        assert_eq!(t.take(ms(60_000), 1000, 5000), Err(ms(100)));
        // The clock standing still adds nothing.
        let mut u = Tokens {
            units: 0,
            at: ms(10),
        };
        assert!(u.take(ms(10), 1000, 1).is_err());
        assert!(u.take(ms(5), 1000, 1).is_err());
        assert_eq!(u.take(ms(11), 1000, 1), Ok(1));
    }

    #[test]
    fn the_content_range_of_a_206_must_be_the_range_asked_for_in_the_promised_size() {
        let headers = |v: &str| {
            let mut h = header::HeaderMap::new();
            if let Ok(value) = header::HeaderValue::from_str(v) {
                h.insert(header::CONTENT_RANGE, value);
            }
            h
        };
        assert!(check_content_range(&header::HeaderMap::new(), 0, 10, 100).is_ok());
        assert!(check_content_range(&headers("bytes 0-9/100"), 0, 10, 100).is_ok());
        assert!(check_content_range(&headers("bytes 0-9/*"), 0, 10, 100).is_ok());
        assert!(matches!(
            check_content_range(&headers("bytes 0-9/99"), 0, 10, 100),
            Err(Error::SizeMismatch {
                expected: 100,
                actual: 99
            })
        ));
        for wrong in [
            "bytes 1-9/100",
            "bytes 0-8/100",
            "bytes 0-10/100",
            "0-9/100",
            "bytes 0-9",
            "bytes a-9/100",
        ] {
            assert!(
                matches!(
                    check_content_range(&headers(wrong), 0, 10, 100),
                    Err(Error::EasynewsRequest { .. })
                ),
                "{wrong}"
            );
        }
    }

    #[tokio::test]
    async fn recording_a_chunk_writes_the_sidecar_with_its_range() -> Result<()> {
        let dir = tempfile::tempdir().map_err(|source| Error::Io {
            path: PathBuf::new(),
            source,
        })?;
        let part = dir.path().join("a.part");
        let state = dir.path().join("a.part.state");
        let file = std::fs::File::create(&part).map_err(|source| Error::Io {
            path: part.clone(),
            source,
        })?;
        let mut done = RangeSet::default();
        done.insert(0, 7);
        record(
            unlocked().await,
            Arc::new(file),
            &part,
            &state,
            9,
            "h",
            done,
        )
        .await?;
        let text = std::fs::read_to_string(&state).map_err(|source| Error::Io {
            path: state.clone(),
            source,
        })?;
        assert_eq!(text, r#"{"total":9,"hash":"h","done":[[0,7]]}"#);
        Ok(())
    }

    #[test]
    fn the_sidecar_sits_beside_the_part_and_holds_no_url() -> std::io::Result<()> {
        assert_eq!(
            state_path_of(Path::new("/d/A (2024).mkv.part")),
            PathBuf::from("/d/A (2024).mkv.part.state")
        );
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.part.state");
        let mut done = RangeSet::default();
        done.insert(0, 5);
        assert!(save_state(&path, 9, "h", &done).is_ok());
        assert_eq!(
            std::fs::read_to_string(&path)?,
            r#"{"total":9,"hash":"h","done":[[0,5]]}"#
        );
        // No temporary file is left behind.
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[tokio::test(flavor = "current_thread")]
    async fn off_thread_work_lets_the_runtime_keep_ticking() {
        let ticks = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let ticker = {
            let ticks = ticks.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    ticks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            })
        };
        // Let the ticker start its first sleep before the blocking work begins.
        tokio::task::yield_now().await;
        let out = blocking(Path::new("/x"), || {
            std::thread::sleep(Duration::from_millis(300));
            Ok(7)
        })
        .await;
        ticker.abort();
        assert!(matches!(out, Ok(7)));
        let n = ticks.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            n >= 10,
            "the runtime ticked {n} times while the closure blocked"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn off_thread_work_names_the_path_of_an_io_error() {
        let out: Result<()> = blocking(Path::new("/some/a.part"), || {
            Err(std::io::Error::other("disk gone"))
        })
        .await;
        match out {
            Err(Error::Io { path, source }) => {
                assert_eq!(path, PathBuf::from("/some/a.part"));
                assert_eq!(source.to_string(), "disk gone");
            }
            other => panic!("expected Error::Io, got {other:?}"),
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn off_thread_work_that_panics_is_an_error_not_a_panic() {
        let out: Result<()> = blocking(Path::new("/some/a.part"), || panic!("boom")).await;
        assert!(out.is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn off_thread_record_lists_exactly_the_snapshot_it_was_given() -> Result<()> {
        let dir = tempfile::tempdir().map_err(|source| Error::Io {
            path: PathBuf::new(),
            source,
        })?;
        let part = dir.path().join("a.part");
        let state = dir.path().join("a.part.state");
        let file = std::fs::File::create(&part).map_err(|source| Error::Io {
            path: part.clone(),
            source,
        })?;
        let mut done = RangeSet::default();
        done.insert(0, 3);
        done.insert(5, 8);
        let snapshot = done.clone();
        // Later growth of the live set is not in what was recorded.
        done.insert(3, 5);
        record(
            unlocked().await,
            Arc::new(file),
            &part,
            &state,
            9,
            "h",
            snapshot,
        )
        .await?;
        let text = std::fs::read_to_string(&state).map_err(|source| Error::Io {
            path: state.clone(),
            source,
        })?;
        assert_eq!(text, r#"{"total":9,"hash":"h","done":[[0,3],[5,8]]}"#);
        Ok(())
    }

    async fn unlocked() -> tokio::sync::OwnedMutexGuard<()> {
        Arc::new(tokio::sync::Mutex::new(())).lock_owned().await
    }

    #[tokio::test(flavor = "current_thread")]
    async fn off_thread_work_dropped_midway_still_holds_the_lock_until_it_ends() {
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let work = {
            let ended = ended.clone();
            run_holding(
                lock.clone().lock_owned().await,
                Path::new("/x"),
                move || {
                    std::thread::sleep(Duration::from_millis(200));
                    ended.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                },
            )
        };
        // Cancelled while the closure is sleeping, as a select! on cancel would.
        tokio::select! {
            _ = work => panic!("the work cannot be done yet"),
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        assert!(!ended.load(std::sync::atomic::Ordering::SeqCst));
        let _next = lock.lock().await;
        assert!(
            ended.load(std::sync::atomic::Ordering::SeqCst),
            "the lock was free before the dropped work finished"
        );
    }
}
