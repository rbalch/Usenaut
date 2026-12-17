//! Acceptance tests for the full ranking and page limits returned by `start_get`.

use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::Mutex;
use usenaut_core::config::Config;
use usenaut_core::easynews::{SearchBackend, SearchPage, SearchQuery};
use usenaut_core::error::Error as CoreError;
use usenaut_core::get::{Authorisation, Deps, DownloadOverrides, Session, Usenaut};
use usenaut_core::llm::{Job, LlmClient};
use usenaut_core::prefs::VideoPrefs;
use usenaut_core::secrets::{EasynewsCredentials, Secret, Secrets};

type TestResult = Result<(), Box<dyn Error>>;

struct MultiPage {
    fixture: SearchPage,
    calls: Mutex<Vec<u32>>,
}

#[async_trait]
impl SearchBackend for MultiPage {
    async fn search(&self, query: &SearchQuery) -> usenaut_core::error::Result<SearchPage> {
        self.calls.lock().await.push(query.page);
        let mut page = self.fixture.clone();
        page.page = query.page;
        page.num_pages = 4;
        for row in &mut page.rows {
            row.hash = format!("{}-{}", query.page, row.hash);
        }
        Ok(page)
    }
}

struct Down;

#[async_trait]
impl LlmClient for Down {
    async fn chat_json(
        &self,
        _: &Job,
        _: &str,
        _: &str,
        _: &str,
        _: &Value,
    ) -> usenaut_core::error::Result<Value> {
        Err(CoreError::LlmUnreachable {
            message: "fixture offline".to_owned(),
        })
    }
}

fn rig(llm: Option<Arc<dyn LlmClient>>) -> Result<(Usenaut, Arc<MultiPage>), Box<dyn Error>> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/specs/easynews-api/fixtures/movie-dune-part-two.json");
    let search = Arc::new(MultiPage {
        fixture: serde_json::from_slice(&std::fs::read(file)?)?,
        calls: Mutex::new(Vec::new()),
    });
    let config = Config::from_toml_str(
        "[behaviour]\nmax_choices = 2\n[easynews]\nbase_url = \"http://127.0.0.1:1\"\n[metadata]\ntvmaze_base_url = \"http://127.0.0.1:1\"\n",
    )?;
    let secrets = Secrets {
        easynews: EasynewsCredentials {
            username: "tester".to_owned(),
            password: Secret::new("pw-SENTINEL"),
        },
        tmdb_api_key: None,
        indexer_api_key: None,
    };
    let mut deps = Deps::production(
        &config,
        &secrets.easynews,
        None,
        PathBuf::new(),
        DownloadOverrides::default(),
        llm,
    )?;
    deps.search = search.clone();
    let app = Usenaut::new(config, secrets, VideoPrefs::defaults()?, deps);
    Ok((app, search))
}

async fn start(app: &Usenaut, text: &str) -> Result<Session, Box<dyn Error>> {
    Ok(app
        .start_get(text, Authorisation::Asked, Arc::new(|_| {}))
        .await?
        .into_session()?)
}

#[tokio::test]
async fn explicit_and_default_page_limits() -> TestResult {
    let (app, search) = rig(None)?;
    let single = start(&app.with_pages(1), "dune part two").await?;
    assert_eq!(*search.calls.lock().await, [1]);
    assert_eq!(single.listing().page, (1, 4));

    let (app, search) = rig(None)?;
    let default = start(&app, "dune part two").await?;
    assert_eq!(*search.calls.lock().await, [1, 2, 3]);
    assert_eq!(default.listing().page, (3, 4));
    Ok(())
}

#[tokio::test]
async fn listing_includes_rows_beyond_the_shortlist() -> TestResult {
    let (app, _) = rig(None)?;
    let session = start(&app.with_pages(1), "dune part two").await?;
    assert_eq!(session.shortlist.len(), 2);
    assert_eq!(session.listing().ranking.candidates.len(), 3);
    Ok(())
}

#[tokio::test]
async fn parse_failure_is_reported_in_lead_only() -> TestResult {
    let (app, _) = rig(Some(Arc::new(Down)))?;
    let session = start(&app.with_pages(1), "dune part two but not 4k").await?;
    assert_eq!(
        session.listing().lead,
        ["LLM offline: rule-based ranking (ignored: \"but not 4k\")"]
    );
    assert!(
        !session
            .banners
            .iter()
            .any(|line| line.starts_with("LLM offline"))
    );
    Ok(())
}

#[tokio::test]
async fn reading_reason_is_separate_from_session_banners() -> TestResult {
    let (app, _) = rig(None)?;
    let session = start(&app.with_pages(1), "dune part two").await?;
    assert_eq!(
        session.reading_reason(),
        Some("read as typed (TVmaze unreachable) (TMDB unreachable)")
    );
    assert!(
        !session
            .banners
            .iter()
            .any(|line| line.starts_with("read as"))
    );
    Ok(())
}
