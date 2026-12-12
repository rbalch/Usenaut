//! Acceptance tests for HTF-05: the NZBGeek client and the NZB reader, against the captured
//! fixtures and wiremock. Nothing here reaches the real NZBGeek.

use std::error::Error as StdError;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use usenaut_core::easynews::{SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::Error;
use usenaut_core::indexer::{
    Indexer, IndexerRelease, Newznab, PostedFile, easynews_match, exact_rows, parse_nzb,
};
use usenaut_core::secrets::Secret;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

type TestResult = std::result::Result<(), Box<dyn StdError>>;

const KEY: &str = "key-SENTINEL-0451";
const FIRST_TITLE: &str =
    "Transformers.Revenge.of.the.Fallen.2009.UHD.BluRay.2160p.DDP.5.1.DV.HDR.x265-hallowed";
const FIRST_GUID: &str = "55f50e68ec0ee40aeb993a730c903fdb";
const PCOK_MAIN: &str = "HBNvLQJagDTSiGjmYZzE66Emwyxjiy6I.mkv";
const PRODJI_MAIN: &str =
    "Transformers.Revenge.of.the.Fallen.2009.BluRay.1080p.DTS.x264-PRoDJi.mkv";
const BAD_KEY_TEXT: &str = "NZBGeek refused the API key (Account Flagged - Logon To View Reason)";

fn fixture(name: &str) -> std::result::Result<String, Box<dyn StdError>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/nzbgeek")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

fn xml(body: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "application/xml")
}

/// A client with no throttle, so tests do not wait a second between calls.
fn client(server: &MockServer) -> std::result::Result<Newznab, Box<dyn StdError>> {
    Ok(Newznab::with_min_gap(
        &server.uri(),
        Secret::new(KEY),
        Duration::ZERO,
    )?)
}

async fn serve(body: String) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api"))
        .respond_with(xml(body))
        .mount(&server)
        .await;
    server
}

async fn releases(file: &str) -> std::result::Result<Vec<IndexerRelease>, Box<dyn StdError>> {
    let server = serve(fixture(file)?).await;
    Ok(client(&server)?.movie_by_imdb("tt1055369").await?)
}

fn nzb(name: &str) -> std::result::Result<Vec<PostedFile>, Box<dyn StdError>> {
    Ok(parse_nzb(&fixture(name)?)?)
}

#[tokio::test]
async fn the_imdb_capture_gives_100_releases_the_first_the_hallowed_2160p() -> TestResult {
    let found = releases("movie-tt1055369.xml").await?;
    assert_eq!(found.len(), 100);
    assert_eq!(found[0].title, FIRST_TITLE);
    assert_eq!(found[0].size_bytes, 20_616_712_000);
    assert_eq!(found[0].categories, vec![2000, 2040]);
    Ok(())
}

#[tokio::test]
async fn the_guid_is_the_bare_id_never_the_permalink() -> TestResult {
    let found = releases("movie-tt1055369.xml").await?;
    assert_eq!(found[0].guid, FIRST_GUID);
    assert!(
        found
            .iter()
            .all(|r| r.guid.len() == 32 && r.guid.chars().all(|c| c.is_ascii_hexdigit())),
        "every guid is a bare 32-digit id"
    );
    Ok(())
}

#[tokio::test]
async fn the_extended_capture_gives_runtime_languages_imdb_and_the_rest() -> TestResult {
    let found = releases("movie-tt1055369-extended.xml").await?;
    let first = &found[0];
    assert_eq!(first.runtime_mins, Some(149));
    assert!(first.languages.iter().any(|l| l == "English"));
    assert_eq!(first.languages, vec!["English", "Portuguese"]);
    assert_eq!(first.imdb.as_deref(), Some("tt1055369"));
    assert_eq!(first.password, Some(0));
    assert_eq!(first.grabs, Some(1318));
    assert_eq!(
        first.usenetdate.as_deref(),
        Some("Thu, 19 Nov 2026 15:06:37 +0000")
    );
    assert!(
        found.iter().any(|r| r.password == Some(2)),
        "a release flagged with a password is read as 2"
    );
    Ok(())
}

#[tokio::test]
async fn a_release_without_extended_attributes_has_none_of_them() -> TestResult {
    let found = releases("movie-tt1055369.xml").await?;
    let first = &found[0];
    assert_eq!(first.runtime_mins, None);
    assert!(first.languages.is_empty());
    assert_eq!(first.imdb, None);
    assert_eq!(first.password, None);
    assert_eq!(first.grabs, None);
    assert_eq!(first.usenetdate, None);
    Ok(())
}

#[tokio::test]
async fn the_title_capture_parses_too() -> TestResult {
    let server = serve(fixture("movie-q-transformers-revenge-of-the-fallen.xml")?).await;
    let found = client(&server)?
        .movie_by_title("transformers revenge of the fallen")
        .await?;
    assert_eq!(found.len(), 100);
    assert!(!found[0].guid.contains("http"));
    Ok(())
}

#[test]
fn the_pcok_nzb_has_8_files_the_largest_the_mkv() -> TestResult {
    let files = nzb("nzb-a59d15-pcok-1080p.nzb")?;
    assert_eq!(files.len(), 8);
    assert_eq!(files[0].name, PCOK_MAIN);
    assert_eq!(files[0].parts, Some(9342));
    assert_eq!(
        files[0].size_bytes, 6_695_891_573,
        "the subject's yEnc count"
    );
    assert_eq!(files[0].groups, vec!["alt.binaries.movies.mkv"]);
    Ok(())
}

#[test]
fn the_prodji_nzb_has_9_files_the_largest_the_mkv() -> TestResult {
    let files = nzb("nzb-407f2e-prodji-1080p.nzb")?;
    assert_eq!(files.len(), 9);
    assert_eq!(files[0].name, PRODJI_MAIN);
    assert_eq!(files[0].parts, Some(15976));
    Ok(())
}

#[test]
fn the_rar_split_nzb_breaks_the_three_way_tie_by_name() -> TestResult {
    let base = "Some.Film.2011.720p.BluRay.x264-GRP";
    let files = nzb("synthetic-rar-split.nzb")?;
    assert_eq!(files.len(), 7);
    assert_eq!(files[0].name, format!("{base}.part01.rar"));
    assert_eq!(files[1].name, format!("{base}.part02.rar"));
    assert_eq!(files[2].name, format!("{base}.part03.rar"));
    assert_eq!(files[3].name, format!("{base}.part04.rar"));
    assert_eq!(files[0].parts, Some(50));
    assert_eq!(files[3].parts, Some(31));
    assert_eq!(
        files[0].size_bytes, 1_499_000,
        "no yEnc count in the subject: the sum of the segments"
    );
    assert_eq!(files[0].groups, vec!["alt.binaries.movies"]);
    Ok(())
}

#[test]
fn the_odd_subjects_nzb_reads_unquoted_and_countless_subjects() -> TestResult {
    let base = "Show.Name.S02E05.1080p.WEB.h264-GRP";
    let files = nzb("synthetic-tv-odd-subjects.nzb")?;
    assert_eq!(files.len(), 3);
    let main = &files[0];
    assert_eq!(main.name, format!("{base}.mkv"));
    assert_eq!(main.parts, Some(120));
    assert_eq!(
        main.groups,
        vec!["alt.binaries.tv", "alt.binaries.hdtv.x264"]
    );
    let srt = files
        .iter()
        .find(|f| f.name.ends_with(".srt"))
        .ok_or("no srt")?;
    assert_eq!(
        srt.size_bytes, 51_200,
        "the yEnc count beats the segment sum"
    );
    assert_eq!(srt.parts, Some(1));
    let nfo = files
        .iter()
        .find(|f| f.name.ends_with(".nfo"))
        .ok_or("no nfo")?;
    assert_eq!(nfo.name, format!("{base}.nfo"));
    assert_eq!(nfo.parts, None);
    Ok(())
}

#[test]
fn text_that_is_not_an_nzb_is_an_error() {
    assert!(parse_nzb("this is not xml").is_err());
    assert!(parse_nzb("").is_err());
}

#[tokio::test]
async fn files_fetches_t_get_with_the_guid_and_parses_the_nzb() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api"))
        .and(query_param("t", "get"))
        .and(query_param("id", "a59d15cd99030c0b7c3da6e57aa1fbfc"))
        .and(query_param("apikey", KEY))
        .respond_with(xml(fixture("nzb-a59d15-pcok-1080p.nzb")?))
        .expect(1)
        .mount(&server)
        .await;
    let files = client(&server)?
        .files("a59d15cd99030c0b7c3da6e57aa1fbfc")
        .await?;
    assert_eq!(files.len(), 8);
    assert_eq!(files[0].name, PCOK_MAIN);
    Ok(())
}

#[tokio::test]
async fn the_bad_key_document_is_error_107_with_nzbgeeks_words() -> TestResult {
    let server = serve(fixture("error-bad-key.xml")?).await;
    let err = client(&server)?.movie_by_imdb("tt1055369").await;
    assert!(
        matches!(&err, Err(Error::Indexer { code: 107, .. })),
        "{err:?}"
    );
    let text = err.err().map(|e| e.to_string()).unwrap_or_default();
    assert_eq!(text, BAD_KEY_TEXT);
    // The same check guards the NZB route.
    let err = client(&server)?.files("abc").await;
    assert!(
        matches!(&err, Err(Error::Indexer { code: 107, .. })),
        "{err:?}"
    );
    Ok(())
}

#[tokio::test]
async fn other_error_codes_read_nzbgeek_error_code_description() -> TestResult {
    let server = serve(r#"<error code="300" description="No such function"/>"#.to_owned()).await;
    let text = client(&server)?
        .movie_by_title("x")
        .await
        .err()
        .map(|e| e.to_string());
    assert_eq!(text.as_deref(), Some("NZBGeek error 300: No such function"));
    Ok(())
}

#[tokio::test]
async fn every_100_series_code_reads_as_a_refused_key() -> TestResult {
    for code in [100, 101, 105, 199] {
        let server = serve(format!(r#"<error code="{code}" description="nope"/>"#)).await;
        let text = client(&server)?
            .movie_by_title("x")
            .await
            .err()
            .map(|e| e.to_string());
        assert_eq!(
            text.as_deref(),
            Some("NZBGeek refused the API key (nope)"),
            "{code}"
        );
    }
    for code in [99, 200] {
        let server = serve(format!(r#"<error code="{code}" description="nope"/>"#)).await;
        let text = client(&server)?
            .movie_by_title("x")
            .await
            .err()
            .map(|e| e.to_string());
        assert_eq!(text, Some(format!("NZBGeek error {code}: nope")), "{code}");
    }
    Ok(())
}

#[tokio::test]
async fn an_error_document_with_a_control_character_is_shown_without_it() -> TestResult {
    let server = serve("<error code=\"300\" description=\"bad&#10;&#9;thing\"/>".to_owned()).await;
    let text = client(&server)?
        .movie_by_title("x")
        .await
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert_eq!(text, "NZBGeek error 300: bad  thing");
    Ok(())
}

#[tokio::test]
async fn the_imdb_request_carries_imdbid_without_tt_and_the_documented_parameters() -> TestResult {
    let server = serve(fixture("movie-tt1055369.xml")?).await;
    client(&server)?.movie_by_imdb("tt1055369").await?;
    let reqs = server.received_requests().await.ok_or("not recording")?;
    assert_eq!(reqs.len(), 1);
    let url = &reqs[0].url;
    assert_eq!(url.path(), "/api");
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(get("t"), Some("movie"));
    assert_eq!(get("imdbid"), Some("1055369"));
    assert_eq!(get("extended"), Some("1"));
    assert_eq!(get("limit"), Some("100"));
    assert_eq!(get("apikey"), Some(KEY));
    assert!(
        url.query().is_some_and(|q| q.contains("imdbid=1055369")),
        "{url}"
    );
    let ua = reqs[0]
        .headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(ua.starts_with("usenaut/"), "{ua}");
    Ok(())
}

#[tokio::test]
async fn the_title_request_carries_q_extended_and_limit() -> TestResult {
    let server = serve(fixture("movie-q-transformers-revenge-of-the-fallen.xml")?).await;
    client(&server)?
        .movie_by_title("transformers revenge of the fallen")
        .await?;
    let reqs = server.received_requests().await.ok_or("not recording")?;
    let pairs: Vec<(String, String)> = reqs[0]
        .url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(get("t"), Some("movie"));
    assert_eq!(get("q"), Some("transformers revenge of the fallen"));
    assert_eq!(get("extended"), Some("1"));
    assert_eq!(get("limit"), Some("100"));
    assert_eq!(get("imdbid"), None);
    Ok(())
}

#[tokio::test]
async fn a_base_url_with_a_path_still_reaches_api_under_it() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/nzbgeek/api"))
        .respond_with(xml(fixture("movie-tt1055369.xml")?))
        .expect(1)
        .mount(&server)
        .await;
    let found = Newznab::with_min_gap(
        &format!("{}/nzbgeek/", server.uri()),
        Secret::new(KEY),
        Duration::ZERO,
    )?
    .movie_by_imdb("tt1055369")
    .await?;
    assert_eq!(found.len(), 100);
    Ok(())
}

#[tokio::test]
async fn a_malformed_imdb_id_is_refused_before_any_request() -> TestResult {
    let server = serve(fixture("movie-tt1055369.xml")?).await;
    for bad in ["", "tt", "ttabc", "1055369; drop"] {
        let r = client(&server)?.movie_by_imdb(bad).await;
        assert!(r.is_err(), "{bad:?} should be refused");
    }
    assert!(server.received_requests().await.ok_or("x")?.is_empty());
    Ok(())
}

#[tokio::test]
async fn the_key_never_appears_in_debug_or_in_any_error() -> TestResult {
    let nz = Newznab::new("http://127.0.0.1:9", Secret::new(KEY))?;
    assert!(!format!("{nz:?}").contains(KEY), "{nz:?}");

    // Connection refused, HTTP 500, HTTP 200 with garbage, and the bad-key document.
    let mut texts = vec![
        format!("{:?}", nz.movie_by_imdb("tt1055369").await.err()),
        nz.movie_by_imdb("tt1055369")
            .await
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default(),
    ];
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500).set_body_string(KEY))
        .mount(&server)
        .await;
    let nz = client(&server)?;
    let err = nz.movie_by_imdb("tt1055369").await.err();
    assert!(err.is_some(), "an HTTP 500 is an error");
    texts.push(format!("{err:?}"));
    texts.push(err.map(|e| e.to_string()).unwrap_or_default());
    let server = serve("not xml at all".to_owned()).await;
    let err = client(&server)?.files("abc").await.err();
    assert!(err.is_some(), "a body that is not XML is an error");
    texts.push(format!("{err:?}"));
    let server = serve(fixture("error-bad-key.xml")?).await;
    let err = client(&server)?.files("abc").await.err();
    texts.push(format!("{err:?}"));
    texts.push(err.map(|e| e.to_string()).unwrap_or_default());
    for t in texts {
        assert!(!t.contains(KEY), "{t}");
        assert!(!t.contains("apikey"), "{t}");
    }
    Ok(())
}

#[tokio::test]
async fn requests_are_at_least_the_gap_apart() -> TestResult {
    let server = serve(fixture("movie-tt1055369.xml")?).await;
    let gap = Duration::from_millis(300);
    let nz = Newznab::with_min_gap(&server.uri(), Secret::new(KEY), gap)?;
    let start = Instant::now();
    nz.movie_by_imdb("tt1055369").await?;
    nz.movie_by_imdb("tt1055369").await?;
    nz.movie_by_imdb("tt1055369").await?;
    assert!(
        start.elapsed() >= gap * 2,
        "three requests took {:?}",
        start.elapsed()
    );
    Ok(())
}

#[test]
fn new_builds_without_a_runtime_and_refuses_a_bad_url() -> TestResult {
    let nz = Newznab::new("https://api.nzbgeek.info", Secret::new(KEY))?;
    assert!(!format!("{nz:?}").contains(KEY));
    assert!(Newznab::new("not a url", Secret::new(KEY)).is_err());
    assert!(Newznab::new("ftp://x", Secret::new(KEY)).is_err());
    Ok(())
}

// Scope 3 transformations, each with a hand-built case the captures never exercise.

/// One `<item>` with the given extended attributes, as NZBGeek would send it.
fn one_item(attrs: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><rss version="2.0" xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/"><channel><item><title>T</title><newznab:attr name="guid" value="g"/>{attrs}</item></channel></rss>"#
    )
}

async fn one_release(attrs: &str) -> std::result::Result<IndexerRelease, Box<dyn StdError>> {
    let server = serve(one_item(attrs)).await;
    let mut found = client(&server)?.movie_by_imdb("tt1055369").await?;
    assert_eq!(found.len(), 1);
    Ok(found.remove(0))
}

#[tokio::test]
async fn an_imdb_id_is_padded_to_seven_digits_and_otherwise_trimmed() -> TestResult {
    for (sent, want) in [
        ("00083658", "tt0083658"),
        ("0083658", "tt0083658"),
        ("01055369", "tt1055369"),
        ("10872600", "tt10872600"),
        ("0000001", "tt0000001"),
    ] {
        let r = one_release(&format!(r#"<newznab:attr name="imdb" value="{sent}"/>"#)).await?;
        assert_eq!(r.imdb.as_deref(), Some(want), "{sent}");
    }
    for junk in ["", "abc", "0"] {
        let r = one_release(&format!(r#"<newznab:attr name="imdb" value="{junk}"/>"#)).await?;
        assert!(
            r.imdb.as_deref().is_none_or(|i| i == "tt0000000"),
            "{junk:?}: {:?}",
            r.imdb
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_password_that_is_not_an_integer_is_none() -> TestResult {
    for (sent, want) in [("0", Some(0)), ("2", Some(2)), ("-1", Some(-1))] {
        let r = one_release(&format!(
            r#"<newznab:attr name="password" value="{sent}"/>"#
        ))
        .await?;
        assert_eq!(r.password, want, "{sent}");
    }
    for junk in ["yes", "", "1.5", "two"] {
        let r = one_release(&format!(
            r#"<newznab:attr name="password" value="{junk}"/>"#
        ))
        .await?;
        assert_eq!(r.password, None, "{junk:?}");
    }
    Ok(())
}

fn nzb_with_subject(subject: &str) -> String {
    let subject = subject.replace('"', "&quot;");
    format!(
        r#"<?xml version="1.0"?><nzb xmlns="http://www.newzbin.com/DTD/2003/nzb"><file subject="{subject}"><groups><group>g</group></groups><segments><segment bytes="10" number="1">a@b</segment></segments></file></nzb>"#
    )
}

#[test]
fn an_unquoted_subject_loses_its_leading_index_and_dash() -> TestResult {
    let name_of = |subject: &str| -> std::result::Result<String, Box<dyn StdError>> {
        let files = parse_nzb(&nzb_with_subject(subject))?;
        Ok(files.into_iter().next().ok_or("no file")?.name)
    };
    assert_eq!(
        name_of("[1/3] - Show.Name.mkv yEnc (1/120)")?,
        "Show.Name.mkv"
    );
    assert_eq!(
        name_of("[12/30] Show.Name.mkv yEnc (1/120)")?,
        "Show.Name.mkv"
    );
    assert_eq!(name_of("Show.Name.mkv yEnc (1/120)")?, "Show.Name.mkv");
    assert_eq!(
        name_of("[scene] Show.Name.mkv yEnc (1/120)")?,
        "[scene] Show.Name.mkv",
        "a bracket that is not [n/m] is part of the name"
    );
    // The rest of the subject still reads: parts and the byte count.
    let files = parse_nzb(&nzb_with_subject(
        "[1/3] - Show.Name.mkv yEnc  5000 (1/120)",
    ))?;
    assert_eq!((files[0].parts, files[0].size_bytes), (Some(120), 5000));
    Ok(())
}

#[test]
fn subject_byte_counts_and_part_counts_read_only_in_their_places() -> TestResult {
    let one = |subject: &str| -> std::result::Result<(Option<u32>, u64), Box<dyn StdError>> {
        let f = parse_nzb(&nzb_with_subject(subject))?.remove(0);
        Ok((f.parts, f.size_bytes))
    };
    assert_eq!(one("\"a.mkv\" yEnc (1/7)")?, (Some(7), 10));
    assert_eq!(one("\"a.mkv\" yEnc 99 (1/7)")?, (Some(7), 99));
    assert_eq!(one("\"a.mkv\" yEnc 99")?, (None, 99));
    assert_eq!(one("\"a.mkv\" yEnc")?, (None, 10));
    assert_eq!(one("\"a.mkv\" yEnc (x/7)")?, (None, 10));
    assert_eq!(
        one("\"a.mkv\" 99 (1/7)")?,
        (Some(7), 10),
        "no yEnc before the count"
    );
    Ok(())
}

// The key is in the query string, so a redirect must never be followed.

#[tokio::test]
async fn a_redirect_is_an_error_and_the_key_goes_nowhere_else() -> TestResult {
    let elsewhere = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(xml(fixture("movie-tt1055369.xml")?))
        .mount(&elsewhere)
        .await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{}/api", elsewhere.uri())),
        )
        .mount(&server)
        .await;
    let nz = client(&server)?;
    for result in [
        nz.movie_by_imdb("tt1055369").await.map(drop),
        nz.movie_by_title("x").await.map(drop),
        nz.files("abc").await.map(drop),
    ] {
        let err = result.err().ok_or("a redirect must not be a success")?;
        assert!(matches!(err, Error::IndexerRequest { .. }), "{err:?}");
        assert!(err.to_string().contains("302"), "{err}");
        assert!(!format!("{err:?}").contains(KEY));
    }
    assert!(
        elsewhere.received_requests().await.ok_or("x")?.is_empty(),
        "the redirect target must receive nothing"
    );
    Ok(())
}

// The caps on what NZBGeek may send.

const MAX_BODY: usize = 64 * 1024 * 1024;

#[tokio::test]
async fn a_body_over_64_mib_is_refused_and_one_of_exactly_64_mib_is_read() -> TestResult {
    let doc = r#"<error code="300" description="padded"/>"#;
    let padded = |len: usize| format!("{doc}{}", " ".repeat(len - doc.len()));
    let server = serve(padded(MAX_BODY + 1)).await;
    let err = client(&server)?.movie_by_title("x").await.err();
    assert!(
        matches!(&err, Some(Error::IndexerRequest { message }) if message.contains("larger than")),
        "{err:?}"
    );
    let server = serve(padded(MAX_BODY)).await;
    let err = client(&server)?.movie_by_title("x").await.err();
    assert!(
        matches!(&err, Some(Error::Indexer { code: 300, .. })),
        "a body at the cap is still read: {err:?}"
    );
    Ok(())
}

#[tokio::test]
async fn an_error_description_is_cut_at_200_characters() -> TestResult {
    for (sent, kept) in [(199, 199), (200, 200), (201, 200), (5000, 200)] {
        let server = serve(format!(
            r#"<error code="300" description="{}"/>"#,
            "é".repeat(sent)
        ))
        .await;
        let err = client(&server)?.movie_by_title("x").await.err();
        match err {
            Some(Error::Indexer { description, .. }) => {
                assert_eq!(description.chars().count(), kept, "sent {sent}");
            }
            other => return Err(format!("{other:?}").into()),
        }
    }
    Ok(())
}

// The Easynews cross-check, over the SearchBackend trait.

struct FakeEasynews {
    page: String,
    asked: std::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl SearchBackend for FakeEasynews {
    async fn search(&self, q: &SearchQuery) -> usenaut_core::error::Result<SearchPage> {
        if let Ok(mut asked) = self.asked.lock() {
            asked.push(q.text.clone());
        }
        serde_json::from_str(&self.page).map_err(|e| Error::EasynewsParse {
            detail: e.to_string(),
        })
    }
}

fn easynews_fixture(name: &str) -> std::result::Result<String, Box<dyn StdError>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

fn posted(name: &str) -> PostedFile {
    PostedFile {
        name: name.to_owned(),
        size_bytes: 1,
        groups: Vec::new(),
        parts: None,
    }
}

fn on_easynews_fixture(name: &str) -> std::result::Result<String, Box<dyn StdError>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/hard-to-find/fixtures/on-easynews")
        .join(name);
    Ok(std::fs::read_to_string(p)?)
}

/// Rows named as given, read through the real row type.
fn rows_named(
    names: &[&str],
) -> std::result::Result<Vec<usenaut_core::easynews::Row>, Box<dyn StdError>> {
    let template: serde_json::Value = serde_json::from_str(&on_easynews_fixture("page.json")?)?;
    let row = template["data"][0].clone();
    names
        .iter()
        .map(|n| {
            let mut r = row.clone();
            r["fn"] = serde_json::Value::String((*n).to_owned());
            Ok(serde_json::from_value(r)?)
        })
        .collect()
}

#[test]
fn exact_rows_keeps_the_name_in_other_case_and_drops_names_that_only_contain_it() -> TestResult {
    let name = "HBNvLQJagDTSiGjmYZzE66Emwyxjiy6I";
    let rows = rows_named(&[
        "hbnvlqjagdtsigjmyzze66emwyxjiy6i",
        &format!("{name}-sample"),
        &format!("x{name}"),
        &format!("{name}x"),
        "other",
    ])?;
    let kept = exact_rows(&rows, &posted(PCOK_MAIN));
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].name, "hbnvlqjagdtsigjmyzze66emwyxjiy6i");
    Ok(())
}

#[test]
fn exact_rows_on_a_short_name() -> TestResult {
    let rows = rows_named(&["mwrv", "MwRV-sample", "xMwRV"])?;
    let kept = exact_rows(&rows, &posted("MwRV.mkv"));
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].name, "mwrv");
    Ok(())
}

#[test]
fn exact_rows_does_not_compare_the_extension() -> TestResult {
    let mut rows = rows_named(&["MwRV"])?;
    rows[0].extension = ".avi".to_owned();
    assert_eq!(exact_rows(&rows, &posted("MwRV.mkv")).len(), 1);
    Ok(())
}

#[tokio::test]
async fn easynews_match_makes_one_search_and_reports_the_page() -> TestResult {
    let backend = FakeEasynews {
        page: on_easynews_fixture("page.json")?,
        asked: std::sync::Mutex::default(),
    };
    let found = easynews_match(&backend, &posted(PCOK_MAIN)).await?;
    assert_eq!(found.exact.len(), 1);
    assert_eq!(found.exact[0].name, "hbnvlqjagdtsigjmyzze66emwyxjiy6i");
    assert_eq!(found.rows_seen, 4);
    assert_eq!(found.total, 9);
    assert_eq!(backend.asked.lock().map_err(|e| e.to_string())?.len(), 1);

    let dune = FakeEasynews {
        page: easynews_fixture("movie-dune-part-two.json")?,
        asked: std::sync::Mutex::default(),
    };
    let found = easynews_match(&dune, &posted(PCOK_MAIN)).await?;
    assert_eq!(
        (found.exact.len(), found.rows_seen, found.total),
        (0, 46, 46)
    );
    Ok(())
}

#[tokio::test]
async fn easynews_match_searches_the_name_without_its_extension() -> TestResult {
    let empty = FakeEasynews {
        page: easynews_fixture("search-empty.json")?,
        asked: std::sync::Mutex::default(),
    };
    let found = easynews_match(&empty, &posted(PCOK_MAIN)).await?;
    assert_eq!((found.exact.len(), found.rows_seen, found.total), (0, 0, 0));
    for (name, asked) in [
        ("Some.Film.2011.720p.mkv", "Some.Film.2011.720p"),
        ("Show.Name.S02E05", "Show.Name.S02E05"),
        ("Film.part01.rar", "Film.part01"),
        ("noextension", "noextension"),
        ("archive.longext1", "archive.longext1"),
    ] {
        easynews_match(&empty, &posted(name)).await?;
        let last = empty
            .asked
            .lock()
            .map_err(|e| e.to_string())?
            .last()
            .cloned();
        assert_eq!(last.as_deref(), Some(asked), "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn easynews_match_passes_a_search_error_on() {
    let broken = FakeEasynews {
        page: "not json".to_owned(),
        asked: std::sync::Mutex::default(),
    };
    assert!(easynews_match(&broken, &posted("a.mkv")).await.is_err());
}
