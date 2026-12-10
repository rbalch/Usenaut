//! Downloads: the [`Transport`] trait and its single-stream HTTPS implementation.

mod single;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use crate::error::Result;
use crate::secrets::{EasynewsCredentials, Secret};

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

/// Bytes moved so far, the total expected, and the current rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressEvent {
    pub bytes_done: u64,
    pub total: u64,
    pub bytes_per_sec: f64,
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
}

impl fmt::Debug for FetchRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchRequest")
            .field("url", &"[redacted]")
            .field("credentials", &"[redacted]")
            .field("expected_size", &self.expected_size)
            .field("dest_dir", &self.dest_dir)
            .field("file_name", &self.file_name)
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
