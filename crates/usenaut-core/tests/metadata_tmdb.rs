//! Acceptance tests for G-08, the TMDB client: synthetic and captured responses served by
//! wiremock. Nothing here reaches the real api.themoviedb.org.

use std::error::Error;
use std::sync::Arc;
use usenaut_core::metadata::{Calendar, Date};
struct Fixed;
impl Calendar for Fixed {
    fn today(&self) -> Date {
        Date {
            year: 2026,
            month: 12,
            day: 15,
        }
    }
}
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
    Tmdb::new(
        &format!("{}/3", server.uri()),
        Some(Secret::new(key)),
        Arc::new(Fixed),
    )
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
    let made = Tmdb::new("http://127.0.0.1:1/3", None, Arc::new(Fixed));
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
        Tmdb::new(
            &format!("{}/3", down.uri()),
            Some(Secret::new(SENTINEL)),
            Arc::new(Fixed),
        ),
        Tmdb::new(
            &format!("{}/3", garbled.uri()),
            Some(Secret::new(SENTINEL)),
            Arc::new(Fixed),
        ),
        Tmdb::new(
            &format!("{gone_uri}/3"),
            Some(Secret::new(SENTINEL)),
            Arc::new(Fixed),
        ),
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

// ---- HTF-02: film facts ----------------------------------------------------------------------

/// Serves the captured `movie/8373` (with its appended keys) and `collection/8650`.
async fn serve_transformers(server: &MockServer) -> TestResult {
    Mock::given(method("GET"))
        .and(path("/3/movie/8373"))
        .respond_with(json_body(fixture("movie-8373.json")?))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/3/collection/8650"))
        .respond_with(json_body(fixture("collection-8650.json")?))
        .mount(server)
        .await;
    Ok(())
}

#[tokio::test]
async fn film_facts_for_the_captured_film_read_every_fact() -> TestResult {
    let server = MockServer::start().await;
    serve_transformers(&server).await?;
    let facts = tmdb(&server, "k")?
        .film_facts(8373)
        .await?
        .ok_or("the provider looks up no films")?;
    assert_eq!(facts.tmdb_id, 8373);
    assert_eq!(facts.title, "Transformers: Revenge of the Fallen");
    assert_eq!(facts.year, Some(2009));
    assert_eq!(facts.runtime_mins, Some(150));
    assert_eq!(facts.imdb_id.as_deref(), Some("tt1055369"));
    assert_eq!(facts.original_title, "Transformers: Revenge of the Fallen");
    assert_eq!(facts.original_language, "en");
    assert_eq!(facts.alternative_titles.len(), 27);
    assert!(
        facts
            .alternative_titles
            .iter()
            .any(|t| t.country == "US" && t.title == "Transformers 2"),
        "{:?}",
        facts.alternative_titles
    );
    let collection: Vec<_> = facts
        .collection
        .iter()
        .map(|(title, year)| (title.as_str(), *year))
        .collect();
    assert_eq!(collection.len(), 5, "{collection:?}");
    assert_eq!(
        collection[1],
        ("Transformers: Revenge of the Fallen", Some(2009))
    );
    assert_eq!(collection[0], ("Transformers", Some(2007)));
    Ok(())
}

#[tokio::test]
async fn film_facts_ask_for_the_alternative_titles_and_external_ids_in_one_call() -> TestResult {
    let server = MockServer::start().await;
    serve_transformers(&server).await?;
    tmdb(&server, "k")?.film_facts(8373).await?;
    let requests = server
        .received_requests()
        .await
        .ok_or("requests are not recorded")?;
    let movie: Vec<_> = requests
        .iter()
        .filter(|r| r.url.path() == "/3/movie/8373")
        .collect();
    assert_eq!(movie.len(), 1, "one movie call");
    let appended = movie[0]
        .url
        .query_pairs()
        .find(|(k, _)| k == "append_to_response")
        .map(|(_, v)| v.into_owned())
        .ok_or("no append_to_response")?;
    assert_eq!(appended, "alternative_titles,external_ids");
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.url.path() == "/3/collection/8650")
            .count(),
        1
    );
    Ok(())
}

#[tokio::test]
async fn a_film_with_no_alternative_titles_key_and_a_missing_collection_is_not_an_error()
-> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/3/movie/693134"))
        .respond_with(json_body(fixture("movie-693134.json")?))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/3/collection/726871"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let facts = tmdb(&server, "k")?
        .film_facts(693134)
        .await?
        .ok_or("the provider looks up no films")?;
    assert!(facts.alternative_titles.is_empty(), "{facts:?}");
    assert!(facts.collection.is_empty(), "{facts:?}");
    assert_eq!(facts.imdb_id, None, "no external_ids key");
    assert_eq!(facts.title, "Dune: Part Two");
    assert_eq!(facts.runtime_mins, Some(167));
    Ok(())
}

#[tokio::test]
async fn the_key_never_shows_in_a_facts_error_or_debug() -> TestResult {
    let server = MockServer::start().await;
    serve_transformers(&server).await?;
    let provider = tmdb(&server, SENTINEL)?;
    let facts = provider.film_facts(8373).await?;
    let shown = format!("{facts:?} {provider:?}");
    assert!(!shown.contains(SENTINEL), "{shown}");
    let broken = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&broken)
        .await;
    let err = tmdb(&broken, SENTINEL)?
        .film_facts(8373)
        .await
        .err()
        .ok_or("an error was wanted")?;
    let shown = format!("{err} {err:?}");
    assert!(!shown.contains(SENTINEL), "{shown}");
    assert!(shown.contains("500"), "{shown}");
    Ok(())
}

#[tokio::test]
async fn a_collection_is_in_release_order_and_an_unknown_runtime_is_none() -> TestResult {
    let server = MockServer::start().await;
    let movie = json!({"id": 5, "title": "Second", "original_title": "Second",
        "original_language": "en", "release_date": "2009-01-01", "runtime": 0,
        "belongs_to_collection": {"id": 9},
        "external_ids": {"imdb_id": ""}, "alternative_titles": {"titles": [
            {"iso_3166_1": "US", "title": "  "}, {"iso_3166_1": "US", "title": "Two"}]}});
    Mock::given(method("GET"))
        .and(path("/3/movie/5"))
        .respond_with(json_body(movie.to_string()))
        .mount(&server)
        .await;
    let collection = json!({"parts": [
        {"title": "Third", "release_date": "2011-01-01"},
        {"title": "Undated", "release_date": ""},
        {"title": "First", "release_date": "2007-01-01"},
        {"title": " ", "release_date": "2008-01-01"},
        {"title": "Second", "release_date": "2009-01-01"}]});
    Mock::given(method("GET"))
        .and(path("/3/collection/9"))
        .respond_with(json_body(collection.to_string()))
        .mount(&server)
        .await;
    let facts = tmdb(&server, "k")?.film_facts(5).await?.ok_or("no facts")?;
    let titles: Vec<_> = facts
        .collection
        .iter()
        .map(|(t, y)| (t.as_str(), *y))
        .collect();
    assert_eq!(
        titles,
        [
            ("First", Some(2007)),
            ("Second", Some(2009)),
            ("Third", Some(2011)),
            ("Undated", None)
        ]
    );
    assert_eq!(
        facts.runtime_mins, None,
        "TMDB writes 0 for an unknown runtime"
    );
    assert_eq!(facts.imdb_id, None, "an empty id is none");
    let alts: Vec<_> = facts
        .alternative_titles
        .iter()
        .map(|a| a.title.as_str())
        .collect();
    assert_eq!(alts, ["Two"], "a blank title is no title");
    Ok(())
}

#[tokio::test]
async fn release_dates_use_the_injected_calendar() -> TestResult {
    let server = MockServer::start().await;
    let body = json!({"results":[
        {"id":1,"title":"Before","release_date":"2024-02-27"},
        {"id":2,"title":"Empty","release_date":""},
        {"id":3,"title":"Future","release_date":"2099-01-01"},
        {"id":4,"title":"Today","release_date":"2026-12-15"},
        {"id":5,"title":"Missing"}
    ]});
    Mock::given(path("/3/search/movie"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&server)
        .await;
    Mock::given(path_regex(r"^/3/movie/[0-9]+$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"runtime": 100})))
        .mount(&server)
        .await;
    let mut films = tmdb(&server, SENTINEL)?
        .find_movie("example", None)
        .await?
        .ok_or("no provider")?;
    films.sort_by_key(|f| f.tmdb_id);
    assert_eq!(
        films.iter().map(|f| f.released).collect::<Vec<_>>(),
        [true, false, false, true, false]
    );
    Ok(())
}

#[tokio::test]
async fn later_released_exact_hit_gets_its_own_details() -> TestResult {
    use usenaut_core::request::parse_request;
    use usenaut_core::resolve::{Reading, resolve};

    let server = MockServer::start().await;
    let body = json!({"results":[
        {"id":1,"title":"Example","release_date":"2099-01-01","popularity":99.0},
        {"id":2,"title":"Example","release_date":"2024-02-27","popularity":1.0}
    ]});
    Mock::given(path("/3/search/movie"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/3/movie/2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"runtime": 123})))
        .expect(1)
        .mount(&server)
        .await;
    let classified = resolve(&parse_request("example"), &tmdb(&server, SENTINEL)?).await;
    let Reading::Film { film } = classified.reading else {
        return Err("did not choose the released film".into());
    };
    assert_eq!((film.tmdb_id, film.runtime_mins), (2, Some(123)));
    Ok(())
}

#[tokio::test]
async fn direct_ladder_uses_the_same_film_as_the_runtime_lookup() -> TestResult {
    use usenaut_core::{ladder::lookup_film, request::parse_request};

    let server = MockServer::start().await;
    let hits = json!({"results":[
        {"id":1,"title":"Example","release_date":"2099-01-01","popularity":99.0},
        {"id":2,"title":"Example","release_date":"2024-02-27","popularity":10.0}
    ]});
    Mock::given(path("/3/search/movie"))
        .and(query_param("query", "example"))
        .respond_with(ResponseTemplate::new(200).set_body_json(hits))
        .expect(1)
        .mount(&server)
        .await;
    for (id, date, runtime) in [(1, "2099-01-01", 60), (2, "2024-02-27", 123)] {
        Mock::given(path(format!("/3/movie/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": id, "title": "Example", "release_date": date, "runtime": runtime
            })))
            .mount(&server)
            .await;
    }
    let provider = tmdb(&server, SENTINEL)?;
    let facts = lookup_film(&provider, None, &parse_request("example"), "example")
        .await?
        .ok_or("no facts")?;
    assert_eq!(
        (facts.tmdb_id, facts.year, facts.runtime_mins),
        (2, Some(2024), Some(123))
    );
    let calls = server.received_requests().await.ok_or("no request log")?;
    assert_eq!(
        calls.iter().map(|call| call.url.path()).collect::<Vec<_>>(),
        ["/3/search/movie", "/3/movie/2", "/3/movie/2"]
    );
    Ok(())
}
