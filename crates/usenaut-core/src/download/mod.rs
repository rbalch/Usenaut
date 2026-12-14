//! Downloads: the [`Transport`] trait and its single-stream HTTPS implementation.

mod segmented;
mod single;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use tokio::sync::Notify;

use crate::error::Result;
use crate::secrets::{EasynewsCredentials, Secret};

pub use segmented::{DOWNLOAD_CHUNK_BYTES, SegmentOptions, SegmentedTransport};
pub use single::SingleStream;

/// `file` for `n == 1`, else `file` with ` (n)` before its extension: `A.mkv` is `A (2).mkv`.
pub(crate) fn numbered(file: &str, n: u32) -> String {
    if n <= 1 {
        return file.to_owned();
    }
    match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{file} ({n})"),
    }
}

/// Asks a running fetch to stop and keep what it has. Clones share one state.
#[derive(Clone, Default)]
pub struct CancelHandle {
    inner: Arc<CancelState>,
}

#[derive(Default)]
struct CancelState {
    cancelled: AtomicBool,
    /// How many fetches are running, so a signal handler knows its cancel will be heard.
    /// A count, so one fetch finishing does not disarm another still running.
    armed: AtomicUsize,
    wake: Notify,
}

/// Keeps a [`CancelHandle`] armed until it is dropped; the handle stays armed while any
/// guard lives.
pub struct Armed {
    handle: CancelHandle,
}

impl Drop for Armed {
    fn drop(&mut self) {
        self.handle.inner.armed.fetch_sub(1, Ordering::SeqCst);
    }
}

impl CancelHandle {
    pub fn new() -> CancelHandle {
        CancelHandle::default()
    }

    /// Ask every holder of this handle to stop. Idempotent.
    pub fn cancel(&self) {
        self.inner.cancelled.store(true, Ordering::SeqCst);
        self.inner.wake.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// Resolves once [`CancelHandle::cancel`] has been called.
    pub async fn cancelled(&self) {
        loop {
            // Created before the flag is read, so a cancel in between still wakes it.
            let woken = self.inner.wake.notified();
            if self.is_cancelled() {
                return;
            }
            woken.await;
        }
    }

    /// Mark a fetch as running until the returned guard is dropped; the segmented transport
    /// does this for the length of each fetch. A Ctrl-C handler cancels the handle only while
    /// it is armed, which is while any guard lives; at any other time Ctrl-C ends the process.
    pub fn armed(&self) -> Armed {
        self.inner.armed.fetch_add(1, Ordering::SeqCst);
        Armed {
            handle: self.clone(),
        }
    }

    pub fn is_armed(&self) -> bool {
        self.inner.armed.load(Ordering::SeqCst) > 0
    }
}

/// One file in flight: what to call it on screen, and how far it has got.
#[derive(Debug, Clone, PartialEq)]
pub struct FileProgress {
    /// A display name, never a URL or a path. It is a release's file name, so untrusted.
    pub name: String,
    pub bytes_done: u64,
    pub total: u64,
}

/// Bytes moved so far, the total expected, the current rate, and the files in flight.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressEvent {
    pub bytes_done: u64,
    pub total: u64,
    pub bytes_per_sec: f64,
    pub files: Vec<FileProgress>,
}

/// Where progress events go. Called from the transport's task, so it must be cheap.
pub type ProgressSink = Arc<dyn Fn(ProgressEvent) + Send + Sync>;

/// One file to fetch. The URL is a bearer secret, so `Debug` never prints it.
pub struct FetchRequest {
    pub url: Secret,
    pub credentials: EasynewsCredentials,
    pub expected_size: u64,
    pub dest_dir: PathBuf,
    pub file_name: String,
    /// The row hash, which a resumed download is matched against. Not a secret.
    pub hash: String,
}

impl fmt::Debug for FetchRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchRequest")
            .field("url", &"[redacted]")
            .field("credentials", &"[redacted]")
            .field("expected_size", &self.expected_size)
            .field("dest_dir", &self.dest_dir)
            .field("file_name", &self.file_name)
            .field("hash", &self.hash)
            .finish()
    }
}

/// A finished download.
#[derive(Debug, Clone, PartialEq)]
pub struct FetchedFile {
    pub path: PathBuf,
    pub bytes: u64,
}

/// Anything that can fetch one file. Tests substitute fakes.
#[async_trait::async_trait]
pub trait Transport: Send + Sync {
    async fn fetch(&self, req: FetchRequest, progress: ProgressSink) -> Result<FetchedFile>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_is_armed_exactly_while_its_guard_lives_and_clones_agree() {
        let handle = CancelHandle::new();
        let clone = handle.clone();
        assert!(!handle.is_armed());
        let guard = handle.armed();
        assert!(handle.is_armed() && clone.is_armed());
        drop(guard);
        assert!(!handle.is_armed() && !clone.is_armed());
    }

    #[test]
    fn arming_and_cancelling_are_independent() {
        let handle = CancelHandle::new();
        let _guard = handle.armed();
        assert!(!handle.is_cancelled());
        handle.cancel();
        assert!(handle.is_cancelled() && handle.is_armed());
    }
}
