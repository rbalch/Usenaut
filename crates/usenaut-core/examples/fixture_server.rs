//! An offline stand-in for the Easynews search endpoint, for the Try it steps.
//!
//! ```text
//! cargo run -p usenaut-core --example fixture_server -- --routes tryit/routes.toml [--port 8765]
//! ```
//!
//! It answers `GET /2.0/search/solr-search/advanced` by looking up the request's `gps`
//! (lower-cased, trimmed) and `pno` in the routes file; an unknown query or page answers
//! `search-empty.json`. A request without an `Authorization` header gets 401. `downURL` in
//! every response is rewritten to this server's own address. Fixture paths in the routes
//! file are relative to the repo root. `GET /v1/models` answers a minimal model list, so
//! `usenaut doctor --live` can probe an LLM endpoint offline.

use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

#[derive(Deserialize)]
struct Routes {
    #[serde(default = "default_empty")]
    empty: String,
    #[serde(default, rename = "route")]
    routes: Vec<Route>,
}

#[derive(Deserialize)]
struct Route {
    query: String,
    #[serde(default = "first_page")]
    page: u32,
    file: String,
}

fn default_empty() -> String {
    "docs/specs/easynews-api/fixtures/search-empty.json".to_owned()
}

fn first_page() -> u32 {
    1
}

struct Fixtures {
    by_route: HashMap<(String, u32), String>,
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
        let body = self.by_route.get(&(query, page)).unwrap_or(&self.empty);
        // The real endpoint labels its JSON text/html.
        ResponseTemplate::new(200).set_body_raw(body.clone(), "text/html")
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Read a fixture and point its `downURL` at `own_url`.
fn load(file: &str, own_url: &str) -> Result<String, Box<dyn Error>> {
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
    Ok(json.to_string())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut routes_file = None;
    let mut port: u16 = 8765;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--routes" => routes_file = args.next(),
            "--port" => port = args.next().ok_or("--port needs a value")?.parse()?,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let routes_file = routes_file.ok_or("usage: fixture_server --routes <file> [--port N]")?;
    let routes: Routes = toml::from_str(&std::fs::read_to_string(&routes_file)?)
        .map_err(|e| format!("invalid routes file {routes_file}: {e}"))?;

    let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
    let own_url = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let mut by_route = HashMap::new();
    for r in &routes.routes {
        by_route.insert(
            (r.query.trim().to_lowercase(), r.page),
            load(&r.file, &own_url)?,
        );
    }
    let fixtures = Fixtures {
        by_route,
        empty: load(&routes.empty, &own_url)?,
    };

    let server = MockServer::builder().listener(listener).start().await;
    Mock::given(method("GET"))
        .and(path("/2.0/search/solr-search/advanced"))
        .respond_with(fixtures)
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

    println!("fixture server on {own_url}");
    std::io::Write::flush(&mut std::io::stdout())?;
    std::future::pending::<()>().await;
    Ok(())
}
