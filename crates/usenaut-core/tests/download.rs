//! Acceptance tests for G-05, the segmented transport: `SegmentedTransport` against wiremock
//! standing in for the first hop (302) and the farm (`Range`, 200 or 416). The farm URL is a
//! bearer secret, so these tests also watch what could carry its sig to disk or to an error.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use usenaut_core::download::{
    CancelHandle, FetchRequest, ProgressEvent, ProgressSink, SegmentOptions, SegmentedTransport,
    Transport,
};
use usenaut_core::easynews::Clock;
use usenaut_core::error::Error as CoreError;
use usenaut_core::secrets::{EasynewsCredentials, Secret};
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;

const MIB: u64 = 1024 * 1024;
const SIG: &str = "SIGSENTINEL-first-hop";
const FARM_SIG: &str = "SIGSENTINEL-farm";
const BASIC: &str = "Basic dHJ5aXQ6cHctU0VDUkVU";
const HASH: &str = "rowhash-0123";
const NAME: &str = "Movie (2024).mkv";

fn body(n: u64) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

/// What the farm does with a request that carries `Range`.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Ranged,
    IgnoresRange,
    Answers416,
    /// A 500 for every range starting at or after this byte.
    FailsFrom(u64),
    /// Ten bytes more than the range asked for, under the right `Content-Range`.
    Overlong,
    /// One byte fewer than the range asked for, under the right `Content-Range`.
    Short,
    /// Honours `Range` for this many requests, then answers every ranged one with a 200.
    IgnoresAfter(usize),
}

type Delay = Arc<dyn Fn(u64) -> Duration + Send + Sync>;

fn no_delay() -> Delay {
    Arc::new(|_| Duration::ZERO)
}

/// When the farm refuses with a 403, counting its requests from 1.
#[derive(Clone, Copy)]
enum Refusal {
    /// Only the Nth request.
    Once(usize),
    /// The Nth request and every one after.
    From(usize),
}

struct Farm {
    data: Arc<Vec<u8>>,
    mode: Mode,
    delay: Delay,
    arrivals: Arc<Mutex<Vec<Instant>>>,
    status: Option<u16>,
    refusal: Option<Refusal>,
    seen: AtomicUsize,
    /// Serves behind Basic auth (a first hop that holds the bytes itself) rather than
    /// refusing it (a farm).
    wants_auth: bool,
}

fn parse_range(h: &str) -> Option<(u64, u64)> {
    let (a, b) = h.strip_prefix("bytes=")?.split_once('-')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn range_of(r: &Request) -> Option<(u64, u64)> {
    r.headers
        .get("range")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_range)
}

impl Respond for Farm {
    fn respond(&self, r: &Request) -> ResponseTemplate {
        if r.headers.contains_key("authorization") != self.wants_auth {
            return ResponseTemplate::new(401);
        }
        if let Some(status) = self.status {
            return ResponseTemplate::new(status);
        }
        let nth = self.seen.fetch_add(1, Ordering::SeqCst) + 1;
        match self.refusal {
            Some(Refusal::Once(n)) if nth == n => return ResponseTemplate::new(403),
            Some(Refusal::From(n)) if nth >= n => return ResponseTemplate::new(403),
            _ => {}
        }
        if let Ok(mut a) = self.arrivals.lock() {
            a.push(Instant::now());
        }
        let total = self.data.len() as u64;
        let whole = || ResponseTemplate::new(200).set_body_bytes(self.data.as_ref().clone());
        match (range_of(r), self.mode) {
            (None, _) | (Some(_), Mode::IgnoresRange) => whole(),
            (Some(_), Mode::IgnoresAfter(n)) if nth > n => whole(),
            (Some(_), Mode::Answers416) => ResponseTemplate::new(416),
            (Some((a, _)), Mode::FailsFrom(from)) if a >= from => ResponseTemplate::new(500),
            (Some((a, b)), Mode::Overlong | Mode::Short) => {
                let b = b.min(total - 1);
                let mut bytes = self.data[a as usize..=b as usize].to_vec();
                if self.mode == Mode::Short {
                    bytes.pop();
                } else {
                    bytes.extend([0; 10]);
                }
                ResponseTemplate::new(206)
                    .insert_header("Content-Range", format!("bytes {a}-{b}/{total}").as_str())
                    .set_body_bytes(bytes)
            }
            (Some((a, _)), Mode::Ranged | Mode::FailsFrom(_) | Mode::IgnoresAfter(_))
                if a >= total =>
            {
                ResponseTemplate::new(416)
            }
            (Some((a, b)), Mode::Ranged | Mode::FailsFrom(_) | Mode::IgnoresAfter(_)) => {
                let b = b.min(total - 1);
                ResponseTemplate::new(206)
                    .insert_header("Content-Range", format!("bytes {a}-{b}/{total}").as_str())
                    .set_body_bytes(self.data[a as usize..=b as usize].to_vec())
                    .set_delay((self.delay)(a))
            }
        }
    }
}

struct Rig {
    server: MockServer,
    arrivals: Arc<Mutex<Vec<Instant>>>,
    total: u64,
}

async fn rig_with(data: Vec<u8>, mode: Mode, delay: Delay, status: Option<u16>) -> Rig {
    rig_full(data, mode, delay, status, None, false).await
}

/// A farm that refuses with 403 per `refusal`, behind a first hop that redirects to it.
async fn rig_refusing(total: u64, refusal: Refusal) -> Rig {
    rig_full(
        body(total),
        Mode::Ranged,
        no_delay(),
        None,
        Some(refusal),
        false,
    )
    .await
}

/// A first hop that serves the bytes itself, with no redirect; `/farm/` is never used.
async fn rig_direct(total: u64) -> Rig {
    rig_full(body(total), Mode::Ranged, no_delay(), None, None, true).await
}

async fn rig_full(
    data: Vec<u8>,
    mode: Mode,
    delay: Delay,
    status: Option<u16>,
    refusal: Option<Refusal>,
    direct: bool,
) -> Rig {
    let server = MockServer::start().await;
    let farm_base = server.uri();
    if !direct {
        Mock::given(method("GET"))
            .and(path_regex("^/dl/"))
            .respond_with(move |r: &Request| {
                if !r.headers.contains_key("authorization") {
                    return ResponseTemplate::new(401);
                }
                ResponseTemplate::new(302).insert_header(
                    "Location",
                    format!("{farm_base}/farm/f.mkv?sig={FARM_SIG}").as_str(),
                )
            })
            .mount(&server)
            .await;
    }
    let arrivals: Arc<Mutex<Vec<Instant>>> = Arc::default();
    let total = data.len() as u64;
    let farm = Farm {
        data: Arc::new(data),
        mode,
        delay,
        arrivals: arrivals.clone(),
        status,
        refusal,
        seen: AtomicUsize::new(0),
        wants_auth: direct,
    };
    let at = if direct {
        path_regex("^/dl/")
    } else {
        path_regex("^/farm/f.mkv$")
    };
    Mock::given(method("GET"))
        .and(at)
        .respond_with(farm)
        .mount(&server)
        .await;
    Rig {
        server,
        arrivals,
        total,
    }
}

async fn rig(total: u64, mode: Mode) -> Rig {
    rig_with(body(total), mode, no_delay(), None).await
}

impl Rig {
    fn request(&self, dest: &Path) -> FetchRequest {
        self.request_sized(dest, self.total)
    }

    fn request_sized(&self, dest: &Path, expected: u64) -> FetchRequest {
        FetchRequest {
            url: Secret::new(format!("{}/dl/f.mkv?sig={SIG}", self.server.uri())),
            credentials: EasynewsCredentials {
                username: "tryit".to_owned(),
                password: Secret::new("pw-SECRET"),
            },
            expected_size: expected,
            dest_dir: dest.to_path_buf(),
            file_name: NAME.to_owned(),
            hash: HASH.to_owned(),
        }
    }

    async fn seen(&self) -> Result<Vec<Request>, Box<dyn Error>> {
        Ok(self
            .server
            .received_requests()
            .await
            .ok_or("not recording")?)
    }

    /// The `Range` requests the farm received, as inclusive `(start, end)`.
    async fn farm_ranges(&self) -> Result<Vec<(u64, u64)>, Box<dyn Error>> {
        Ok(self
            .seen()
            .await?
            .iter()
            .filter(|r| r.url.path().starts_with("/farm/"))
            .filter_map(range_of)
            .collect())
    }

    /// How many requests reached paths under `prefix` (`/dl/` the first hop, `/farm/` the farm).
    async fn hits(&self, prefix: &str) -> Result<usize, Box<dyn Error>> {
        Ok(self
            .seen()
            .await?
            .iter()
            .filter(|r| r.url.path().starts_with(prefix))
            .count())
    }

    /// Bytes the ranged farm requests asked for, clipped to the file.
    async fn ranged_bytes(&self) -> Result<u64, Box<dyn Error>> {
        Ok(self
            .farm_ranges()
            .await?
            .iter()
            .filter(|(a, _)| *a < self.total)
            .map(|&(a, b)| b.min(self.total - 1) - a + 1)
            .sum())
    }
}

struct RealClock(Instant);

impl RealClock {
    fn arc() -> Arc<dyn Clock> {
        Arc::new(RealClock(Instant::now()))
    }
}

#[async_trait]
impl Clock for RealClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
    async fn sleep(&self, d: Duration) {
        tokio::time::sleep(d).await;
    }
}

fn options(segments: u32) -> SegmentOptions {
    SegmentOptions {
        segments,
        chunk_bytes: MIB,
        bytes_per_sec: None,
        cancel: CancelHandle::new(),
    }
}

fn transport(segments: u32) -> Result<SegmentedTransport, Box<dyn Error>> {
    Ok(SegmentedTransport::new(
        options(segments),
        RealClock::arc(),
    )?)
}

fn noop() -> ProgressSink {
    Arc::new(|_| {})
}

fn recording() -> (ProgressSink, Arc<Mutex<Vec<ProgressEvent>>>) {
    let events: Arc<Mutex<Vec<ProgressEvent>>> = Arc::default();
    let sink: ProgressSink = {
        let events = events.clone();
        Arc::new(move |e| {
            if let Ok(mut v) = events.lock() {
                v.push(e);
            }
        })
    };
    (sink, events)
}

fn names(dir: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir)? {
        v.push(e?.file_name().to_string_lossy().into_owned());
    }
    v.sort();
    Ok(v)
}

fn part_of(dir: &Path) -> PathBuf {
    dir.join(format!("{NAME}.part"))
}

fn state_of(dir: &Path) -> PathBuf {
    dir.join(format!("{NAME}.part.state"))
}

/// The `done` ranges of a sidecar, if it parses.
fn done_ranges(state: &Path) -> Option<Vec<(u64, u64)>> {
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(state).ok()?).ok()?;
    json["done"]
        .as_array()?
        .iter()
        .map(|r| Some((r[0].as_u64()?, r[1].as_u64()?)))
        .collect()
}

fn write_state(dir: &Path, total: u64, hash: &str, done: &[(u64, u64)]) -> TestResult {
    let done: Vec<[u64; 2]> = done.iter().map(|(a, b)| [*a, *b]).collect();
    std::fs::write(
        state_of(dir),
        serde_json::json!({"total": total, "hash": hash, "done": done}).to_string(),
    )?;
    Ok(())
}

#[tokio::test]
async fn ten_mib_lands_identical_with_four_in_flight_at_most_and_each_range_once() -> TestResult {
    let delay: Delay = Arc::new(|_| Duration::from_millis(200));
    let rig = rig_with(body(10 * MIB), Mode::Ranged, delay, None).await;
    let tmp = tempfile::tempdir()?;
    let dest = tmp.path().join("m");
    let fetched = transport(4)?.fetch(rig.request(&dest), noop()).await?;

    assert_eq!(fetched.path, dest.join(NAME));
    assert_eq!(fetched.bytes, 10 * MIB);
    assert_eq!(std::fs::read(&fetched.path)?, body(10 * MIB));
    // A finished download leaves neither the `.part` nor its sidecar.
    assert_eq!(names(&dest)?, vec![NAME.to_owned()]);

    let mut ranges = rig.farm_ranges().await?;
    ranges.sort_unstable();
    let expected: Vec<(u64, u64)> = (0..10).map(|i| (i * MIB, (i + 1) * MIB - 1)).collect();
    assert_eq!(
        ranges, expected,
        "every 1 MiB chunk once, each its own request"
    );

    // Each answer takes 200 ms, so a worker's next request comes after that: no 150 ms window
    // may hold more than four arrivals, and four workers did overlap.
    let arrivals = rig.arrivals.lock().map(|a| a.clone()).unwrap_or_default();
    let in_window = |from: Instant| {
        arrivals
            .iter()
            .filter(|t| **t >= from && **t < from + Duration::from_millis(150))
            .count()
    };
    let busiest = arrivals.iter().map(|t| in_window(*t)).max().unwrap_or(0);
    assert_eq!(busiest, 4, "four segments run at once, never five");

    // Basic auth on the first hop only, Range on every hop.
    for r in rig.seen().await? {
        let farm = r.url.path().starts_with("/farm/");
        let auth = r.headers.get("authorization").and_then(|v| v.to_str().ok());
        assert_eq!(
            auth,
            if farm { None } else { Some(BASIC) },
            "{}",
            r.url.path()
        );
        assert!(range_of(&r).is_some(), "Range on {}", r.url.path());
    }
    Ok(())
}

#[tokio::test]
async fn progress_ends_at_the_total_and_starts_at_zero_on_a_fresh_download() -> TestResult {
    let rig = rig(3 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    let (sink, events) = recording();
    transport(2)?.fetch(rig.request(tmp.path()), sink).await?;
    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    assert_eq!(got.first().map(|e| e.bytes_done), Some(0));
    assert_eq!(
        got.last().map(|e| (e.bytes_done, e.total)),
        Some((3 * MIB, 3 * MIB))
    );
    assert!(
        got.iter()
            .all(|e| e.total == 3 * MIB && e.bytes_per_sec >= 0.0)
    );
    Ok(())
}

#[tokio::test]
async fn a_single_file_fetch_reports_one_file_that_sums_to_the_event() -> TestResult {
    let rig = rig(3 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    let (sink, events) = recording();
    transport(2)?.fetch(rig.request(tmp.path()), sink).await?;
    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    assert!(!got.is_empty());
    for e in &got {
        assert_eq!(e.files.len(), 1, "{e:?}");
        assert_eq!(e.files[0].bytes_done, e.bytes_done, "{e:?}");
        assert_eq!(e.files[0].total, e.total, "{e:?}");
        assert_eq!(e.files[0].name, NAME, "{e:?}");
    }
    Ok(())
}

/// Start a fetch of 8 MiB whose chunks from 3 MiB on are held for 30 s, and cancel it once
/// the first three are on disk. Returns the error and the destination directory.
async fn interrupted_run(tmp: &Path) -> Result<(CoreError, PathBuf), Box<dyn Error>> {
    let delay: Delay = Arc::new(|start| {
        if start >= 3 * MIB {
            Duration::from_secs(30)
        } else {
            Duration::ZERO
        }
    });
    let rig = rig_with(body(8 * MIB), Mode::Ranged, delay, None).await;
    let dest = tmp.join("m");
    let cancel = CancelHandle::new();
    let t = SegmentedTransport::new(
        SegmentOptions {
            segments: 4,
            chunk_bytes: MIB,
            bytes_per_sec: None,
            cancel: cancel.clone(),
        },
        RealClock::arc(),
    )?;
    let req = rig.request(&dest);
    let task = tokio::spawn(async move { t.fetch(req, noop()).await });

    let state = state_of(&dest);
    let began = Instant::now();
    while done_ranges(&state).is_none_or(|d| d.iter().map(|(a, b)| b - a).sum::<u64>() < 3 * MIB) {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "chunks never landed"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(10), task).await??;
    Ok((result.err().ok_or("a cancelled fetch must fail")?, dest))
}

#[tokio::test]
async fn a_cancelled_fetch_keeps_its_part_and_state_and_a_rerun_fetches_only_the_rest() -> TestResult
{
    let tmp = tempfile::tempdir()?;
    let (err, dest) = interrupted_run(tmp.path()).await?;
    match &err {
        CoreError::Interrupted { bytes_done, total } => {
            assert_eq!((*bytes_done, *total), (3 * MIB, 8 * MIB));
        }
        other => return Err(format!("expected Interrupted, got {other:?}").into()),
    }
    assert_eq!(err.to_string(), "interrupted");
    assert_eq!(
        names(&dest)?,
        vec![format!("{NAME}.part"), format!("{NAME}.part.state")]
    );
    assert_eq!(done_ranges(&state_of(&dest)), Some(vec![(0, 3 * MIB)]));
    let state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(state_of(&dest))?)?;
    assert_eq!(
        (state["total"].as_u64(), state["hash"].as_str()),
        (Some(8 * MIB), Some(HASH))
    );

    // Run the same download again, against a server that now answers at once.
    let rig = rig(8 * MIB, Mode::Ranged).await;
    let (sink, events) = recording();
    let fetched = transport(4)?.fetch(rig.request(&dest), sink).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(8 * MIB));
    let mut starts: Vec<u64> = rig.farm_ranges().await?.iter().map(|r| r.0).collect();
    starts.sort_unstable();
    assert_eq!(starts, (3..8).map(|i| i * MIB).collect::<Vec<_>>());
    assert_eq!(rig.ranged_bytes().await?, 5 * MIB);
    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    let first = got.first().ok_or("no progress")?;
    assert!(
        0 < first.bytes_done && first.bytes_done < first.total,
        "{first:?}"
    );
    assert_eq!(first.bytes_done, 3 * MIB);
    assert_eq!(
        names(&dest)?,
        vec![NAME.to_owned()],
        "the sidecar goes with the .part"
    );
    Ok(())
}

#[tokio::test]
async fn neither_the_sidecar_nor_an_error_text_nor_a_file_name_carries_a_sig() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let (err, dest) = interrupted_run(tmp.path()).await?;
    let state = std::fs::read_to_string(state_of(&dest))?;
    let texts = [
        state,
        format!("{err}"),
        format!("{err:?}"),
        names(&dest)?.join("\n"),
    ];
    for text in texts {
        for needle in [SIG, FARM_SIG, "sig=", "http", "pw-SECRET"] {
            assert!(!text.contains(needle), "{needle} leaked into {text:?}");
        }
    }

    // A farm that fails outright names no URL either.
    let rig = rig_with(body(MIB), Mode::Ranged, no_delay(), Some(500)).await;
    let other = tmp.path().join("other");
    let err = transport(2)?
        .fetch(rig.request(&other), noop())
        .await
        .err()
        .ok_or("a 500 must fail")?;
    let text = format!("{err} {err:?}");
    assert!(
        !text.contains(SIG) && !text.contains(FARM_SIG) && !text.contains("sig="),
        "{text}"
    );
    Ok(())
}

#[tokio::test]
async fn a_failure_keeps_what_was_fetched_and_leaves_nothing_when_nothing_was() -> TestResult {
    // One segment, so the first chunk is on disk before the second one fails.
    let first = rig(3 * MIB, Mode::FailsFrom(MIB)).await;
    let tmp = tempfile::tempdir()?;
    let err = transport(1)?
        .fetch(first.request(tmp.path()), noop())
        .await
        .err()
        .ok_or("the second chunk fails")?;
    assert!(
        matches!(err, CoreError::EasynewsHttp { status: 500 }),
        "{err:?}"
    );
    assert_eq!(
        names(tmp.path())?,
        vec![format!("{NAME}.part"), format!("{NAME}.part.state")]
    );
    assert_eq!(done_ranges(&state_of(tmp.path())), Some(vec![(0, MIB)]));

    // Nothing fetched: no full-size file of zeros is left behind.
    let second = rig(3 * MIB, Mode::FailsFrom(0)).await;
    let tmp = tempfile::tempdir()?;
    assert!(
        transport(2)?
            .fetch(second.request(tmp.path()), noop())
            .await
            .is_err()
    );
    assert_eq!(names(tmp.path())?, Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn a_range_answered_with_too_many_or_too_few_bytes_is_a_size_mismatch() -> TestResult {
    // Whichever of the two chunks fails first, `actual` is where its bytes ended.
    for (mode, name, ends) in [
        (Mode::Overlong, "overlong", [MIB + 10, 2 * MIB + 10]),
        (Mode::Short, "short", [MIB - 1, 2 * MIB - 1]),
    ] {
        let rig = rig(2 * MIB, mode).await;
        let tmp = tempfile::tempdir()?;
        let err = transport(2)?
            .fetch(rig.request(tmp.path()), noop())
            .await
            .err()
            .ok_or_else(|| format!("{name}: must fail"))?;
        assert!(
            matches!(err, CoreError::SizeMismatch { expected, actual }
                if expected == 2 * MIB && ends.contains(&actual)),
            "{name}: {err:?}"
        );
        assert!(!tmp.path().join(NAME).exists(), "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn a_refusal_on_either_hop_is_auth_or_stale_sig() -> TestResult {
    for status in [401, 403] {
        let rig = rig_with(body(MIB), Mode::Ranged, no_delay(), Some(status)).await;
        let tmp = tempfile::tempdir()?;
        let err = transport(2)?
            .fetch(rig.request(tmp.path()), noop())
            .await
            .err()
            .ok_or("a refusal must fail")?;
        assert!(
            matches!(err, CoreError::AuthOrStaleSig),
            "{status}: {err:?}"
        );
    }
    Ok(())
}

/// A `.part` of `total` bytes of `fill`, with its first `good` bytes right.
fn seed_part(dir: &Path, total: u64, good: u64, fill: u8) -> TestResult {
    std::fs::create_dir_all(dir)?;
    let mut bytes = vec![fill; total as usize];
    bytes[..good as usize].copy_from_slice(&body(good));
    std::fs::write(part_of(dir), bytes)?;
    Ok(())
}

#[tokio::test]
async fn a_part_longer_than_the_file_is_not_resumed_even_with_a_matching_sidecar() -> TestResult {
    let total = 3 * MIB;
    let rig = rig(total, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    seed_part(tmp.path(), total + 7, MIB, 0xEE)?;
    write_state(tmp.path(), total, HASH, &[(0, MIB)])?;
    let fetched = transport(4)?.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(total));
    assert_eq!(rig.ranged_bytes().await?, total, "everything refetched");
    Ok(())
}

#[tokio::test]
async fn a_state_that_matches_resumes_and_fetches_only_the_missing_ranges() -> TestResult {
    let rig = rig(4 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    seed_part(tmp.path(), 4 * MIB, 2 * MIB, 0xEE)?;
    write_state(tmp.path(), 4 * MIB, HASH, &[(0, 2 * MIB)])?;
    let (sink, events) = recording();
    let fetched = transport(4)?.fetch(rig.request(tmp.path()), sink).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(4 * MIB));
    let mut starts: Vec<u64> = rig.farm_ranges().await?.iter().map(|r| r.0).collect();
    starts.sort_unstable();
    assert_eq!(starts, vec![2 * MIB, 3 * MIB]);
    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    assert_eq!(got.first().map(|e| e.bytes_done), Some(2 * MIB));
    Ok(())
}

#[tokio::test]
async fn starting_over_empties_a_longer_part_and_writes_the_sidecar_at_once() -> TestResult {
    // A leftover `.part` longer than the file, with no sidecar: emptied, not appended to.
    let rig = rig(2 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    seed_part(tmp.path(), 2 * MIB + 100, 0, 0xEE)?;
    let fetched = transport(2)?.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(2 * MIB));

    // With every chunk held back, the sidecar is there before the first byte, with nothing done.
    let held: Delay = Arc::new(|_| Duration::from_secs(30));
    let rig = rig_with(body(2 * MIB), Mode::Ranged, held, None).await;
    let tmp = tempfile::tempdir()?;
    let cancel = CancelHandle::new();
    let t = SegmentedTransport::new(
        SegmentOptions {
            segments: 2,
            chunk_bytes: MIB,
            bytes_per_sec: None,
            cancel: cancel.clone(),
        },
        RealClock::arc(),
    )?;
    let req = rig.request(tmp.path());
    let task = tokio::spawn(async move { t.fetch(req, noop()).await });
    let state = state_of(tmp.path());
    let began = Instant::now();
    while done_ranges(&state).is_none() {
        assert!(began.elapsed() < Duration::from_secs(5), "no sidecar");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(done_ranges(&state), Some(Vec::new()));
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(10), task).await??;
    assert!(matches!(
        result,
        Err(CoreError::Interrupted {
            bytes_done: 0,
            total
        }) if total == 2 * MIB
    ));
    Ok(())
}

#[tokio::test]
async fn a_state_that_disagrees_or_is_alone_or_has_no_part_starts_over() -> TestResult {
    enum Seed {
        TotalDiffers,
        HashDiffers,
        PartWithoutState,
        StateWithoutPart,
    }
    for (name, seed) in [
        ("total differs", Seed::TotalDiffers),
        ("hash differs", Seed::HashDiffers),
        ("part without a state", Seed::PartWithoutState),
        ("state without a part", Seed::StateWithoutPart),
    ] {
        let total = 3 * MIB;
        let rig = rig(total, Mode::Ranged).await;
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        match seed {
            Seed::TotalDiffers => {
                seed_part(dir, total, total, 0xEE)?;
                write_state(dir, total + 1, HASH, &[(0, total)])?;
            }
            Seed::HashDiffers => {
                seed_part(dir, total, total, 0xEE)?;
                write_state(dir, total, "another-row", &[(0, total)])?;
            }
            Seed::PartWithoutState => seed_part(dir, total, 0, 0xEE)?,
            Seed::StateWithoutPart => write_state(dir, total, HASH, &[(0, total)])?,
        }
        let fetched = transport(4)?.fetch(rig.request(dir), noop()).await?;
        assert_eq!(std::fs::read(&fetched.path)?, body(total), "{name}");
        assert_eq!(
            rig.ranged_bytes().await?,
            total,
            "{name}: everything refetched"
        );
        assert_eq!(names(dir)?, vec![NAME.to_owned()], "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn a_server_that_ignores_range_still_completes_through_one_stream() -> TestResult {
    let rig = rig(3 * MIB, Mode::IgnoresRange).await;
    let tmp = tempfile::tempdir()?;
    // A resumable-looking leftover is discarded by the fallback, not trusted.
    seed_part(tmp.path(), 3 * MIB, MIB, 0xEE)?;
    write_state(tmp.path(), 3 * MIB, HASH, &[(0, MIB)])?;
    let fetched = transport(4)?.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(3 * MIB));
    assert_eq!(names(tmp.path())?, vec![NAME.to_owned()]);
    let seen = rig.seen().await?;
    let last_farm = seen
        .iter()
        .rfind(|r| r.url.path().starts_with("/farm/"))
        .ok_or("no farm request")?;
    assert!(
        range_of(last_farm).is_none(),
        "the fallback is one plain stream"
    );
    Ok(())
}

#[tokio::test]
async fn a_416_still_completes_through_one_stream() -> TestResult {
    let rig = rig(3 * MIB, Mode::Answers416).await;
    let tmp = tempfile::tempdir()?;
    let fetched = transport(4)?.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(3 * MIB));
    assert_eq!(names(tmp.path())?, vec![NAME.to_owned()]);
    Ok(())
}

#[tokio::test]
async fn a_body_shorter_than_the_row_promised_is_a_size_mismatch() -> TestResult {
    // The row says 3 MiB; the farm holds 2, and says so in its `Content-Range`.
    let rig = rig(2 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    let err = transport(4)?
        .fetch(rig.request_sized(tmp.path(), 3 * MIB), noop())
        .await
        .err()
        .ok_or("a short body must fail")?;
    assert!(
        matches!(err, CoreError::SizeMismatch { expected, actual } if expected == 3 * MIB && actual == 2 * MIB),
        "{err:?}"
    );
    assert!(!tmp.path().join(NAME).exists());
    Ok(())
}

/// A clock whose `sleep` moves `now` to the earliest sleeper's deadline and wakes it.
struct SimClock {
    sim: Arc<Mutex<Sim>>,
}

#[derive(Default)]
struct Sim {
    now: Duration,
    sleepers: Vec<(Duration, tokio::sync::oneshot::Sender<()>)>,
}

impl SimClock {
    /// The clock, and the task that advances it whenever somebody sleeps.
    fn start() -> (Arc<SimClock>, tokio::task::JoinHandle<()>) {
        let sim: Arc<Mutex<Sim>> = Arc::default();
        let driver = {
            let sim = sim.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    let Ok(mut s) = sim.lock() else { return };
                    let earliest = s
                        .sleepers
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, (deadline, _))| *deadline)
                        .map(|(i, _)| i);
                    if let Some(i) = earliest {
                        let (deadline, wake) = s.sleepers.swap_remove(i);
                        s.now = s.now.max(deadline);
                        // Ignored on purpose: a sleeper that gave up needs no wake.
                        let _ = wake.send(());
                    }
                }
            })
        };
        (Arc::new(SimClock { sim }), driver)
    }
}

impl SimClock {
    /// Let `d` pass with nobody sleeping.
    fn advance(&self, d: Duration) {
        if let Ok(mut s) = self.sim.lock() {
            s.now += d;
        }
    }
}

#[async_trait]
impl Clock for SimClock {
    fn now(&self) -> Duration {
        self.sim.lock().map(|s| s.now).unwrap_or_default()
    }
    async fn sleep(&self, d: Duration) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        if let Ok(mut s) = self.sim.lock() {
            let deadline = s.now + d;
            s.sleepers.push((deadline, tx));
        }
        // Ignored on purpose: the driver only drops a sender when the test is over.
        let _ = rx.await;
    }
}

#[tokio::test]
async fn a_cap_of_n_bytes_a_second_makes_4n_bytes_take_four_to_five_clock_seconds() -> TestResult {
    let n = MIB;
    let rig = rig(4 * n, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    let (clock, driver) = SimClock::start();
    let t = SegmentedTransport::new(
        SegmentOptions {
            segments: 4,
            chunk_bytes: MIB,
            bytes_per_sec: Some(n),
            cancel: CancelHandle::new(),
        },
        clock.clone(),
    )?;
    let began = clock.now();
    let (sink, events) = recording();
    let fetched = t.fetch(rig.request(tmp.path()), sink).await?;
    let took = clock.now() - began;
    driver.abort();
    // The rate is bytes over the injected clock's time: none at the start, N at the end.
    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    assert_eq!(got.first().map(|e| e.bytes_per_sec), Some(0.0));
    let last = got.last().ok_or("no progress")?.bytes_per_sec;
    assert!(
        (last - n as f64).abs() < n as f64 * 0.05,
        "ended at {last} B/s"
    );
    assert_eq!(std::fs::read(&fetched.path)?, body(4 * n));
    assert!(
        took >= Duration::from_secs(4),
        "no initial burst: took {took:?}"
    );
    assert!(took <= Duration::from_secs(5), "took {took:?}");
    Ok(())
}

#[tokio::test]
async fn the_cap_is_a_total_across_fetches_running_at_once() -> TestResult {
    let n = MIB;
    let rig = rig(2 * n, Mode::Ranged).await;
    let (a, b) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let (clock, driver) = SimClock::start();
    let t = SegmentedTransport::new(
        SegmentOptions {
            segments: 2,
            chunk_bytes: MIB,
            bytes_per_sec: Some(n),
            cancel: CancelHandle::new(),
        },
        clock.clone(),
    )?;
    let began = clock.now();
    let (first, second) = tokio::join!(
        t.fetch(rig.request(a.path()), noop()),
        t.fetch(rig.request(b.path()), noop())
    );
    let took = clock.now() - began;
    driver.abort();
    first?;
    second?;
    // 4 MiB in all at 1 MiB/s: two files at once do not get a cap each.
    assert!(
        took >= Duration::from_secs(4),
        "each file had its own cap: took {took:?}"
    );
    assert!(took <= Duration::from_secs(5), "took {took:?}");
    Ok(())
}

#[tokio::test]
async fn time_passing_before_a_fetch_is_no_credit_toward_its_cap() -> TestResult {
    let n = MIB;
    let rig = rig(4 * n, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    let (clock, driver) = SimClock::start();
    let t = SegmentedTransport::new(
        SegmentOptions {
            segments: 4,
            chunk_bytes: MIB,
            bytes_per_sec: Some(n),
            cancel: CancelHandle::new(),
        },
        clock.clone(),
    )?;
    // The transport is built long before the download starts (search, a prompt).
    clock.advance(Duration::from_secs(10));
    let began = clock.now();
    t.fetch(rig.request(tmp.path()), noop()).await?;
    let took = clock.now() - began;
    driver.abort();
    assert!(
        took >= Duration::from_secs(4),
        "the idle 10 s bought a burst: took {took:?}"
    );
    assert!(took <= Duration::from_secs(5), "took {took:?}");
    Ok(())
}

#[tokio::test]
async fn a_row_promising_an_absurd_size_costs_nothing_and_fails_at_the_first_chunk() -> TestResult {
    let rig = rig(2 * MIB, Mode::FailsFrom(0)).await;
    let tmp = tempfile::tempdir()?;
    let err = transport(4)?
        .fetch(rig.request_sized(tmp.path(), 1 << 50), noop())
        .await
        .err()
        .ok_or("the farm refuses every range")?;
    assert!(
        matches!(err, CoreError::EasynewsHttp { status: 500 }),
        "{err:?}"
    );
    // Nothing was preallocated and nothing is left behind.
    assert_eq!(names(tmp.path())?, Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn without_a_cap_the_clock_is_never_slept_on() -> TestResult {
    let rig = rig(2 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    // No driver: a sleep on this clock would hang the test.
    let (clock, driver) = SimClock::start();
    driver.abort();
    let t = SegmentedTransport::new(options(2), clock)?;
    t.fetch(rig.request(tmp.path()), noop()).await?;
    Ok(())
}

#[tokio::test]
async fn the_first_hop_host_is_pinned_exactly_as_the_single_stream_pins_it() -> TestResult {
    let rig = rig(MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    // The configured host is not the one the URL names: refused before any request.
    let t = SegmentedTransport::for_base_url(
        "https://members.example.invalid",
        options(2),
        RealClock::arc(),
    )?;
    let err = t
        .fetch(rig.request(tmp.path()), noop())
        .await
        .err()
        .ok_or("an off-host first hop must be refused")?;
    assert!(matches!(err, CoreError::EasynewsRequest { .. }), "{err:?}");
    assert!(rig.seen().await?.is_empty(), "no request left the machine");

    // The mock's own base URL is plain http on that host: allowed.
    let t = SegmentedTransport::for_base_url(&rig.server.uri(), options(2), RealClock::arc())?;
    t.fetch(rig.request(tmp.path()), noop()).await?;
    assert!(SegmentedTransport::for_base_url("not a url", options(2), RealClock::arc()).is_err());
    Ok(())
}

#[tokio::test]
async fn the_handle_is_armed_for_the_length_of_a_fetch_and_no_longer() -> TestResult {
    let held: Delay = Arc::new(|_| Duration::from_secs(30));
    let rig = rig_with(body(2 * MIB), Mode::Ranged, held, None).await;
    let tmp = tempfile::tempdir()?;
    let cancel = CancelHandle::new();
    let t = SegmentedTransport::new(
        SegmentOptions {
            segments: 2,
            chunk_bytes: MIB,
            bytes_per_sec: None,
            cancel: cancel.clone(),
        },
        RealClock::arc(),
    )?;
    assert!(!cancel.is_armed(), "nothing is running yet");
    let req = rig.request(tmp.path());
    let task = tokio::spawn(async move { t.fetch(req, noop()).await });
    let began = Instant::now();
    while !cancel.is_armed() {
        assert!(began.elapsed() < Duration::from_secs(5), "never armed");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Held by the farm, still running, still armed.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(cancel.is_armed() && !task.is_finished());
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(10), task).await??;
    assert!(matches!(result, Err(CoreError::Interrupted { .. })));
    assert!(!cancel.is_armed(), "disarmed once the fetch is over");
    Ok(())
}

#[tokio::test]
async fn a_cancel_handle_resolves_for_every_clone_once_cancelled() -> TestResult {
    let handle = CancelHandle::new();
    let clone = handle.clone();
    assert!(!handle.is_cancelled());
    let waiter = tokio::spawn({
        let clone = clone.clone();
        async move { clone.cancelled().await }
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!waiter.is_finished(), "pending until cancelled");
    handle.cancel();
    assert!(clone.is_cancelled());
    tokio::time::timeout(Duration::from_secs(5), waiter).await??;
    // Already cancelled: resolves at once, and a fresh handle is its own state.
    tokio::time::timeout(Duration::from_secs(5), clone.cancelled()).await?;
    assert!(!CancelHandle::default().is_cancelled());
    Ok(())
}

const SEGMENTS: usize = 4;

#[tokio::test]
async fn farm_url_is_fetched_once_per_worker_and_the_farm_serves_every_chunk() -> TestResult {
    let rig = rig(20 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    let fetched = transport(SEGMENTS as u32)?
        .fetch(rig.request(tmp.path()), noop())
        .await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(20 * MIB));
    let first = rig.hits("/dl/").await?;
    assert!(
        (1..=SEGMENTS).contains(&first),
        "first hop hit {first} times for 20 chunks"
    );
    assert_eq!(rig.hits("/farm/").await?, 20, "the farm serves every chunk");
    Ok(())
}

/// Guard, already true today: the farm never receives credentials.
#[tokio::test]
async fn farm_never_receives_an_authorization_header() -> TestResult {
    let rig = rig(8 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    transport(SEGMENTS as u32)?
        .fetch(rig.request(tmp.path()), noop())
        .await?;
    let seen = rig.seen().await?;
    assert!(seen.iter().any(|r| r.url.path().starts_with("/farm/")));
    for r in seen.iter().filter(|r| r.url.path().starts_with("/farm/")) {
        assert!(!r.headers.contains_key("authorization"));
    }
    Ok(())
}

#[tokio::test]
async fn farm_refusing_once_mid_download_costs_one_more_first_hop_and_still_completes() -> TestResult
{
    let rig = rig_refusing(20 * MIB, Refusal::Once(9)).await;
    let tmp = tempfile::tempdir()?;
    let fetched = transport(SEGMENTS as u32)?
        .fetch(rig.request(tmp.path()), noop())
        .await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(20 * MIB));
    let first = rig.hits("/dl/").await?;
    assert!(
        (2..=2 * SEGMENTS).contains(&first),
        "first hop hit {first} times"
    );
    Ok(())
}

#[tokio::test]
async fn farm_refusing_from_the_nth_request_fails_stale_with_no_loop() -> TestResult {
    let rig = rig_refusing(20 * MIB, Refusal::From(6)).await;
    let tmp = tempfile::tempdir()?;
    let err = transport(SEGMENTS as u32)?
        .fetch(rig.request(tmp.path()), noop())
        .await
        .err()
        .ok_or("a farm that refuses for good must fail")?;
    assert!(matches!(err, CoreError::AuthOrStaleSig), "{err:?}");
    let first = rig.hits("/dl/").await?;
    assert!(
        first <= 2 * SEGMENTS,
        "first hop hit {first} times, over 2 x segments"
    );
    Ok(())
}

/// Guard: with no redirect nothing is cached, so every chunk takes the first hop.
#[tokio::test]
async fn farm_free_first_hop_that_serves_bytes_itself_is_used_for_every_chunk() -> TestResult {
    let rig = rig_direct(6 * MIB).await;
    let tmp = tempfile::tempdir()?;
    let fetched = transport(SEGMENTS as u32)?
        .fetch(rig.request(tmp.path()), noop())
        .await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(6 * MIB));
    assert_eq!(rig.hits("/dl/").await?, 6);
    assert_eq!(rig.hits("/farm/").await?, 0);
    Ok(())
}

/// Guard: the cached farm URL's sig reaches no error text and no sidecar.
#[tokio::test]
async fn farm_sig_stays_out_of_errors_and_the_sidecar_when_the_cached_url_is_refused() -> TestResult
{
    let rig = rig_refusing(20 * MIB, Refusal::From(6)).await;
    let tmp = tempfile::tempdir()?;
    let dest = tmp.path().join("m");
    let err = transport(SEGMENTS as u32)?
        .fetch(rig.request(&dest), noop())
        .await
        .err()
        .ok_or("a farm that refuses for good must fail")?;
    // Chunks landed before the refusal, so a sidecar is there to check.
    assert!(state_of(&dest).exists(), "no sidecar to check");
    let mut texts = vec![
        format!("{err}"),
        format!("{err:?}"),
        names(&dest)?.join("\n"),
    ];
    texts.push(std::fs::read_to_string(state_of(&dest))?);
    for text in texts {
        for needle in [SIG, FARM_SIG, "sig=", "http", "pw-SECRET"] {
            assert!(!text.contains(needle), "{needle} leaked into {text:?}");
        }
    }
    Ok(())
}

/// One worker, so the refusal is hers alone: forgetting the failed URL costs exactly one
/// more first hop.
#[tokio::test]
async fn farm_refused_once_with_one_worker_goes_back_to_the_first_hop_exactly_once() -> TestResult {
    let rig = rig_refusing(6 * MIB, Refusal::Once(3)).await;
    let tmp = tempfile::tempdir()?;
    let fetched = transport(1)?.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(6 * MIB));
    assert_eq!(rig.hits("/dl/").await?, 2);
    // The refused chunk is asked of the farm twice; the others once.
    assert_eq!(rig.hits("/farm/").await?, 7);
    Ok(())
}

/// A cached URL that stops honouring `Range` (a 200 with the whole body) sends the download
/// back to one plain stream, as a first hop that does so would.
#[tokio::test]
async fn farm_that_stops_honouring_range_after_the_first_chunk_falls_back_to_one_stream()
-> TestResult {
    let rig = rig_with(body(3 * MIB), Mode::IgnoresAfter(1), no_delay(), None).await;
    let tmp = tempfile::tempdir()?;
    let fetched = transport(1)?.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(3 * MIB));
    let unranged = rig
        .seen()
        .await?
        .iter()
        .filter(|r| r.url.path().starts_with("/farm/") && range_of(r).is_none())
        .count();
    assert_eq!(unranged, 1, "one plain stream from the start");
    Ok(())
}

/// A farm that serves exactly one `Range` request over a plain socket and is then gone: the
/// listener is closed before the answer is written, so the next connection is refused.
fn one_shot_farm(data: Vec<u8>) -> Result<String, Box<dyn Error>> {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let total = data.len() as u64;
    std::thread::spawn(move || {
        let Ok((mut socket, _)) = listener.accept() else {
            return;
        };
        drop(listener);
        let mut head = Vec::new();
        let mut buf = [0u8; 1024];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            match socket.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => head.extend_from_slice(&buf[..n]),
            }
        }
        let text = String::from_utf8_lossy(&head).to_lowercase();
        let Some((a, b)) = text
            .lines()
            .find_map(|l| l.strip_prefix("range: "))
            .and_then(parse_range)
        else {
            return;
        };
        let b = b.min(total - 1);
        let chunk = &data[a as usize..=b as usize];
        let reply = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            chunk.len()
        );
        // Ignored on purpose: a client that hung up has nothing more to hear.
        let _ = socket.write_all(reply.as_bytes());
        let _ = socket.write_all(chunk);
    });
    Ok(format!("http://{addr}/farm/f.mkv?sig={FARM_SIG}"))
}

/// A cached URL whose host is gone goes back through the first hop, which names a working farm.
#[tokio::test]
async fn farm_that_cannot_be_connected_to_goes_back_through_the_first_hop() -> TestResult {
    let rig = rig(3 * MIB, Mode::Ranged).await;
    // The first redirect, and only the first, points at the one-shot farm.
    let first_farm = one_shot_farm(body(3 * MIB))?;
    Mock::given(method("GET"))
        .and(path_regex("^/dl/"))
        .respond_with(move |_: &Request| {
            ResponseTemplate::new(302).insert_header("Location", first_farm.as_str())
        })
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&rig.server)
        .await;
    let tmp = tempfile::tempdir()?;
    let fetched = transport(1)?.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(3 * MIB));
    assert_eq!(
        rig.hits("/dl/").await?,
        2,
        "back through the first hop once"
    );
    assert_eq!(
        rig.hits("/farm/").await?,
        2,
        "the working farm took the rest"
    );
    Ok(())
}

fn options_chunked(segments: u32, chunk_bytes: u64) -> SegmentOptions {
    SegmentOptions {
        chunk_bytes,
        ..options(segments)
    }
}

/// Inclusive `(start, end)` ranges as the sizes of the chunks, clipped to `total`, sorted.
fn chunk_sizes(ranges: &[(u64, u64)], total: u64) -> Vec<u64> {
    let mut sizes: Vec<u64> = ranges
        .iter()
        .map(|&(a, b)| b.min(total - 1) - a + 1)
        .collect();
    sizes.sort_unstable();
    sizes
}

#[tokio::test]
async fn chunk_size_of_8_mib_makes_a_20_mib_download_three_range_requests() -> TestResult {
    let rig = rig(20 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    let t = SegmentedTransport::new(options_chunked(4, 8 * MIB), RealClock::arc())?;
    let fetched = t.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(20 * MIB));
    let ranges = rig.farm_ranges().await?;
    assert_eq!(
        chunk_sizes(&ranges, 20 * MIB),
        vec![4 * MIB, 8 * MIB, 8 * MIB]
    );
    let mut starts: Vec<u64> = ranges.iter().map(|r| r.0).collect();
    starts.sort_unstable();
    assert_eq!(starts, vec![0, 8 * MIB, 16 * MIB]);
    Ok(())
}

#[tokio::test]
async fn chunk_size_of_8_mib_keeps_the_first_chunk_when_cancelled_and_a_resume_fetches_the_rest()
-> TestResult {
    let tmp = tempfile::tempdir()?;
    let delay: Delay = Arc::new(|start| {
        if start >= 8 * MIB {
            Duration::from_secs(30)
        } else {
            Duration::ZERO
        }
    });
    let held = rig_with(body(20 * MIB), Mode::Ranged, delay, None).await;
    let dest = tmp.path().join("m");
    let cancel = CancelHandle::new();
    let t = SegmentedTransport::new(
        SegmentOptions {
            cancel: cancel.clone(),
            ..options_chunked(1, 8 * MIB)
        },
        RealClock::arc(),
    )?;
    let req = held.request(&dest);
    let task = tokio::spawn(async move { t.fetch(req, noop()).await });
    let state = state_of(&dest);
    let began = Instant::now();
    while done_ranges(&state).is_none_or(|d| d.iter().map(|(a, b)| b - a).sum::<u64>() < 8 * MIB) {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "the chunk never landed"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(10), task).await??;
    assert!(result.is_err(), "a cancelled fetch must fail");
    assert_eq!(done_ranges(&state), Some(vec![(0, 8 * MIB)]));

    let fresh = rig(20 * MIB, Mode::Ranged).await;
    let t = SegmentedTransport::new(options_chunked(1, 8 * MIB), RealClock::arc())?;
    let fetched = t.fetch(fresh.request(&dest), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(20 * MIB));
    let mut starts: Vec<u64> = fresh.farm_ranges().await?.iter().map(|r| r.0).collect();
    starts.sort_unstable();
    assert_eq!(starts, vec![8 * MIB, 16 * MIB]);
    assert_eq!(fresh.ranged_bytes().await?, 12 * MIB);
    Ok(())
}

#[tokio::test]
async fn chunk_size_of_zero_behaves_as_1_mib() -> TestResult {
    let rig = rig(3 * MIB, Mode::Ranged).await;
    let tmp = tempfile::tempdir()?;
    let t = SegmentedTransport::new(options_chunked(2, 0), RealClock::arc())?;
    let fetched = t.fetch(rig.request(tmp.path()), noop()).await?;
    assert_eq!(std::fs::read(&fetched.path)?, body(3 * MIB));
    assert_eq!(
        chunk_sizes(&rig.farm_ranges().await?, 3 * MIB),
        vec![MIB, MIB, MIB]
    );
    Ok(())
}

#[test]
fn chunk_size_in_production_is_8_mib() {
    assert_eq!(usenaut_core::download::DOWNLOAD_CHUNK_BYTES, 8 * MIB);
}
