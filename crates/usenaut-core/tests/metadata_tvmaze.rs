//! Acceptance tests for G-10, the TVmaze client: recorded responses served by wiremock.
//! Nothing here reaches the real api.tvmaze.com.

use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use usenaut_core::error::Error as CoreError;
use usenaut_core::metadata::tvmaze::Tvmaze;
use usenaut_core::metadata::{Calendar, Date, MetadataProvider};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;

/// 1 MiB, the most of a response that is read.
const MIB: usize = 1024 * 1024;

struct Today(Date);

impl Calendar for Today {
    fn today(&self) -> Date {
        self.0
    }
}

const DEC_9: Date = Date {
    year: 2026,
    month: 12,
    day: 9,
};

fn fixture(name: &str) -> Result<String, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/get/fixtures/tvmaze")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

fn json_body(text: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(text, "application/json")
}

async fn serve_search(server: &MockServer, q: &str, body: String) {
    Mock::given(method("GET"))
        .and(path("/search/shows"))
        .and(query_param("q", q))
        .respond_with(json_body(body))
        .mount(server)
        .await;
}

async fn serve_episodes(server: &MockServer, id: u32, body: String) {
    Mock::given(method("GET"))
        .and(path(format!("/shows/{id}/episodes")))
        .respond_with(json_body(body))
        .mount(server)
        .await;
}

fn tvmaze(server: &MockServer) -> Result<Tvmaze, Box<dyn Error>> {
    Ok(Tvmaze::new(&server.uri(), Arc::new(Today(DEC_9)))?)
}

/// A search body: `(id, name, score, premiered)` per show, in the order given.
fn search_body(shows: &[(u32, &str, f64, Option<&str>)]) -> String {
    let results: Vec<_> = shows
        .iter()
        .map(|(id, name, score, premiered)| {
            json!({"score": score, "show": {
                "id": id, "name": name, "premiered": premiered, "status": "Ended"}})
        })
        .collect();
    json!(results).to_string()
}

fn no_url_in(err: &CoreError, server: &MockServer) -> bool {
    let text = format!("{err} {err:?}");
    let uri = server.uri();
    let port = uri.rsplit(':').next().unwrap_or_default();
    !text.contains(&uri) && !text.contains("127.0.0.1") && !text.contains(port)
}

#[tokio::test]
async fn babylon_5_resolves_to_the_1993_series_not_the_reboot() -> TestResult {
    let server = MockServer::start().await;
    serve_search(&server, "babylon 5", fixture("search-babylon-5.json")?).await;
    let shows = tvmaze(&server)?.find_show("babylon 5", None).await?;
    let first = shows.first().ok_or("no match")?;
    assert_eq!(first.tvmaze_id, 475);
    assert_eq!(first.name, "Babylon 5");
    assert_eq!(first.premiered_year, Some(1993));
    assert_eq!(first.status, "Ended");
    // The reboot is still there, after it, with no premiere.
    let reboot = shows
        .iter()
        .find(|s| s.tvmaze_id == 57926)
        .ok_or("no reboot")?;
    assert_eq!(reboot.premiered_year, None);
    Ok(())
}

#[tokio::test]
async fn the_bear_resolves_ahead_of_bj_and_the_bear() -> TestResult {
    let server = MockServer::start().await;
    serve_search(&server, "the bear", fixture("search-the-bear.json")?).await;
    let shows = tvmaze(&server)?.find_show("the bear", None).await?;
    let first = shows.first().ok_or("no match")?;
    assert_eq!(first.tvmaze_id, 54198);
    assert_eq!(first.name, "The Bear");
    assert_eq!(first.premiered_year, Some(2022));
    let bj = shows.iter().position(|s| s.name == "BJ and the Bear");
    assert!(bj.is_some_and(|i| i > 0), "{bj:?}");
    Ok(())
}

#[tokio::test]
async fn scores_within_a_hundredth_are_broken_by_the_requests_year_whichever_is_first() -> TestResult
{
    for listed in [
        [
            (1, "Show", 1.20, Some("1993-01-01")),
            (2, "Show", 1.195, Some("2005-05-05")),
        ],
        [
            (2, "Show", 1.20, Some("2005-05-05")),
            (1, "Show", 1.195, Some("1993-01-01")),
        ],
    ] {
        let server = MockServer::start().await;
        serve_search(&server, "show", search_body(&listed)).await;
        let t = tvmaze(&server)?;
        let in_1993 = t.find_show("show", Some(1993)).await?;
        assert_eq!(in_1993.first().map(|s| s.tvmaze_id), Some(1), "{listed:?}");
        let in_2005 = t.find_show("show", Some(2005)).await?;
        assert_eq!(in_2005.first().map(|s| s.tvmaze_id), Some(2), "{listed:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_premiered_show_beats_an_unpremiered_one_within_a_hundredth_but_not_beyond() -> TestResult
{
    let server = MockServer::start().await;
    serve_search(
        &server,
        "x",
        search_body(&[
            (1, "X", 1.30, None),
            (2, "X", 1.295, Some("2000-01-01")),
            (3, "X", 1.10, Some("2001-01-01")),
        ]),
    )
    .await;
    let shows = tvmaze(&server)?.find_show("x", None).await?;
    let ids: Vec<u32> = shows.iter().map(|s| s.tvmaze_id).collect();
    assert_eq!(ids, [2, 1, 3]);
    Ok(())
}

#[tokio::test]
async fn the_search_asks_for_the_title_as_typed() -> TestResult {
    let server = MockServer::start().await;
    serve_search(&server, "babylon 5", "[]".to_owned()).await;
    let shows = tvmaze(&server)?.find_show("babylon 5", None).await?;
    assert!(shows.is_empty());
    assert_eq!(server.received_requests().await.map_or(0, |r| r.len()), 1);
    Ok(())
}

#[tokio::test]
async fn episode_counts_per_season_come_from_the_recorded_lists() -> TestResult {
    let server = MockServer::start().await;
    serve_episodes(&server, 475, fixture("show-475-episodes.json")?).await;
    serve_episodes(&server, 54198, fixture("show-54198-episodes.json")?).await;
    let t = tvmaze(&server)?;
    let b5 = t.episodes(475, 5).await?;
    assert_eq!(b5.len(), 22);
    assert!(b5.iter().all(|e| e.season == 5));
    let bear = t.episodes(54198, 2).await?;
    assert_eq!(bear.len(), 10);
    let first = b5.first().ok_or("empty")?;
    assert_eq!(first.number, 1);
    assert!(first.airdate.is_some());
    Ok(())
}

#[tokio::test]
async fn seasons_and_the_latest_aired_season_follow_the_calendar() -> TestResult {
    let server = MockServer::start().await;
    serve_episodes(&server, 475, fixture("show-475-episodes.json")?).await;
    let t = tvmaze(&server)?;
    assert_eq!(t.seasons(475).await?, [1, 2, 3, 4, 5]);
    assert_eq!(t.latest_aired_season(475).await?, Some(5));
    Ok(())
}

#[tokio::test]
async fn an_episode_is_aired_only_with_an_airdate_on_or_before_today() -> TestResult {
    let server = MockServer::start().await;
    let body = json!([
        {"season": 1, "number": 1, "name": "A", "airdate": "2026-12-08", "runtime": 60},
        {"season": 1, "number": 2, "name": "B", "airdate": "2026-12-09"},
        {"season": 1, "number": 3, "name": "C", "airdate": "2026-12-10"},
        {"season": 1, "number": 4, "name": "D", "airdate": ""},
        {"season": 1, "number": 5, "name": "E", "airdate": null},
        {"season": 2, "number": 1, "name": "F", "airdate": "2027-01-01"},
    ]);
    serve_episodes(&server, 7, body.to_string()).await;
    let t = tvmaze(&server)?;
    let eps = t.episodes(7, 1).await?;
    let aired: Vec<bool> = eps.iter().map(|e| e.aired).collect();
    assert_eq!(aired, [true, true, false, false, false]);
    assert_eq!(eps[0].runtime_mins, Some(60));
    assert_eq!(
        eps[2].airdate,
        Some(Date {
            year: 2026,
            month: 12,
            day: 10
        })
    );
    assert_eq!(eps[3].airdate, None);
    assert_eq!(eps[4].airdate, None);
    // Season 2 has only an unaired episode.
    assert_eq!(t.seasons(7).await?, [1]);
    assert_eq!(t.latest_aired_season(7).await?, Some(1));
    Ok(())
}

#[tokio::test]
async fn a_show_with_nothing_aired_has_no_latest_season() -> TestResult {
    let server = MockServer::start().await;
    let body = json!([{"season": 1, "number": 1, "name": "A", "airdate": "2030-01-01"}]);
    serve_episodes(&server, 8, body.to_string()).await;
    let t = tvmaze(&server)?;
    assert_eq!(t.latest_aired_season(8).await?, None);
    assert!(t.seasons(8).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn seasons_and_episodes_share_one_fetch_of_the_episode_list() -> TestResult {
    let server = MockServer::start().await;
    serve_search(&server, "babylon 5", fixture("search-babylon-5.json")?).await;
    serve_episodes(&server, 475, fixture("show-475-episodes.json")?).await;
    let t = tvmaze(&server)?;
    t.find_show("babylon 5", None).await?;
    t.seasons(475).await?;
    t.episodes(475, 3).await?;
    t.latest_aired_season(475).await?;
    let requests = server.received_requests().await.ok_or("not recording")?;
    assert_eq!(requests.len(), 2, "one search, one episode list");
    Ok(())
}

#[tokio::test]
async fn a_body_over_one_mib_is_an_error_without_the_url() -> TestResult {
    let server = MockServer::start().await;
    let filler = "x".repeat(MIB + 1);
    serve_search(&server, "big", json!([{"pad": filler}]).to_string()).await;
    serve_episodes(&server, 9, json!([{"pad": filler}]).to_string()).await;
    let t = tvmaze(&server)?;
    let err = t.find_show("big", None).await.err().ok_or("no error")?;
    assert!(matches!(err, CoreError::Metadata { .. }), "{err:?}");
    assert!(no_url_in(&err, &server), "{err}");
    let err = t.seasons(9).await.err().ok_or("no error")?;
    assert!(matches!(err, CoreError::Metadata { .. }), "{err:?}");
    assert!(no_url_in(&err, &server), "{err}");
    Ok(())
}

#[tokio::test]
async fn a_body_of_exactly_one_mib_is_still_read() -> TestResult {
    let server = MockServer::start().await;
    let wrap = |pad: &str| format!(r#"[{{"score":1,"show":{{"id":1,"name":"{pad}"}}}}]"#);
    let pad = "x".repeat(MIB - wrap("").len());
    let body = wrap(&pad);
    assert_eq!(body.len(), MIB);
    serve_search(&server, "edge", body).await;
    let shows = tvmaze(&server)?.find_show("edge", None).await?;
    assert_eq!(shows.first().map(|s| s.name.len()), Some(pad.len()));
    Ok(())
}

#[tokio::test]
async fn a_server_that_never_answers_times_out_without_the_url() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(json_body("[]".to_owned()).set_delay(Duration::from_secs(30)))
        .mount(&server)
        .await;
    let t = Tvmaze::with_timeouts(
        &server.uri(),
        Arc::new(Today(DEC_9)),
        Duration::from_millis(200),
        Duration::from_millis(500),
    )?;
    let began = std::time::Instant::now();
    let err = t.find_show("slow", None).await.err().ok_or("no error")?;
    assert!(began.elapsed() < Duration::from_secs(10));
    assert!(matches!(err, CoreError::Metadata { .. }), "{err:?}");
    assert!(no_url_in(&err, &server), "{err}");
    Ok(())
}

#[tokio::test]
async fn a_refused_connection_is_an_error_without_the_url() -> TestResult {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let uri = format!("http://{}", listener.local_addr()?);
    drop(listener);
    let t = Tvmaze::new(&uri, Arc::new(Today(DEC_9)))?;
    let err = t.find_show("x", None).await.err().ok_or("no error")?;
    assert!(matches!(err, CoreError::Metadata { .. }), "{err:?}");
    let text = format!("{err} {err:?}");
    assert!(!text.contains("127.0.0.1"), "{text}");
    Ok(())
}

#[tokio::test]
async fn an_http_error_or_a_body_that_is_not_json_is_an_error_without_the_url() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/shows"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    serve_episodes(&server, 5, "<html>not json</html>".to_owned()).await;
    let t = tvmaze(&server)?;
    let err = t.find_show("x", None).await.err().ok_or("no error")?;
    assert!(matches!(err, CoreError::Metadata { .. }), "{err:?}");
    assert!(no_url_in(&err, &server), "{err}");
    let err = t.episodes(5, 1).await.err().ok_or("no error")?;
    assert!(matches!(err, CoreError::Metadata { .. }), "{err:?}");
    assert!(no_url_in(&err, &server), "{err}");
    Ok(())
}

#[test]
fn a_base_url_that_is_not_http_is_refused() {
    for bad in ["", "not a url", "ftp://x"] {
        assert!(Tvmaze::new(bad, Arc::new(Today(DEC_9))).is_err(), "{bad:?}");
    }
}

#[tokio::test]
async fn other_names_keep_latin_in_file_order_and_skip_the_canonical_name() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/shows/216/akas"))
        .respond_with(json_body(fixture("show-216-akas-mixed.json")?))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(
        tvmaze(&server)?.other_names(216, "Rick and Morty").await?,
        ["Rick and Morty US", "Rick et Morté"]
    );
    Ok(())
}
