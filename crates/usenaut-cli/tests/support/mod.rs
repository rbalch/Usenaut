use std::path::PathBuf;

use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

pub async fn mount_tvmaze(server: &MockServer) {
    // TVmaze, by slug, from the recorded captures.
    Mock::given(method("GET"))
        .and(path("/search/shows"))
        .respond_with(|r: &Request| {
            let q = r
                .url
                .query_pairs()
                .find(|(k, _)| k == "q")
                .map(|(_, v)| v.trim().to_lowercase().replace(' ', "-"))
                .unwrap_or_default();
            tvmaze_file(format!("search-{q}.json"))
        })
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/shows/\d+/episodes$"))
        .respond_with(|r: &Request| {
            let id = r.url.path().split('/').nth(2).unwrap_or("");
            tvmaze_file(format!("show-{id}-episodes.json"))
        })
        .mount(server)
        .await;
}

fn tvmaze_file(name: String) -> ResponseTemplate {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/get/fixtures/tvmaze")
        .join(name);
    match std::fs::read(file) {
        Ok(bytes) => ResponseTemplate::new(200).set_body_raw(bytes, "application/json"),
        Err(_) => ResponseTemplate::new(404),
    }
}
