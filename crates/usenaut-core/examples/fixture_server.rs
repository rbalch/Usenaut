//! An offline stand-in for the Easynews search endpoint, for the Try it steps.
//!
//! ```text
//! cargo run -p usenaut-core --example fixture_server -- --routes tryit/routes.toml [--port 8765] [--scale N] [--rate R] [--llm on|off] [--plan-order-delay-ms N]
//! ```
//!
//! It answers `GET /2.0/search/solr-search/advanced` by looking up the request's `gps`
//! (lower-cased, trimmed), `pno` and `fty[]` (a route's `type`, `video` unless it says
//! `archive` or `audio`) in the routes file; an unknown query or page answers
//! `search-empty.json`. A request without an `Authorization` header gets 401. `downURL` in
//! every response is rewritten to this server's own address. Fixture paths in the routes
//! file are relative to the repo root.
//!
//! Downloads: `GET /dl/...` (Basic auth required) answers 302 to `/farm/...` on this same
//! server, standing in for the farm host. The farm answers 401 if a request carries an
//! `Authorization` header (a leak), else serves a fixed byte pattern as long as the row's
//! `rawSize`, honouring `Range`. `--scale N` divides every `rawSize` by N in the search
//! responses and in what the farm serves, so a download fits in memory and on disk; scaled
//! sizes fall outside the size bands, so the ranking can differ from the unscaled one.
//!
//! A `[[serve]]` table of the routes file (`hash` and `file`) makes the farm serve that committed
//! file's bytes, instead of the fixed pattern, for the row with that hash; `--scale` leaves such a
//! row's `rawSize` alone. Any other hash gets the pattern as before.
//!
//! `--rate R` (such as `4MB/s`) paces the farm: each response is held back until its bytes
//! would have gone out at `R`, with the rate shared across every response in flight, and
//! prints `served <n> bytes <from>-<to>` to stderr as it is built. Throttling is per request,
//! so a download made of many small `Range` requests lands chunk by chunk.
//!
//! TVmaze: `GET /search/shows?q=<text>` answers `search-<slug>.json` and
//! `GET /shows/<id>/episodes` answers `show-<id>-episodes.json`, both from
//! `docs/specs/get/fixtures/tvmaze/` (the slug is the text lower-cased, trimmed, spaces turned
//! to `-`); a missing file is a 404.
//!
//! TMDB: `GET /3/search/movie?query=<text>` answers the captured `search-dune-part-two.json` when
//! the query, lower-cased with every non-alphanumeric run one space, is `dune part two`,
//! `search-transformers-revenge-of-the-fallen.json` when it is `transformers revenge of the
//! fallen`, and an empty result list for any other; `GET /3/movie/<id>` answers `movie-<id>.json`
//! (whatever `append_to_response` asks for: the capture holds the appended keys) and
//! `GET /3/collection/<id>` answers `collection-<id>.json`, a missing file being a 404. All read
//! `crates/usenaut-core/tests/fixtures/tmdb/` and ignore the `api_key` value.
//!
//! NZBGeek: `GET /api` stands in for the indexer. An `apikey` of `bad` answers
//! `error-bad-key.xml`; `t=movie` with `imdbid=1055369` answers `movie-tt1055369.xml` and with a
//! `q` that, lower-cased with every non-alphanumeric run one space, is
//! `transformers revenge of the fallen` answers the captured `movie-q-...` search (any other
//! search is an empty result); `t=get` answers the PRoDJi NZB for guid
//! `407f2e5e967424ddeb6491525b68a049` and the PCOK NZB for every other guid. Fixtures are read
//! from `crates/usenaut-core/tests/fixtures/nzbgeek/` and the `apikey` value is otherwise ignored.
//!
//! `GET /v1/models` answers a minimal model list, so `usenaut doctor --live` can probe an LLM
//! endpoint offline.
//!
//! `POST /v1/chat/completions` stands in for the LLM: it answers with the `[llm.request]`,
//! `[llm.<name>]` table of the routes file as the message content, chosen by the request's
//! `response_format.json_schema.name` (`request`, `advice`, `did_you_mean`, `poster_names`,
//! `title_phrases`, and any table a later task adds). `--routes` may be given more than once: the
//! files are merged, the later one's routes and tables added to the earlier one's. `--llm off` makes that path fail (a 503: the client
//! cannot tell it from an LLM that is down), so a Try it can show the offline banner.

use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use usenaut_core::config::parse_rate;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

#[derive(Deserialize)]
struct Routes {
    /// The fixture for an unknown query; `DEFAULT_EMPTY` when no file names one.
    empty: Option<String>,
    #[serde(default, rename = "route")]
    routes: Vec<Route>,
    #[serde(default)]
    llm: LlmRoutes,
    #[serde(default, rename = "serve")]
    serves: Vec<Serve>,
}

impl Routes {
    /// `other` added to these routes: its routes and serves are appended, its LLM tables are
    /// added (a table of the same name replaces), and its `empty` replaces when it gives one.
    fn merge(&mut self, other: Routes) {
        self.empty = other.empty.or(self.empty.take());
        self.routes.extend(other.routes);
        self.serves.extend(other.serves);
        self.llm.0.extend(other.llm.0);
    }
}

/// A routes file read.
fn parse_routes(text: &str) -> Result<Routes, toml::de::Error> {
    toml::from_str(text)
}

/// `[[serve]]`: the farm serves `file` (relative to the repo root) for the row with `hash`.
#[derive(Deserialize)]
struct Serve {
    hash: String,
    file: String,
}

/// The canned answers of the LLM stand-in, by the name of the schema asked for.
#[derive(Deserialize, Default)]
#[serde(transparent)]
struct LlmRoutes(HashMap<String, toml::Value>);

impl LlmRoutes {
    /// The canned answer for the schema named `schema`, from the `[llm.<schema>]` table.
    fn answer(&self, schema: &str) -> Option<&toml::Value> {
        self.0.get(schema)
    }
}

/// `POST /v1/chat/completions`: the canned content for the schema named in the request.
struct Chat {
    routes: LlmRoutes,
    /// `--llm off`: every call fails.
    off: bool,
    plan_order_delay: Duration,
    cursor: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Respond for Chat {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        if self.off {
            return ResponseTemplate::new(503);
        }
        let sent: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let name = sent["response_format"]["json_schema"]["name"].as_str();
        let canned = name.and_then(|name| self.routes.answer(name));
        if name == Some("next_move")
            && let Some(script) = canned
        {
            let n = self
                .cursor
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let id = script
                .get("ids")
                .and_then(toml::Value::as_array)
                .and_then(|ids| ids.get(n))
                .and_then(toml::Value::as_str);
            let question = id
                .and_then(|id| id.strip_prefix("ask:"))
                .and_then(|key| self.routes.answer("questions")?.get(key));
            let reason = id.map_or_else(
                || "canned: script ended".to_owned(),
                |_| format!("canned: step {}", n + 1),
            );
            let reply = if let Some(question) = question {
                serde_json::json!({"move":"ask","reason":reason,
                    "question":question.get("question").and_then(toml::Value::as_str).unwrap_or_default(),
                    "options":question.get("options").and_then(toml::Value::as_array).map(Vec::as_slice).unwrap_or_default()
                })
            } else {
                serde_json::json!({"move":id.unwrap_or("stop"),"reason":reason,"question":"","options":[]})
            };
            let delay = script
                .get("delay_ms")
                .and_then(toml::Value::as_integer)
                .and_then(|ms| u64::try_from(ms).ok())
                .unwrap_or(0);
            return ResponseTemplate::new(200).set_body_json(serde_json::json!({"choices":[{"finish_reason":"stop","message":{"content":reply.to_string()}}]})).set_delay(Duration::from_millis(delay));
        }
        let Some(content) = canned.and_then(|c| serde_json::to_string(c).ok()) else {
            return ResponseTemplate::new(404);
        };
        let response = ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "choices": [{"index": 0, "finish_reason": "stop",
                "message": {"role": "assistant", "content": content}}]
        }));
        if name == Some("plan_order") {
            response.set_delay(self.plan_order_delay)
        } else {
            response
        }
    }
}

#[derive(Deserialize)]
struct Route {
    query: String,
    #[serde(default = "first_page")]
    page: u32,
    /// `video` (the default), `archive` or `audio`, matched against `fty[]`.
    #[serde(default = "video", rename = "type")]
    kind: String,
    file: String,
}

fn video() -> String {
    "video".to_owned()
}

const DEFAULT_EMPTY: &str = "docs/specs/easynews-api/fixtures/search-empty.json";

fn first_page() -> u32 {
    1
}

struct Fixtures {
    by_route: HashMap<(String, u32, String), String>,
    empty: String,
}

impl Respond for Fixtures {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        if !request.headers.contains_key("authorization") {
            return ResponseTemplate::new(401);
        }
        let param = |name: &str| {
            request
                .url
                .query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        let query = param("gps").unwrap_or_default().trim().to_lowercase();
        let page = param("pno").and_then(|p| p.parse().ok()).unwrap_or(1);
        let kind = param("fty[]").unwrap_or_else(video).to_lowercase();
        let body = self
            .by_route
            .get(&(query, page, kind))
            .unwrap_or(&self.empty);
        // The real endpoint labels its JSON text/html.
        ResponseTemplate::new(200).set_body_raw(body.clone(), "text/html")
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The recorded TVmaze responses.
fn tvmaze_dir() -> PathBuf {
    repo_root().join("docs/specs/get/fixtures/tvmaze")
}

/// Read a recorded TVmaze response. The caller decides how to serve missing data.
fn tvmaze_file(name: &str) -> Option<String> {
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    if !plain {
        return None;
    }
    std::fs::read_to_string(tvmaze_dir().join(name)).ok()
}

/// `GET /search/shows?q=<text>`: `search-<slug>.json`, the slug being the text lower-cased,
/// trimmed, with spaces turned to `-`.
struct TvmazeSearch;

impl Respond for TvmazeSearch {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let q = request
            .url
            .query_pairs()
            .find(|(k, _)| k == "q")
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default();
        let slug = q.trim().to_lowercase().replace(' ', "-");
        tvmaze_file(&format!("search-{slug}.json")).map_or_else(
            || ResponseTemplate::new(200).set_body_json(serde_json::json!([])),
            |body| ResponseTemplate::new(200).set_body_raw(body, "application/json"),
        )
    }
}

/// `GET /shows/<id>/episodes`: `show-<id>-episodes.json`.
struct TvmazeEpisodes;

impl Respond for TvmazeEpisodes {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let id = request.url.path().split('/').nth(2).unwrap_or_default();
        tvmaze_file(&format!("show-{id}-episodes.json")).map_or_else(
            || ResponseTemplate::new(404),
            |body| ResponseTemplate::new(200).set_body_raw(body, "application/json"),
        )
    }
}

/// The recorded TMDB responses.
fn tmdb_dir() -> PathBuf {
    repo_root().join("crates/usenaut-core/tests/fixtures/tmdb")
}

/// A recorded TMDB response, or a 404 when there is none (only digits name a movie).
fn tmdb_file(name: &str) -> ResponseTemplate {
    match std::fs::read_to_string(tmdb_dir().join(name)) {
        Ok(body) => ResponseTemplate::new(200).set_body_raw(body, "application/json"),
        Err(_) => ResponseTemplate::new(404),
    }
}

/// Lower-case, every run of non-alphanumeric characters one space, trimmed.
fn normalised(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `GET /3/search/movie`: the captured search for `dune part two` or `transformers revenge of the
/// fallen`, no results for any other.
struct TmdbSearch;

impl Respond for TmdbSearch {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let q = request
            .url
            .query_pairs()
            .find(|(k, _)| k == "query")
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default();
        match normalised(&q).as_str() {
            "rick and morty" => tmdb_file("search-rick-and-morty.json"),
            "fargo" => tmdb_file("search-fargo.json"),
            "dune part two" => tmdb_file("search-dune-part-two.json"),
            "transformers revenge of the fallen" => {
                tmdb_file("search-transformers-revenge-of-the-fallen.json")
            }
            _ => ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"page": 1, "results": [], "total_results": 0})),
        }
    }
}

/// `GET /3/movie/<id>`: `movie-<id>.json`.
struct TmdbMovie;

impl Respond for TmdbMovie {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let id = request.url.path().rsplit('/').next().unwrap_or_default();
        tmdb_file(&format!("movie-{id}.json"))
    }
}

/// The recorded NZBGeek responses.
fn nzbgeek_dir() -> PathBuf {
    repo_root().join("crates/usenaut-core/tests/fixtures/nzbgeek")
}

fn nzbgeek_file(name: &str) -> ResponseTemplate {
    match std::fs::read_to_string(nzbgeek_dir().join(name)) {
        Ok(body) => ResponseTemplate::new(200).set_body_raw(body, "application/xml"),
        Err(_) => ResponseTemplate::new(404),
    }
}

/// A search with no releases.
const NZBGEEK_EMPTY: &str = r#"<?xml version="1.0" encoding="utf-8" ?><rss version="2.0" xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/"><channel><newznab:response offset="0" total="0" /></channel></rss>"#;

/// `GET /api`: the NZBGeek stand-in.
struct NzbgeekApi;

impl Respond for NzbgeekApi {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let param = |name: &str| {
            request
                .url
                .query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default()
        };
        if param("apikey") == "bad" {
            return nzbgeek_file("error-bad-key.xml");
        }
        match param("t").as_str() {
            "movie" if param("imdbid") == "1055369" => nzbgeek_file("movie-tt1055369.xml"),
            "movie" if normalised(&param("q")) == "transformers revenge of the fallen" => {
                nzbgeek_file("movie-q-transformers-revenge-of-the-fallen.xml")
            }
            "movie" => ResponseTemplate::new(200).set_body_raw(NZBGEEK_EMPTY, "application/xml"),
            "get" if param("id") == "407f2e5e967424ddeb6491525b68a049" => {
                nzbgeek_file("nzb-407f2e-prodji-1080p.nzb")
            }
            "get" => nzbgeek_file("nzb-a59d15-pcok-1080p.nzb"),
            _ => ResponseTemplate::new(200).set_body_raw(
                r#"<error code="202" description="No such function"/>"#,
                "application/xml",
            ),
        }
    }
}

/// `GET /3/collection/<id>`: `collection-<id>.json`.
struct TmdbCollection;

impl Respond for TmdbCollection {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let id = request.url.path().rsplit('/').next().unwrap_or_default();
        tmdb_file(&format!("collection-{id}.json"))
    }
}

/// What a download serves, by the row's hash: its `rawSize` divided by `--scale`.
type Sizes = HashMap<String, u64>;

/// The files the farm serves instead of the pattern, by row hash.
type Served = HashMap<String, Vec<u8>>;

/// A body is built in memory, so it is capped; scale bigger files down.
const MAX_BODY: u64 = 512 * 1024 * 1024;

/// Read a fixture and point its `downURL` at `own_url`. Every row's `rawSize` is divided by
/// `scale`, and the result is recorded in `sizes` under the row's hash.
fn load(
    file: &str,
    own_url: &str,
    scale: u64,
    sizes: &mut Sizes,
    served: &Served,
) -> Result<String, Box<dyn Error>> {
    let text = std::fs::read_to_string(repo_root().join(file))
        .map_err(|e| format!("cannot read fixture {file}: {e}"))?;
    let mut json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("fixture {file} is not JSON: {e}"))?;
    if let Some(obj) = json.as_object_mut() {
        obj.insert(
            "downURL".to_owned(),
            serde_json::Value::String(format!("{own_url}/dl")),
        );
    }
    if let Some(rows) = json.get_mut("data").and_then(|d| d.as_array_mut()) {
        for row in rows {
            let hash = row.get("hash").and_then(|h| h.as_str()).map(str::to_owned);
            let size = row.get("rawSize").and_then(|s| s.as_u64());
            if let (Some(hash), Some(size)) = (hash, size) {
                // A served file is as long as it is, whatever `--scale` says.
                let size = match served.get(&hash) {
                    Some(bytes) => bytes.len() as u64,
                    None => size / scale,
                };
                row["rawSize"] = size.into();
                sizes.insert(hash, size);
            }
        }
    }
    Ok(json.to_string())
}

/// The byte at `i` of every served file: a fixed pattern, so a download can be checked.
fn pattern(range: std::ops::Range<u64>) -> Vec<u8> {
    range.map(|i| (i % 251) as u8).collect()
}

/// `bytes=a-b` or `bytes=a-` against a file of `total` bytes, as an inclusive range.
fn parse_range(header: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header.strip_prefix("bytes=")?;
    let (from, to) = spec.split_once('-')?;
    let from: u64 = from.parse().ok()?;
    let to = if to.is_empty() {
        total.checked_sub(1)?
    } else {
        to.parse::<u64>().ok()?.min(total.checked_sub(1)?)
    };
    (from <= to).then_some((from, to))
}

/// The first hop: Basic auth required, then a 302 to the farm path on this same server.
struct FirstHop {
    own_url: String,
}

impl Respond for FirstHop {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        if !request.headers.contains_key("authorization") {
            return ResponseTemplate::new(401);
        }
        let rest = request.url.path().trim_start_matches("/dl");
        ResponseTemplate::new(302).insert_header(
            "Location",
            format!("{}/farm{rest}?sig=fixture-farm", self.own_url).as_str(),
        )
    }
}

/// Stands in for the farm host: no auth wanted, so an `Authorization` header (a leak of the
/// first hop's credentials) answers 401. Serves the row's bytes, honouring `Range`.
struct Farm {
    sizes: Sizes,
    served: Served,
    /// `--rate`: bytes a second across every response together.
    pacer: Option<Pacer>,
}

/// Hands out time on one shared timeline, so concurrent responses split the rate instead of
/// each getting all of it.
struct Pacer {
    bytes_per_sec: u64,
    free_at: Mutex<Instant>,
}

impl Pacer {
    /// How long a response of `bytes` waits before it is sent: until the timeline has room
    /// for it, plus the time its bytes take at the rate.
    fn delay(&self, bytes: u64) -> Duration {
        let now = Instant::now();
        let Ok(mut free_at) = self.free_at.lock() else {
            return Duration::ZERO;
        };
        let start = (*free_at).max(now);
        let ready = start + Duration::from_secs_f64(bytes as f64 / self.bytes_per_sec as f64);
        *free_at = ready;
        ready - now
    }
}

impl Farm {
    /// Say on stderr what a response carries, and how long it is held back.
    fn serve(&self, template: ResponseTemplate, from: u64, to: u64) -> ResponseTemplate {
        let bytes = to + 1 - from;
        eprintln!("served {bytes} bytes {from}-{to}");
        match &self.pacer {
            Some(pacer) => template.set_delay(pacer.delay(bytes)),
            None => template,
        }
    }
}

impl Respond for Farm {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        if request.headers.contains_key("authorization") {
            return ResponseTemplate::new(401);
        }
        // /farm/<farm>/<port>/<hash><ext>/<name><ext>
        let hash = request
            .url
            .path_segments()
            .and_then(|mut s| s.nth(3))
            .and_then(|s| s.split('.').next());
        let Some(total) = hash.and_then(|h| self.sizes.get(h)).copied() else {
            return ResponseTemplate::new(404);
        };
        if total > MAX_BODY {
            return ResponseTemplate::new(500)
                .set_body_string("file too large to serve from memory: use --scale");
        }
        let body = |range: std::ops::Range<u64>| match hash.and_then(|h| self.served.get(h)) {
            Some(bytes) => bytes[range.start as usize..range.end as usize].to_vec(),
            None => pattern(range),
        };
        let range = request
            .headers
            .get("range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| parse_range(v, total));
        match range {
            Some((from, to)) => self.serve(
                ResponseTemplate::new(206)
                    .insert_header(
                        "Content-Range",
                        format!("bytes {from}-{to}/{total}").as_str(),
                    )
                    .set_body_bytes(body(from..to + 1)),
                from,
                to,
            ),
            None => self.serve(
                ResponseTemplate::new(200).set_body_bytes(body(0..total)),
                0,
                total.saturating_sub(1),
            ),
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut routes_files: Vec<String> = Vec::new();
    let mut port: u16 = 8765;
    let mut scale: u64 = 1;
    let mut rate: Option<u64> = None;
    let mut llm_off = false;
    let mut plan_order_delay = Duration::ZERO;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--routes" => routes_files.push(args.next().ok_or("--routes needs a file")?),
            "--port" => port = args.next().ok_or("--port needs a value")?.parse()?,
            "--scale" => {
                scale = args.next().ok_or("--scale needs a value")?.parse()?;
                if scale == 0 {
                    return Err("--scale must be at least 1".into());
                }
            }
            "--rate" => {
                let text = args.next().ok_or("--rate needs a value")?;
                rate = Some(
                    parse_rate(&text)
                        .ok_or_else(|| format!("--rate {text:?} is not a rate such as 4MB/s"))?,
                );
            }
            "--plan-order-delay-ms" => {
                plan_order_delay = Duration::from_millis(
                    args.next()
                        .ok_or("--plan-order-delay-ms needs a value")?
                        .parse()?,
                );
            }
            "--llm" => {
                llm_off = match args.next().ok_or("--llm needs on or off")?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--llm {other:?} is not on or off").into()),
                };
            }
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    if routes_files.is_empty() {
        return Err(
            "usage: fixture_server --routes <file>... [--port N] [--scale N] [--rate R] [--llm on|off] [--plan-order-delay-ms N]"
                .into(),
        );
    }
    let mut routes: Option<Routes> = None;
    for routes_file in &routes_files {
        let one = parse_routes(&std::fs::read_to_string(routes_file)?)
            .map_err(|e| format!("invalid routes file {routes_file}: {e}"))?;
        match routes.as_mut() {
            Some(all) => all.merge(one),
            None => routes = Some(one),
        }
    }
    let routes = routes.ok_or("no routes file")?;

    let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
    let own_url = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let mut by_route = HashMap::new();
    let mut sizes = Sizes::new();
    let mut served = Served::new();
    for s in &routes.serves {
        let bytes = std::fs::read(repo_root().join(&s.file))
            .map_err(|e| format!("cannot read served file {}: {e}", s.file))?;
        served.insert(s.hash.clone(), bytes);
    }
    for r in &routes.routes {
        by_route.insert(
            (r.query.trim().to_lowercase(), r.page, r.kind.to_lowercase()),
            load(&r.file, &own_url, scale, &mut sizes, &served)?,
        );
    }
    let fixtures = Fixtures {
        by_route,
        empty: load(
            routes.empty.as_deref().unwrap_or(DEFAULT_EMPTY),
            &own_url,
            scale,
            &mut sizes,
            &served,
        )?,
    };

    let server = MockServer::builder().listener(listener).start().await;
    Mock::given(method("GET"))
        .and(path("/2.0/search/solr-search/advanced"))
        .respond_with(fixtures)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path_regex("^/dl/"))
        .respond_with(FirstHop {
            own_url: own_url.clone(),
        })
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex("^/farm/"))
        .respond_with(Farm {
            sizes,
            served,
            pacer: rate.map(|bytes_per_sec| Pacer {
                bytes_per_sec,
                free_at: Mutex::new(Instant::now()),
            }),
        })
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "object": "list",
            "data": [{"id": "fixture-model", "object": "model"}]
        })))
        .mount(&server)
        .await;

    let cursor = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let reset = cursor.clone();
    Mock::given(method("POST"))
        .and(path("/__reset"))
        .respond_with(move |_: &Request| {
            reset.store(0, std::sync::atomic::Ordering::Relaxed);
            ResponseTemplate::new(204)
        })
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/shows/[0-9]+/akas$"))
        .respond_with(|request: &Request| {
            let id = request.url.path().split('/').nth(2).unwrap_or_default();
            tvmaze_file(&format!("show-{id}-akas.json")).map_or_else(
                || ResponseTemplate::new(404),
                |body| ResponseTemplate::new(200).set_body_raw(body, "application/json"),
            )
        })
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(Chat {
            routes: routes.llm,
            off: llm_off,
            plan_order_delay,
            cursor,
        })
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/search/shows"))
        .respond_with(TvmazeSearch)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/shows/[0-9]+/episodes$"))
        .respond_with(TvmazeEpisodes)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/3/search/movie"))
        .respond_with(TmdbSearch)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/3/movie/[0-9]+$"))
        .respond_with(TmdbMovie)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api"))
        .respond_with(NzbgeekApi)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path_regex(r"^/3/collection/[0-9]+$"))
        .respond_with(TmdbCollection)
        .mount(&server)
        .await;

    println!("fixture server on {own_url}");
    std::io::Write::flush(&mut std::io::stdout())?;
    std::future::pending::<()>().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = r#"
empty = "first-empty.json"

[[route]]
query = "one"
file = "a.json"

[llm.request]
title = "one"

[llm.advice]
picks = [{ id = "c1", reason = "first" }]

[llm.did_you_mean]
titles = ["x"]

[llm.poster_names]
throwaway = []

[llm.title_phrases]
phrases = ["p"]
"#;

    const SECOND: &str = r#"
empty = "second-empty.json"

[[route]]
query = "two"
file = "b.json"

[[serve]]
hash = "abc"
file = "served.bin"

[llm.other]
fine = true

[llm.advice]
picks = [{ id = "c2", reason = "second" }]
"#;

    #[test]
    fn the_five_existing_schema_names_answer_as_before() -> Result<(), Box<dyn Error>> {
        let routes = parse_routes(FIRST)?;
        let title = |name: &str, key: &str| {
            routes
                .llm
                .answer(name)
                .and_then(|v| v.get(key))
                .map(ToString::to_string)
        };
        assert_eq!(title("request", "title").as_deref(), Some("\"one\""));
        assert!(title("advice", "picks").is_some_and(|p| p.contains("first")));
        assert!(title("did_you_mean", "titles").is_some_and(|p| p.contains('x')));
        assert_eq!(title("poster_names", "throwaway").as_deref(), Some("[]"));
        assert!(title("title_phrases", "phrases").is_some_and(|p| p.contains('p')));
        assert!(routes.llm.answer("nothing").is_none());
        Ok(())
    }

    #[test]
    fn an_unknown_llm_table_answers_the_schema_of_its_name() -> Result<(), Box<dyn Error>> {
        let routes = parse_routes(SECOND)?;
        let other = routes.llm.answer("other").ok_or("no answer for other")?;
        assert_eq!(other.get("fine").and_then(toml::Value::as_bool), Some(true));
        assert!(routes.llm.answer("request").is_none());
        Ok(())
    }

    #[test]
    fn two_routes_files_merge_the_second_added_to_the_first() -> Result<(), Box<dyn Error>> {
        let mut routes = parse_routes(FIRST)?;
        routes.merge(parse_routes(SECOND)?);
        let queries: Vec<&str> = routes.routes.iter().map(|r| r.query.as_str()).collect();
        assert_eq!(queries, ["one", "two"]);
        assert_eq!(routes.serves.len(), 1, "the second's serve is added");
        assert_eq!(routes.serves[0].hash, "abc");
        assert_eq!(routes.empty.as_deref(), Some("second-empty.json"));
        assert!(routes.llm.answer("other").is_some(), "the second's table");
        assert!(routes.llm.answer("request").is_some(), "the first's table");
        let advice = routes.llm.answer("advice").ok_or("no advice")?.to_string();
        assert!(
            advice.contains("second"),
            "a table of the same name is replaced: {advice}"
        );
        Ok(())
    }
}
