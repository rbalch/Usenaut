//! Acceptance tests for G-01: the Easynews search client, against wiremock and the
//! recorded fixtures. Nothing here touches the network or sleeps in real time.

use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use usenaut_core::easynews::{
    Clock, FileType, HttpsSearch, SearchBackend, SearchQuery, download_url, search_all,
};
use usenaut_core::secrets::{EasynewsCredentials, Secret};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;

const SEARCH_PATH: &str = "/2.0/search/solr-search/advanced";
const KEBAB: &str = "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab";
const PASS: &str = "pw-SENTINEL";
// base64("tester:pw-SENTINEL")
const BASIC: &str = "Basic dGVzdGVyOnB3LVNFTlRJTkVM";

fn fixture(name: &str) -> Result<String, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

fn creds() -> EasynewsCredentials {
    EasynewsCredentials {
        username: "tester".to_owned(),
        password: Secret::new(PASS),
    }
}

/// A clock whose sleep advances its own time and records the request.
#[derive(Default)]
struct FakeClock {
    now: Mutex<Duration>,
    slept: Mutex<Vec<Duration>>,
}

#[async_trait]
impl Clock for FakeClock {
    fn now(&self) -> Duration {
        *self.now.lock().unwrap_or_else(|e| e.into_inner())
    }
    async fn sleep(&self, d: Duration) {
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) += d;
        self.slept.lock().unwrap_or_else(|e| e.into_inner()).push(d);
    }
}

fn client(server: &MockServer, clock: Arc<FakeClock>) -> Result<HttpsSearch, Box<dyn Error>> {
    Ok(HttpsSearch::with_clock(&server.uri(), &creds(), clock)?)
}

async fn serve_json(server: &MockServer, body: String) {
    Mock::given(method("GET"))
        .and(path(SEARCH_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body, "text/html"))
        .mount(server)
        .await;
}

#[tokio::test]
async fn dune_fixture_parses_to_46_rows_with_named_fields() -> TestResult {
    let server = MockServer::start().await;
    serve_json(&server, fixture("movie-dune-part-two.json")?).await;
    let page = client(&server, Arc::default())?
        .search(&SearchQuery::new("dune part two", FileType::Video))
        .await?;
    assert_eq!(page.rows.len(), 46);
    assert_eq!(page.num_pages, 1);
    assert_eq!(page.page, 1);
    let row = page
        .rows
        .iter()
        .find(|r| r.name == KEBAB)
        .ok_or("kebab row missing")?;
    assert_eq!(row.raw_size, 24_700_140_865);
    assert_eq!(row.xres, Some(3840));
    assert_eq!(row.yres, Some(1608));
    assert_eq!(row.alangs, Some(vec!["eng".to_owned()]));
    assert_eq!(row.extension, ".mkv");
    assert_eq!(row.vcodec.as_deref(), Some("HEVC"));
    assert_eq!(row.kind, "VIDEO");
    assert_eq!(row.posted_at, Some(1_718_840_782));
    Ok(())
}

#[tokio::test]
async fn empty_fixture_gives_zero_rows() -> TestResult {
    let server = MockServer::start().await;
    serve_json(&server, fixture("search-empty.json")?).await;
    let page = client(&server, Arc::default())?
        .search(&SearchQuery::new("nothing", FileType::Video))
        .await?;
    assert!(page.rows.is_empty());
    Ok(())
}

#[tokio::test]
async fn every_recorded_fixture_parses() -> TestResult {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/specs/easynews-api/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") {
            continue;
        }
        seen += 1;
        let server = MockServer::start().await;
        serve_json(&server, fixture(&name)?).await;
        let page = client(&server, Arc::default())?
            .search(&SearchQuery::new("x", FileType::Video))
            .await
            .map_err(|e| format!("{name}: {e}"))?;
        if name != "search-empty.json" {
            assert!(!page.rows.is_empty(), "{name}");
        }
    }
    assert!(seen >= 12, "only {seen} fixtures found");
    Ok(())
}

const REQUIRED_PAGE_KEYS: [&str; 7] = [
    "data", "numPages", "page", "sid", "downURL", "dlFarm", "dlPort",
];
const REQUIRED_ROW_KEYS: [&str; 5] = ["hash", "fn", "extension", "rawSize", "sig"];

#[tokio::test]
async fn removing_any_one_required_key_is_a_parse_error() -> TestResult {
    let valid = serde_json::json!({
        "sid": "s", "numPages": 1, "page": 1, "downURL": "https://x/dl",
        "dlFarm": "auto", "dlPort": 443,
        "data": [{"hash": "h", "fn": "n", "extension": ".mkv", "rawSize": 1, "sig": "g"}],
    });
    // The unmodified body must parse, or the table below proves nothing.
    let ok = MockServer::start().await;
    serve_json(&ok, valid.to_string()).await;
    client(&ok, Arc::default())?
        .search(&SearchQuery::new("x", FileType::Video))
        .await?;

    let mut cases = Vec::new();
    for key in REQUIRED_PAGE_KEYS {
        let mut body = valid.clone();
        body.as_object_mut().ok_or("object")?.remove(key);
        cases.push((key.to_owned(), body));
    }
    for key in REQUIRED_ROW_KEYS {
        let mut body = valid.clone();
        body["data"][0].as_object_mut().ok_or("row")?.remove(key);
        cases.push((format!("row.{key}"), body));
    }
    for (label, body) in cases {
        let err = search_status_body(200, &body.to_string()).await?;
        assert!(
            matches!(err, usenaut_core::Error::EasynewsParse { .. }),
            "without {label}: {err}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn html_body_and_401_are_auth_errors() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("<html>login</html>", "text/html"))
        .mount(&server)
        .await;
    let q = SearchQuery::new("x", FileType::Video);
    let err = client(&server, Arc::default())?
        .search(&q)
        .await
        .err()
        .ok_or("expected error")?;
    assert!(matches!(err, usenaut_core::Error::EasynewsAuth), "{err}");

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let err = client(&server, Arc::default())?
        .search(&q)
        .await
        .err()
        .ok_or("expected error")?;
    assert!(matches!(err, usenaut_core::Error::EasynewsAuth), "{err}");
    Ok(())
}

#[tokio::test]
async fn other_statuses_are_http_errors_carrying_the_status() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let err = client(&server, Arc::default())?
        .search(&SearchQuery::new("x", FileType::Video))
        .await
        .err()
        .ok_or("expected error")?;
    assert!(
        matches!(err, usenaut_core::Error::EasynewsHttp { status: 503 }),
        "{err}"
    );
    Ok(())
}

#[tokio::test]
async fn request_carries_the_documented_parameters_and_basic_auth() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(SEARCH_PATH))
        .and(query_param("fty[]", "VIDEO"))
        .and(query_param("gps", "dune part two"))
        .and(query_param("pby", "250"))
        .and(query_param("pno", "1"))
        .and(header("authorization", BASIC))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("search-empty.json")?, "text/html"),
        )
        .expect(1)
        .mount(&server)
        .await;
    client(&server, Arc::default())?
        .search(&SearchQuery::new("dune part two", FileType::Video))
        .await?;
    Ok(()) // the mock's expect(1) is verified when the server drops
}

#[tokio::test]
async fn search_all_stops_when_a_page_repeats_page_ones_first_hash() -> TestResult {
    let server = MockServer::start().await;
    // Every page answers with the same body: page 2 repeats page 1's first hash.
    serve_json(&server, fixture("season-babylon5-s05-p1.json")?).await;
    let clock = Arc::new(FakeClock::default());
    let backend = client(&server, clock.clone())?;
    let started = std::time::Instant::now();
    let page = search_all(
        &backend,
        &SearchQuery::new("babylon 5 s05", FileType::Video),
        5,
    )
    .await?;
    assert!(
        started.elapsed() < Duration::from_millis(900),
        "slept in real time"
    );
    assert_eq!(page.rows.len(), 250, "page 2 must not be appended");
    let slept = clock
        .slept
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    assert!(
        slept.iter().any(|d| *d > Duration::from_millis(500)),
        "second request should have been throttled: {slept:?}"
    );
    Ok(())
}

#[tokio::test]
async fn search_all_stops_at_num_pages() -> TestResult {
    let server = MockServer::start().await;
    // numPages is 1 for Dune: one request, even with a high max_pages.
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(fixture("movie-dune-part-two.json")?, "text/html"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let backend = client(&server, Arc::default())?;
    let page = search_all(&backend, &SearchQuery::new("dune", FileType::Video), 4).await?;
    assert_eq!(page.rows.len(), 46);
    Ok(())
}

const SENTINEL_BODY: &str = r#"{"sid":"sid-SENTINEL","results":1,"numPages":1,"page":1,
"perPage":"100","returned":1,"downURL":"https://members.easynews.com/dl","dlFarm":"auto",
"dlPort":"443","data":[{"hash":"abc123","fn":"My Show & Co","extension":".mkv",
"rawSize":10,"sig":"sig-SENTINEL","type":"VIDEO","passwd":false,"virus":false}]}"#;

#[tokio::test]
async fn debug_and_errors_never_contain_secrets() -> TestResult {
    let server = MockServer::start().await;
    serve_json(&server, SENTINEL_BODY.to_owned()).await;
    let page = client(&server, Arc::default())?
        .search(&SearchQuery::new("x", FileType::Video))
        .await?;
    let row = page.rows.first().ok_or("no row")?;
    let shown = format!("{row:?} {page:?} {:?}", download_url(row, &page));
    assert!(!shown.contains("sig-SENTINEL"), "{shown}");
    assert!(!shown.contains("sid-SENTINEL"), "{shown}");
    assert!(!shown.contains(PASS), "{shown}");

    let mut errors = Vec::new();
    for (status, body) in [
        (200, "<html>login</html>"),
        (200, "{not json sig-SENTINEL sid-SENTINEL"),
        (401, "sig-SENTINEL"),
        (500, "sig-SENTINEL"),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(status).set_body_raw(body, "text/html"))
            .mount(&server)
            .await;
        let err = client(&server, Arc::default())?
            .search(&SearchQuery::new("x", FileType::Video))
            .await
            .err()
            .ok_or("expected error")?;
        errors.push(format!("{err} | {err:?}"));
    }
    let all = errors.join("\n");
    for s in ["SENTINEL", PASS] {
        assert!(!all.contains(s), "{all}");
    }
    Ok(())
}

#[tokio::test]
async fn download_url_follows_the_documented_shape() -> TestResult {
    let server = MockServer::start().await;
    serve_json(&server, SENTINEL_BODY.to_owned()).await; // dlPort is a string here
    let page = client(&server, Arc::default())?
        .search(&SearchQuery::new("x", FileType::Video))
        .await?;
    let row = page.rows.first().ok_or("no row")?;
    assert_eq!(
        download_url(row, &page).expose(),
        "https://members.easynews.com/dl/auto/443/abc123.mkv/My%20Show%20&%20Co.mkv?sig=sig-SENTINEL"
    );

    let server = MockServer::start().await;
    serve_json(&server, fixture("movie-dune-part-two.json")?).await; // numeric dlPort
    let page = client(&server, Arc::default())?
        .search(&SearchQuery::new("x", FileType::Video))
        .await?;
    let row = page.rows.iter().find(|r| r.name == KEBAB).ok_or("row")?;
    let url = download_url(row, &page);
    assert!(
        url.expose().starts_with(
            "https://members.easynews.com/dl/auto/443/5c77e142fa131bc11ee08f4b6c9ed7150ddddaf7ea3eb.mkv/"
        ),
        "{}",
        url.expose()
    );
    Ok(())
}

async fn search_status_body(
    status: u16,
    body: &str,
) -> Result<usenaut_core::Error, Box<dyn Error>> {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(status).set_body_raw(body.to_owned(), "text/html"))
        .mount(&server)
        .await;
    client(&server, Arc::default())?
        .search(&SearchQuery::new("x", FileType::Video))
        .await
        .err()
        .ok_or_else(|| "expected an error".into())
}

#[tokio::test]
async fn bodies_that_are_not_search_results_are_parse_errors_not_empty_results() -> TestResult {
    for body in [
        "{}",
        r#"{"error":"Too many requests SENTINEL"}"#,
        r#"{"data":[{}],"sid":"s","numPages":1,"page":1,"downURL":"u","dlFarm":"auto","dlPort":443}"#,
        r#"{"data":[],"sid":"s","numPages":1,"page":1,"downURL":"u","dlFarm":"auto"}"#,
    ] {
        let err = search_status_body(200, body).await?;
        assert!(
            matches!(err, usenaut_core::Error::EasynewsParse { .. }),
            "{body}: {err}"
        );
        let shown = format!("{err} | {err:?}");
        assert!(
            !shown.contains("SENTINEL") && !shown.contains("Too many"),
            "{shown}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_bad_per_page_is_a_parse_error() -> TestResult {
    for per_page in [r#""abc""#, "99999999999", "-1"] {
        let body = format!(
            r#"{{"data":[],"sid":"s","numPages":1,"page":1,"perPage":{per_page},"downURL":"u","dlFarm":"auto","dlPort":443}}"#
        );
        let err = search_status_body(200, &body).await?;
        assert!(
            matches!(err, usenaut_core::Error::EasynewsParse { .. }),
            "{per_page}: {err}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_502_html_page_is_an_http_error_but_a_200_one_is_auth() -> TestResult {
    let err = search_status_body(502, "<html>bad gateway</html>").await?;
    assert!(
        matches!(err, usenaut_core::Error::EasynewsHttp { status: 502 }),
        "{err}"
    );
    let err = search_status_body(200, "<html>login</html>").await?;
    assert!(matches!(err, usenaut_core::Error::EasynewsAuth), "{err}");
    Ok(())
}

#[tokio::test]
async fn a_refused_connection_names_its_cause_without_a_url() -> TestResult {
    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let backend = HttpsSearch::with_clock(
        &format!("http://127.0.0.1:{port}"),
        &creds(),
        Arc::new(FakeClock::default()),
    )?;
    let err = backend
        .search(&SearchQuery::new("secret-SENTINEL", FileType::Video))
        .await
        .err()
        .ok_or("expected an error")?;
    let shown = err.to_string();
    assert!(shown.to_lowercase().contains("refused"), "{shown}");
    assert!(
        !shown.contains("SENTINEL") && !shown.contains("http://"),
        "{shown}"
    );
    Ok(())
}

#[tokio::test]
async fn search_all_appends_later_pages_and_reports_the_last_page_fetched() -> TestResult {
    let page1 = fixture("season-babylon5-s05-p1.json")?;
    // Page 2: the same shape with different hashes, so it is not a repeat of page 1.
    let mut json: serde_json::Value = serde_json::from_str(&page1)?;
    let rows = json["data"].as_array_mut().ok_or("data")?;
    rows.truncate(10);
    for (i, row) in rows.iter_mut().enumerate() {
        row["hash"] = serde_json::Value::String(format!("page2-hash-{i}"));
    }
    json["page"] = 2.into();
    let page2 = json.to_string();

    let server = MockServer::start().await;
    for (pno, body) in [
        ("1", page1),
        ("2", page2),
        ("3", fixture("search-empty.json")?),
    ] {
        Mock::given(method("GET"))
            .and(query_param("pno", pno))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "text/html"))
            .expect(1)
            .mount(&server)
            .await;
    }
    let clock = Arc::new(FakeClock::default());
    let backend = client(&server, clock.clone())?;
    let page = search_all(
        &backend,
        &SearchQuery::new("babylon 5 s05", FileType::Video),
        9,
    )
    .await?;
    assert_eq!(page.rows.len(), 260);
    assert_eq!(page.page, 2);
    let sleeps = clock.slept.lock().unwrap_or_else(|e| e.into_inner()).len();
    assert_eq!(sleeps, 2, "requests 2 and 3 are throttled");
    Ok(()) // expect(1) on each pno mock proves exactly three requests
}

/// Search for `text` against a server that only answers when `gps` is exactly `expected`.
async fn search_expecting_gps(text: &str, expected: &str) -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(SEARCH_PATH))
        .and(query_param("gps", expected))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("search-empty.json")?, "text/html"),
        )
        .expect(1)
        .mount(&server)
        .await;
    client(&server, Arc::default())?
        .search(&SearchQuery::new(text, FileType::Video))
        .await?;
    Ok(()) // the mock's expect(1) is verified when the server drops
}

#[tokio::test]
async fn gps_drops_a_colon() -> TestResult {
    search_expecting_gps(
        "Transformers: Rescue Bots Academy s01",
        "Transformers Rescue Bots Academy s01",
    )
    .await?;
    search_expecting_gps("a:b", "a b").await
}

#[tokio::test]
async fn gps_drops_a_question_mark() -> TestResult {
    search_expecting_gps(
        "Whose Line Is It Anyway? s01",
        "Whose Line Is It Anyway s01",
    )
    .await
}

#[tokio::test]
async fn gps_deletes_apostrophes_and_spaces_out_other_punctuation() -> TestResult {
    search_expecting_gps(
        "Grey's Anatomy & \"S.W.A.T.\" - x",
        "Greys Anatomy S W A T x",
    )
    .await
}

#[tokio::test]
async fn gps_keeps_unicode_letters_and_deletes_a_curly_apostrophe() -> TestResult {
    search_expecting_gps("Marvel’s Pokémon (2019)", "Marvels Pokémon 2019").await
}

#[tokio::test]
async fn gps_deletes_every_apostrophe_variant() -> TestResult {
    search_expecting_gps("Grey‘s", "Greys").await?;
    search_expecting_gps("Greyʼs", "Greys").await
}

#[tokio::test]
async fn gps_leaves_plain_text_unchanged() -> TestResult {
    search_expecting_gps("dune part two", "dune part two").await
}

#[tokio::test]
async fn an_empty_or_blank_body_is_a_parse_error_that_says_empty() -> TestResult {
    for body in ["", "  \n\t "] {
        let err = search_status_body(200, body).await?;
        assert!(
            matches!(err, usenaut_core::Error::EasynewsParse { .. }),
            "{body:?}: {err}"
        );
        let shown = err.to_string();
        assert!(
            shown.contains("empty") && !shown.contains("Eof"),
            "{body:?}: {shown}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn scene_episode_move_keeps_dots_without_changing_the_plain_search() -> TestResult {
    let server = MockServer::start().await;
    let text = "rick.and.morty.s01e01";
    for wire in [text, "rick and morty s01e01"] {
        Mock::given(method("GET"))
            .and(path(SEARCH_PATH))
            .and(query_param("gps", wire))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(fixture("search-empty.json")?, "text/html"),
            )
            .expect(1)
            .mount(&server)
            .await;
    }
    let client = client(&server, Arc::default())?;
    client
        .search(&SearchQuery::scene_episode(text, FileType::Video))
        .await?;
    client
        .search(&SearchQuery::new(text, FileType::Video))
        .await?;
    Ok(())
}
