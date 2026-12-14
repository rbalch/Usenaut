//! Acceptance tests for G-04, the transport: `SingleStream` against wiremock. The farm URL is a
//! bearer secret, so these tests watch where Basic auth goes and what could leak the sig.

use std::error::Error;
use std::path::Path;
use std::sync::{Arc, Mutex};

use usenaut_core::download::{FetchRequest, ProgressEvent, ProgressSink, SingleStream, Transport};
use usenaut_core::error::Error as CoreError;
use usenaut_core::secrets::{EasynewsCredentials, Secret};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;

const SIG: &str = "SIGSENTINEL-first-hop";
const FARM_SIG: &str = "SIGSENTINEL-farm";
/// `tryit:pw-SECRET`.
const BASIC: &str = "Basic dHJ5aXQ6cHctU0VDUkVU";

fn body(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

fn request(url: String, dest: &Path, expected: u64) -> FetchRequest {
    FetchRequest {
        url: Secret::new(url),
        credentials: EasynewsCredentials {
            username: "tryit".to_owned(),
            password: Secret::new("pw-SECRET"),
        },
        expected_size: expected,
        dest_dir: dest.to_path_buf(),
        file_name: "Movie (2024).mkv".to_owned(),
        hash: "rowhash".to_owned(),
    }
}

fn noop() -> ProgressSink {
    Arc::new(|_| {})
}

async fn redirect(server: &MockServer, from: &str, to: String) {
    Mock::given(method("GET"))
        .and(path(from))
        .respond_with(ResponseTemplate::new(302).insert_header("Location", to.as_str()))
        .mount(server)
        .await;
}

async fn serve(server: &MockServer, at: &str, template: ResponseTemplate) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(template)
        .mount(server)
        .await;
}

fn auth_of(r: &wiremock::Request) -> Option<String> {
    r.headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

fn dir_names(dir: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

#[tokio::test]
async fn a_302_then_a_200_lands_byte_identical_with_auth_on_the_first_hop_only() -> TestResult {
    let server = MockServer::start().await;
    let data = body(100_000);
    redirect(
        &server,
        "/dl/f.mkv",
        format!("{}/farm/f.mkv?sig={FARM_SIG}", server.uri()),
    )
    .await;
    serve(
        &server,
        "/farm/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(data.clone()),
    )
    .await;

    let tmp = tempfile::tempdir()?;
    let dest = tmp.path().join("nested/Movie (2024)");
    let events: Arc<Mutex<Vec<ProgressEvent>>> = Arc::default();
    let sink: ProgressSink = {
        let events = events.clone();
        Arc::new(move |e| {
            if let Ok(mut v) = events.lock() {
                v.push(e);
            }
        })
    };
    let began = std::time::Instant::now();
    let fetched = SingleStream::new()?
        .fetch(
            request(
                format!("{}/dl/f.mkv?sig={SIG}", server.uri()),
                &dest,
                100_000,
            ),
            sink,
        )
        .await?;
    let wall = began.elapsed().as_secs_f64();

    assert_eq!(fetched.path, dest.join("Movie (2024).mkv"));
    assert_eq!(fetched.bytes, 100_000);
    assert_eq!(std::fs::read(&fetched.path)?, data);
    assert_eq!(dir_names(&dest)?, vec!["Movie (2024).mkv".to_owned()]);

    let seen = server.received_requests().await.ok_or("not recording")?;
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].url.path(), "/dl/f.mkv");
    assert_eq!(auth_of(&seen[0]).as_deref(), Some(BASIC));
    assert_eq!(seen[1].url.path(), "/farm/f.mkv");
    assert_eq!(
        auth_of(&seen[1]),
        None,
        "no Authorization on the redirect hop"
    );

    let got = events.lock().map(|v| v.clone()).unwrap_or_default();
    let last = got.last().ok_or("no progress events")?;
    assert_eq!((last.bytes_done, last.total), (100_000, 100_000));
    assert!(got.windows(2).all(|w| w[0].bytes_done <= w[1].bytes_done));
    assert!(got.iter().all(|e| e.total == 100_000));
    for e in &got {
        assert_eq!(e.files.len(), 1, "{e:?}");
        assert_eq!(e.files[0].bytes_done, e.bytes_done, "{e:?}");
        assert_eq!(e.files[0].name, "Movie (2024).mkv", "{e:?}");
    }
    assert!(
        got.iter()
            .all(|e| e.bytes_per_sec.is_finite() && e.bytes_per_sec >= 0.0)
    );
    // Bytes over the time the stream took, which is no longer than the whole fetch.
    assert!(
        last.bytes_per_sec >= 100_000.0 / wall,
        "{last:?} in {wall}s"
    );
    assert!(last.bytes_per_sec.is_finite());
    Ok(())
}

#[tokio::test]
async fn no_hop_after_the_first_carries_auth_even_through_two_redirects() -> TestResult {
    let server = MockServer::start().await;
    redirect(&server, "/dl/f.mkv", format!("{}/hop/f.mkv", server.uri())).await;
    redirect(
        &server,
        "/hop/f.mkv",
        format!("{}/farm/f.mkv", server.uri()),
    )
    .await;
    serve(
        &server,
        "/farm/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(10)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 10),
            noop(),
        )
        .await?;
    let seen = server.received_requests().await.ok_or("not recording")?;
    let auths: Vec<Option<String>> = seen.iter().map(auth_of).collect();
    assert_eq!(auths, vec![Some(BASIC.to_owned()), None, None]);
    Ok(())
}

#[tokio::test]
async fn a_first_hop_that_answers_the_body_directly_is_accepted() -> TestResult {
    let server = MockServer::start().await;
    serve(
        &server,
        "/dl/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(10)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    let fetched = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 10),
            noop(),
        )
        .await?;
    assert_eq!(std::fs::read(fetched.path)?, body(10));
    Ok(())
}

#[tokio::test]
async fn a_401_or_403_on_either_hop_is_auth_or_stale_sig() -> TestResult {
    for status in [401, 403] {
        // The farm hop refuses.
        let server = MockServer::start().await;
        redirect(&server, "/dl/f.mkv", format!("{}/farm/f.mkv", server.uri())).await;
        serve(&server, "/farm/f.mkv", ResponseTemplate::new(status)).await;
        let tmp = tempfile::tempdir()?;
        let res = SingleStream::new()?
            .fetch(
                request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 10),
                noop(),
            )
            .await;
        assert!(
            matches!(res, Err(CoreError::AuthOrStaleSig)),
            "{status}: {res:?}"
        );

        // The first hop refuses.
        let server = MockServer::start().await;
        serve(&server, "/dl/f.mkv", ResponseTemplate::new(status)).await;
        let res = SingleStream::new()?
            .fetch(
                request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 10),
                noop(),
            )
            .await;
        assert!(
            matches!(res, Err(CoreError::AuthOrStaleSig)),
            "{status}: {res:?}"
        );
        assert!(dir_names(tmp.path())?.is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn other_statuses_and_a_redirect_without_location_are_errors_not_files() -> TestResult {
    let server = MockServer::start().await;
    serve(&server, "/dl/missing.mkv", ResponseTemplate::new(404)).await;
    serve(&server, "/dl/nowhere.mkv", ResponseTemplate::new(302)).await;
    let tmp = tempfile::tempdir()?;
    let res = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/missing.mkv", server.uri()), tmp.path(), 10),
            noop(),
        )
        .await;
    assert!(
        matches!(res, Err(CoreError::EasynewsHttp { status: 404 })),
        "{res:?}"
    );
    let res = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/nowhere.mkv", server.uri()), tmp.path(), 10),
            noop(),
        )
        .await;
    assert!(res.is_err());
    assert!(dir_names(tmp.path())?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_body_one_byte_short_is_a_size_mismatch_and_the_part_file_stays() -> TestResult {
    let server = MockServer::start().await;
    redirect(&server, "/dl/f.mkv", format!("{}/farm/f.mkv", server.uri())).await;
    serve(
        &server,
        "/farm/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(999)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    let res = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 1000),
            noop(),
        )
        .await;
    assert!(
        matches!(
            res,
            Err(CoreError::SizeMismatch {
                expected: 1000,
                actual: 999
            })
        ),
        "{res:?}"
    );
    assert_eq!(
        dir_names(tmp.path())?,
        vec!["Movie (2024).mkv.part".to_owned()]
    );
    assert_eq!(
        std::fs::read(tmp.path().join("Movie (2024).mkv.part"))?,
        body(999)
    );
    Ok(())
}

#[tokio::test]
async fn a_body_too_long_is_also_a_size_mismatch() -> TestResult {
    let server = MockServer::start().await;
    serve(
        &server,
        "/dl/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(11)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    let res = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 10),
            noop(),
        )
        .await;
    assert!(
        matches!(
            res,
            Err(CoreError::SizeMismatch {
                expected: 10,
                actual: 11
            })
        ),
        "{res:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_stale_part_file_is_replaced_and_the_name_is_kept() -> TestResult {
    let server = MockServer::start().await;
    serve(
        &server,
        "/dl/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(50)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    std::fs::write(tmp.path().join("Movie (2024).mkv.part"), vec![9_u8; 500])?;
    let fetched = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 50),
            noop(),
        )
        .await?;
    assert_eq!(fetched.path, tmp.path().join("Movie (2024).mkv"));
    assert_eq!(std::fs::read(fetched.path)?, body(50));
    assert_eq!(dir_names(tmp.path())?, vec!["Movie (2024).mkv".to_owned()]);
    Ok(())
}

#[tokio::test]
async fn the_sig_never_appears_in_errors_debug_output_or_file_names() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let mut shown: Vec<String> = Vec::new();

    // Each failure mode, with the sentinel in the first URL and in the redirect's Location.
    let server = MockServer::start().await;
    redirect(
        &server,
        "/dl/refused.mkv",
        format!("{}/farm/refused.mkv?sig={FARM_SIG}", server.uri()),
    )
    .await;
    serve(&server, "/farm/refused.mkv", ResponseTemplate::new(401)).await;
    redirect(
        &server,
        "/dl/short.mkv",
        format!("{}/farm/short.mkv?sig={FARM_SIG}", server.uri()),
    )
    .await;
    serve(
        &server,
        "/farm/short.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(9)),
    )
    .await;
    redirect(
        &server,
        "/dl/error.mkv",
        format!("{}/farm/error.mkv?sig={FARM_SIG}", server.uri()),
    )
    .await;
    serve(&server, "/farm/error.mkv", ResponseTemplate::new(500)).await;
    // A farm that is not listening: the connection error must not quote the Location.
    redirect(
        &server,
        "/dl/down.mkv",
        format!("http://127.0.0.1:1/farm/down.mkv?sig={FARM_SIG}"),
    )
    .await;

    for name in ["refused", "short", "error", "down"] {
        let url = format!("{}/dl/{name}.mkv?sig={SIG}", server.uri());
        let req = request(url, tmp.path(), 10);
        shown.push(format!("{req:?}"));
        let err = SingleStream::new()?
            .fetch(req, noop())
            .await
            .err()
            .ok_or("expected a failure")?;
        shown.push(err.to_string());
        shown.push(format!("{err:?}"));
    }
    // And one that succeeds, so the file names are those of a finished download too.
    serve(
        &server,
        "/dl/ok.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(10)),
    )
    .await;
    let ok = request(
        format!("{}/dl/ok.mkv?sig={SIG}", server.uri()),
        tmp.path(),
        10,
    );
    SingleStream::new()?.fetch(ok, noop()).await?;
    shown.extend(dir_names(tmp.path())?);

    for text in &shown {
        for secret in ["SIGSENTINEL", "pw-SECRET", SIG, FARM_SIG] {
            assert!(!text.contains(secret), "{secret} leaked into: {text}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn debug_of_a_request_shows_the_destination_but_not_the_url_or_password() -> TestResult {
    let req = request(
        format!("https://farm.example/dl/x?sig={SIG}"),
        Path::new("/tmp/somewhere"),
        42,
    );
    let text = format!("{req:?}");
    assert!(text.contains("/tmp/somewhere"));
    assert!(text.contains("Movie (2024).mkv"));
    assert!(text.contains("42"));
    for secret in ["farm.example", SIG, "pw-SECRET"] {
        assert!(!text.contains(secret), "{secret} leaked into: {text}");
    }
    Ok(())
}

#[tokio::test]
async fn the_login_goes_only_to_the_easynews_host_over_https() -> TestResult {
    let server = MockServer::start().await;
    serve(
        &server,
        "/dl/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(10)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    let uri = server.uri();
    let port = uri.rsplit(':').next().ok_or("no port")?;

    // The configured base is https: a plain-http first hop on its own host is refused.
    // A foreign host is refused whatever the scheme. Neither reaches the server.
    for base in [
        format!("https://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
        "https://members.example.net".to_owned(),
    ] {
        let url = format!("{uri}/dl/f.mkv?sig={SIG}");
        let res = SingleStream::for_base_url(&base)?
            .fetch(request(url, tmp.path(), 10), noop())
            .await;
        let err = res.err().ok_or("expected a refusal")?;
        let text = format!("{err} {err:?}");
        assert!(
            text.contains("refusing to send the Easynews login"),
            "{text}"
        );
        for secret in [SIG, "pw-SECRET", "127.0.0.1"] {
            assert!(!text.contains(secret), "{secret} leaked: {text}");
        }
    }
    let seen = server.received_requests().await.ok_or("not recording")?;
    assert!(seen.is_empty(), "a request went out: {seen:?}");
    assert!(dir_names(tmp.path())?.is_empty());

    // The same host over the plain http the configured base uses is accepted, with auth.
    let fetched = SingleStream::for_base_url(&uri)?
        .fetch(request(format!("{uri}/dl/f.mkv"), tmp.path(), 10), noop())
        .await?;
    assert_eq!(std::fs::read(fetched.path)?, body(10));
    let seen = server.received_requests().await.ok_or("not recording")?;
    assert_eq!(auth_of(&seen[0]).as_deref(), Some(BASIC));

    // A base URL that is not a URL is an error at construction.
    assert!(SingleStream::for_base_url("not a url").is_err());
    Ok(())
}

#[tokio::test]
async fn a_target_that_appears_before_the_download_finishes_is_not_replaced() -> TestResult {
    let server = MockServer::start().await;
    let tmp = tempfile::tempdir()?;
    let target = tmp.path().join("Movie (2024).mkv");
    let racing = target.clone();
    // The "other process" writes the target while the body is being served.
    Mock::given(method("GET"))
        .and(path("/dl/f.mkv"))
        .respond_with(move |_: &wiremock::Request| {
            let _ = std::fs::write(&racing, "original");
            ResponseTemplate::new(200).set_body_bytes(body(20))
        })
        .mount(&server)
        .await;
    let fetched = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 20),
            noop(),
        )
        .await?;
    assert_eq!(std::fs::read_to_string(&target)?, "original");
    assert_eq!(fetched.path, tmp.path().join("Movie (2024) (2).mkv"));
    assert_eq!(std::fs::read(&fetched.path)?, body(20));
    assert_eq!(
        dir_names(tmp.path())?,
        vec![
            "Movie (2024) (2).mkv".to_owned(),
            "Movie (2024).mkv".to_owned()
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_body_longer_than_promised_stops_and_keeps_the_part_file() -> TestResult {
    let server = MockServer::start().await;
    serve(
        &server,
        "/dl/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(300_000)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    let res = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 100),
            noop(),
        )
        .await;
    match res {
        Err(CoreError::SizeMismatch {
            expected: 100,
            actual,
        }) => assert!(actual > 100),
        other => return Err(format!("expected a size mismatch, got {other:?}").into()),
    }
    assert_eq!(
        dir_names(tmp.path())?,
        vec!["Movie (2024).mkv.part".to_owned()]
    );
    Ok(())
}

#[tokio::test]
async fn an_unwritable_destination_is_an_io_error_not_a_hang() -> TestResult {
    use std::os::unix::fs::PermissionsExt;
    let server = MockServer::start().await;
    serve(
        &server,
        "/dl/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(10)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    let locked = tmp.path().join("locked");
    std::fs::create_dir(&locked)?;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500))?;
    let res = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), &locked, 10),
            noop(),
        )
        .await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700))?;
    // Root ignores the mode and can write; anyone else gets an I/O error.
    if let Err(e) = res {
        assert!(matches!(e, CoreError::Io { .. }), "{e:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_part_file_another_download_holds_is_left_alone_and_the_next_name_is_used() -> TestResult
{
    let server = MockServer::start().await;
    serve(
        &server,
        "/dl/f.mkv",
        ResponseTemplate::new(200).set_body_bytes(body(30)),
    )
    .await;
    let tmp = tempfile::tempdir()?;
    // Another live download: the `.part` is locked.
    let held_path = tmp.path().join("Movie (2024).mkv.part");
    let held = std::fs::File::create(&held_path)?;
    std::io::Write::write_all(&mut &held, b"in progress")?;
    held.lock()?;

    let fetched = SingleStream::new()?
        .fetch(
            request(format!("{}/dl/f.mkv", server.uri()), tmp.path(), 30),
            noop(),
        )
        .await?;
    assert_eq!(fetched.path, tmp.path().join("Movie (2024) (2).mkv"));
    assert_eq!(std::fs::read(fetched.path)?, body(30));
    assert_eq!(std::fs::read(&held_path)?, b"in progress");
    drop(held);
    Ok(())
}
