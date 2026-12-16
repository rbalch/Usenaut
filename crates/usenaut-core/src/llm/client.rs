//! The real LLM client: an OpenAI-compatible chat endpoint, no auth header.

use crate::llm::Job;
use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::CONTENT_TYPE;
use serde_json::{Value, json};
use url::Url;

use super::LlmClient;
use crate::config::LlmConfig;
use crate::error::{Error, Result};

/// A reasoning model spends tokens thinking before it answers: below this it ends with
/// `finish_reason: "length"` and no content.
const MIN_MAX_TOKENS: u32 = 2000;

/// The most of a response that is read; a bigger body is refused while it streams.
const MAX_BODY: usize = 1024 * 1024;

/// Talks to `[llm] base_url` with `[llm] model`. It sends `Content-Type` and nothing else
/// that identifies or authorises: no credentials exist for this endpoint.
pub struct OpenAiCompatible {
    http: reqwest::Client,
    endpoint: Url,
    model: String,
    max_tokens: u32,
}

impl OpenAiCompatible {
    pub fn new(config: &LlmConfig) -> Result<OpenAiCompatible> {
        let bad = || Error::Invalid {
            path: PathBuf::from("config.toml"),
            key: "llm.base_url".to_owned(),
            reason: "must be an http:// or https:// URL".to_owned(),
        };
        let mut endpoint = Url::parse(config.base_url.trim()).map_err(|_| bad())?;
        if !matches!(endpoint.scheme(), "http" | "https") || !endpoint.has_host() {
            return Err(bad());
        }
        endpoint
            .path_segments_mut()
            .map_err(|()| bad())?
            .pop_if_empty()
            .extend(["chat", "completions"]);
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(config.connect_timeout_secs))
            .timeout(Duration::from_secs(config.timeout_secs))
            // The endpoint is on the user's own network: a proxy has no business with it.
            .no_proxy()
            .build()
            .map_err(transport_error)?;
        Ok(OpenAiCompatible {
            http,
            endpoint,
            model: config.model.clone(),
            max_tokens: config.max_tokens.max(MIN_MAX_TOKENS),
        })
    }
}

/// A failed request as `LlmUnreachable`. The URL is stripped, and the cause chain appended
/// because the top-level text alone ("error sending request") hides why.
fn transport_error(e: reqwest::Error) -> Error {
    let e = e.without_url();
    let mut message = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    Error::LlmUnreachable { message }
}

fn invalid(detail: &str) -> Error {
    Error::LlmInvalid {
        detail: detail.to_owned(),
    }
}

#[async_trait]
impl LlmClient for OpenAiCompatible {
    async fn chat_json(
        &self,
        _job: &Job,
        system: &str,
        user: &str,
        schema_name: &str,
        schema: &Value,
    ) -> Result<Value> {
        let body = json!({
            "model": self.model,
            "max_tokens": self.max_tokens,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user},
            ],
            "response_format": {
                "type": "json_schema",
                "json_schema": {"name": schema_name, "strict": true, "schema": schema},
            },
        });
        let mut response = self
            .http
            .post(self.endpoint.clone())
            .header(CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(transport_error)?;
        let status = response.status();
        if !status.is_success() {
            return Err(Error::LlmUnreachable {
                message: format!("the LLM answered with HTTP status {}", status.as_u16()),
            });
        }
        // Read what arrives, never more than the cap, and never size anything from what the
        // server says it will send.
        let mut raw: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
            if raw.len() + chunk.len() > MAX_BODY {
                return Err(invalid("the response is larger than 1 MiB"));
            }
            raw.extend_from_slice(&chunk);
        }
        let reply: Value =
            serde_json::from_slice(&raw).map_err(|_| invalid("the response is not JSON"))?;
        let choice = reply
            .get("choices")
            .and_then(|c| c.get(0))
            .ok_or_else(|| invalid("the response has no choices"))?;
        let content = choice.get("message").and_then(|m| m.get("content"));
        let finished_short = choice.get("finish_reason").and_then(Value::as_str) == Some("length");
        let Some(content) = content.filter(|c| !c.is_null() && !finished_short) else {
            return Err(Error::LlmTruncated);
        };
        let text = content
            .as_str()
            .ok_or_else(|| invalid("the answer is not text"))?;
        let answer: Value =
            serde_json::from_str(text).map_err(|_| invalid("the answer is not JSON"))?;
        check_shape(schema, &answer)?;
        Ok(answer)
    }
}

/// Is `answer` an object with every key `schema` requires, when `schema` asks for an object?
/// The server is asked to enforce the schema; this is the check that it did.
fn check_shape(schema: &Value, answer: &Value) -> Result<()> {
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return Ok(());
    }
    let Some(object) = answer.as_object() else {
        return Err(invalid("the answer is not an object"));
    };
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    for key in required {
        if !object.contains_key(key) {
            return Err(invalid(&format!("the answer has no `{key}`")));
        }
    }
    Ok(())
}
