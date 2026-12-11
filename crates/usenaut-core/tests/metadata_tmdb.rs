//! Acceptance tests for G-08, the TMDB client: synthetic and captured responses served by
//! wiremock. Nothing here reaches the real api.themoviedb.org.

use std::error::Error;
use std::path::PathBuf;

use serde_json::json;
use usenaut_core::config::Config;
use usenaut_core::error::Error as CoreError;
use usenaut_core::get::{Deps, DownloadOverrides};
use usenaut_core::metadata::MetadataProvider;
use usenaut_core::metadata::tmdb::{Tmdb, TmdbSetup};
use usenaut_core::secrets::{EasynewsCredentials, Secret};
use wiremock::matchers::{method, path, path_regex, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

type TestResult = Result<(), Box<dyn Error>>;

const SENTINEL: &str = "TMDBKEY-SENTINEL-9f3a";

fn fixture(name: &str) -> Result<String, Box<dyn Error>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tmdb")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

fn json_body(text: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(text, "application/json")
}

fn tmdb(server: &MockServer, key: &str) -> Result<Tmdb, Box<dyn Error>> {
    Tmdb::new(&format!("{}/3", server.uri()), Some(Secret::new(key)))
        .map_err(|e| format!("{e:?}").into())
}

/// `Dune` (2021, 50), `Dune` (1984, 20) and `Dune: Part Two` (2024, 90) for the query `dune`.
async fn serve_dune_search(server: &MockServer) {
    let hit = |id: u32, title: &str, date: &str, popularity: f64| {
        json!({"id": id, "title": title, "original_title": title,
               "release_date": date, "popularity": popularity})
    };
    let body = json!({"page": 1, "total_results": 3, "results": [
        hit(10, "Dune", "2021-09-15", 50.0),
        hit(11, "Dune", "1984-12-14", 20.0),
        hit(12, "Dune: Part Two", "2024-02-27", 90.0),
    ]});
    Mock::given(method("GET"))
        .and(path("/3/search/movie"))
        .and(query_param("query", "dune"))
        .respond_with(json_body(body.to_string()))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/3/movie/[0-9]+$"))
        .respond_with(json_body(json!({"id": 1, "runtime": 155}).to_string()))
        .mount(server)
        .await;
}

async fn first_of(
    server: &MockServer,
    title: &str,
    year: Option<u16>,
) -> Result<(String, Option<u16>), Box<dyn Error>> {
    let found = tmdb(server, "k")?
        .find_movie(title, year)
        .await?
        .ok_or("the provider looks up no movies")?;
    let first = found.first().ok_or("no match")?;
    Ok((first.title.clone(), first.year))
}

#[tokio::test]
async fn an_exact_title_outranks_a_closer_year() -> TestResult {
    let server = MockServer::start().await;
    serve_dune_search(&server).await;
    let first = first_of(&server, "dune", Some(2024)).await?;
    assert_eq!(first, ("Dune".to_owned(), Some(2021)));
    Ok(())
}

#[tokio::test]
async fn among_exact_titles_the_closest_year_wins() -> TestResult {
    let server = MockServer::start().await;
    serve_dune_search(&server).await;
    let first = first_of(&server, "dune", Some(1985)).await?;
    assert_eq!(first, ("Dune".to_owned(), Some(1984)));
    Ok(())
}

#[tokio::test]
async fn among_exact_titles_with_no_year_the_most_popular_wins() -> TestResult {
    let server = MockServer::start().await;
    serve_dune_search(&server).await;
    let first = first_of(&server, "dune", None).await?;
    assert_eq!(first, ("Dune".to_owned(), Some(2021)));
    Ok(())
}

#[tokio::test]
async fn only_the_first_match_has_a_runtime_and_the_whole_list_is_ordered() -> TestResult {
    let server = MockServer::start().await;
    serve_dune_search(&server).await;
    let found = tmdb(&server, "k")?
        .find_movie("dune", None)
        .await?
        .ok_or("no lookup")?;
    let titles: Vec<_> = found.iter().map(|m| (m.title.as_str(), m.year)).collect();
    assert_eq!(
        titles,
        [
            ("Dune", Some(2021)),
            ("Dune", Some(1984)),
            ("Dune: Part Two", Some(2024))
        ]
    );
    assert_eq!(found[0].runtime_mins, Some(155));
    assert!(found[1..].iter().all(|m| m.runtime_mins.is_none()));
    Ok(())
}

#[tokio::test]
async fn no_request_carries_a_year_filter() -> TestResult {
    let server = MockServer::start().await;
    serve_dune_search(&server).await;
    first_of(&server, "dune", Some(2024)).await?;
    let requests = server
        .received_requests()
        .await
        .ok_or("requests are not recorded")?;
    assert!(requests.len() >= 2, "a search and a runtime lookup");
    for request in &requests {
        let names: Vec<String> = request
            .url
            .query_pairs()
            .map(|(k, _)| k.into_owned())
            .collect();
        assert!(
            !names
                .iter()
                .any(|n| n == "year" || n == "primary_release_year"),
            "{names:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn dune_part_two_resolves_with_the_captured_runtime() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/3/search/movie"))
        .and(query_param("query", "dune part two"))
        .respond_with(json_body(fixture("search-dune-part-two.json")?))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/3/movie/693134"))
        .respond_with(json_body(fixture("movie-693134.json")?))
        .mount(&server)
        .await;
    let found = tmdb(&server, "k")?
        .find_movie("dune part two", None)
        .await?
        .ok_or("no lookup")?;
    let first = found.first().ok_or("no match")?;
    assert_eq!(first.tmdb_id, 693_134);
    assert_eq!(first.title, "Dune: Part Two");
    assert_eq!(first.year, Some(2024));
    assert_eq!(first.runtime_mins, Some(167));
    Ok(())
}

#[tokio::test]
async fn a_title_tmdb_does_not_know_is_an_empty_list() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/3/search/movie"))
        .respond_with(json_body(
            json!({"page": 1, "results": [], "total_results": 0}).to_string(),
        ))
        .mount(&server)
        .await;
    let found = tmdb(&server, "k")?
        .find_movie("dune prat two", None)
        .await?;
    assert_eq!(found, Some(vec![]));
    Ok(())
}

#[test]
fn no_key_is_not_configured() {
    let made = Tmdb::new("http://127.0.0.1:1/3", None);
    assert!(matches!(made, Err(TmdbSetup::NotConfigured)), "{made:?}");
}

#[tokio::test]
async fn the_key_never_shows_in_a_match_an_error_or_a_debug() -> TestResult {
    let server = MockServer::start().await;
    serve_dune_search(&server).await;
    let client = tmdb(&server, SENTINEL)?;
    assert!(!format!("{client:?}").contains(SENTINEL));
    let found = client.find_movie("dune", None).await?;
    assert!(!format!("{found:?}").contains(SENTINEL));
    // The key was sent, as TMDB wants it.
    let requests = server.received_requests().await.ok_or("not recorded")?;
    assert!(requests.iter().all(|r| {
        r.url
            .query_pairs()
            .any(|(k, v)| k == "api_key" && v == SENTINEL)
    }));

    // Every way a call can fail.
    let down = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&down)
        .await;
    let garbled = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(json_body("not json".to_owned()))
        .mount(&garbled)
        .await;
    let gone = MockServer::start().await;
    let gone_uri = gone.uri();
    drop(gone);
    let tmdbs = [
        Tmdb::new(&format!("{}/3", down.uri()), Some(Secret::new(SENTINEL))),
        Tmdb::new(&format!("{}/3", garbled.uri()), Some(Secret::new(SENTINEL))),
        Tmdb::new(&format!("{gone_uri}/3"), Some(Secret::new(SENTINEL))),
    ];
    for made in tmdbs {
        let client = made.map_err(|e| format!("{e:?}"))?;
        let err = client
            .find_movie("dune", None)
            .await
            .err()
            .ok_or("a failing server answered")?;
        assert!(matches!(err, CoreError::Metadata { .. }), "{err:?}");
        let shown = format!("{err} / {err:?}");
        assert!(!shown.contains(SENTINEL), "{shown}");
        assert!(!shown.contains("api_key"), "{shown}");
    }
    Ok(())
}

#[tokio::test]
async fn the_tv_methods_are_not_tmdbs_to_answer() -> TestResult {
    let server = MockServer::start().await;
    let client = tmdb(&server, "k")?;
    assert!(matches!(
        client.find_show("x", None).await,
        Err(CoreError::Metadata { .. })
    ));
    assert!(matches!(
        client.seasons(1).await,
        Err(CoreError::Metadata { .. })
    ));
    assert!(matches!(
        client.episodes(1, 1).await,
        Err(CoreError::Metadata { .. })
    ));
    assert!(matches!(
        client.latest_aired_season(1).await,
        Err(CoreError::Metadata { .. })
    ));
    Ok(())
}

/// 1 MiB, the most of a response that is read.
const MIB: usize = 1024 * 1024;

#[tokio::test]
async fn a_body_over_one_mib_is_refused_and_one_of_exactly_one_mib_is_read() -> TestResult {
    let wrap = |pad: &str| format!(r#"{{"results":[],"pad":"{pad}"}}"#);
    let exact = wrap(&"x".repeat(MIB - wrap("").len()));
    assert_eq!(exact.len(), MIB);
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(query_param("query", "edge"))
        .respond_with(json_body(exact))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(query_param("query", "big"))
        .respond_with(json_body(wrap(&"x".repeat(MIB))))
        .mount(&server)
        .await;
    let client = tmdb(&server, SENTINEL)?;
    assert_eq!(client.find_movie("edge", None).await?, Some(vec![]));
    let err = client
        .find_movie("big", None)
        .await
        .err()
        .ok_or("an oversized body was read")?;
    assert!(matches!(err, CoreError::Metadata { .. }), "{err:?}");
    Ok(())
}

#[tokio::test]
async fn a_title_matches_through_its_original_title_and_an_unknown_runtime_is_none() -> TestResult {
    let server = MockServer::start().await;
    let hit = |id: u32, title: &str, original: &str, popularity: f64| {
        json!({"id": id, "title": title, "original_title": original,
               "release_date": "2000-01-01", "popularity": popularity})
    };
    Mock::given(method("GET"))
        .and(path("/3/search/movie"))
        .respond_with(json_body(
            json!({"results": [
                hit(1, "Dune Mega Edition", "Dune Mega Edition", 100.0),
                hit(2, "Foreign Name", "Dune", 1.0),
            ]})
            .to_string(),
        ))
        .mount(&server)
        .await;
    // TMDB writes 0 for a runtime it does not know.
    Mock::given(method("GET"))
        .and(path("/3/movie/2"))
        .respond_with(json_body(json!({"id": 2, "runtime": 0}).to_string()))
        .mount(&server)
        .await;
    let found = tmdb(&server, "k")?
        .find_movie("dune", None)
        .await?
        .ok_or("no lookup")?;
    let first = found.first().ok_or("no match")?;
    assert_eq!(first.tmdb_id, 2, "the original title is the exact match");
    assert_eq!(first.runtime_mins, None);
    Ok(())
}

fn production(server: &MockServer, tmdb_key: Option<&str>) -> Result<Deps, Box<dyn Error>> {
    let config = Config::from_toml_str(&format!(
        "[metadata]\ntvmaze_base_url = \"{0}\"\ntmdb_base_url = \"{0}/3\"\n",
        server.uri()
    ))?;
    let credentials = EasynewsCredentials {
        username: "u".to_owned(),
        password: Secret::new("p"),
    };
    Ok(Deps::production(
        &config,
        &credentials,
        tmdb_key.map(Secret::new),
        PathBuf::new(),
        DownloadOverrides::default(),
        None,
    )?)
}

#[tokio::test]
async fn production_asks_tvmaze_about_shows_and_tmdb_about_films() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/shows"))
        .respond_with(json_body(
            json!([{"score": 1.0, "show": {"id": 7, "name": "Some Show",
                "premiered": "2000-01-01", "status": "Ended"}}])
            .to_string(),
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/shows/7/episodes"))
        .respond_with(json_body(
            json!([{"season": 2, "number": 1, "name": "Pilot",
                "airdate": "2000-01-01", "runtime": 30}])
            .to_string(),
        ))
        .mount(&server)
        .await;
    serve_dune_search(&server).await;

    let deps = production(&server, Some("k"))?;
    let shows = deps.metadata.find_show("some show", None).await?;
    assert_eq!(shows.first().map(|s| s.name.as_str()), Some("Some Show"));
    assert_eq!(deps.metadata.episodes(7, 2).await?.len(), 1);
    assert_eq!(deps.metadata.seasons(7).await?, [2]);
    assert_eq!(deps.metadata.latest_aired_season(7).await?, Some(2));
    let films = deps.metadata.find_movie("dune", None).await?;
    assert_eq!(
        films.and_then(|f| f.first().map(|m| m.year)),
        Some(Some(2021))
    );

    // No key: films are unavailable, shows are not.
    let deps = production(&server, None)?;
    assert!(matches!(
        deps.metadata.find_movie("dune", None).await,
        Err(CoreError::Metadata { .. })
    ));
    assert_eq!(deps.metadata.seasons(7).await?, [2]);
    Ok(())
}

#[test]
fn production_reports_a_bad_tmdb_base_url() -> TestResult {
    let mut config = Config::from_toml_str("")?;
    config.metadata.tmdb_base_url = "ftp://nowhere".to_owned();
    let credentials = EasynewsCredentials {
        username: "u".to_owned(),
        password: Secret::new("p"),
    };
    let made = Deps::production(
        &config,
        &credentials,
        Some(Secret::new("k")),
        PathBuf::new(),
        DownloadOverrides::default(),
        None,
    );
    assert!(matches!(made, Err(CoreError::Invalid { .. })));
    // Without a key the URL is never used.
    let made = Deps::production(
        &config,
        &credentials,
        None,
        PathBuf::new(),
        DownloadOverrides::default(),
        None,
    );
    assert!(made.is_ok());
    Ok(())
}
