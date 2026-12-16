//! A fake LLM for the G-07 tests: it records every call and answers from a closure, so a test
//! decides what the "model" says (including a model that obeys an injected instruction).
//! Included by `#[path]` from each test file that needs it, so both use every item.

use std::sync::Mutex;
use usenaut_core::llm::Job;

use async_trait::async_trait;
use serde_json::Value;
use usenaut_core::error::{Error, Result};
use usenaut_core::llm::LlmClient;

/// What one `chat_json` call carried.
#[derive(Debug, Clone)]
pub struct Call {
    pub system: String,
    pub user: String,
    pub schema_name: String,
    pub schema: Value,
}

type Answer = Box<dyn Fn(&Call) -> Result<Value> + Send + Sync>;

pub struct FakeLlm {
    answer: Answer,
    calls: Mutex<Vec<Call>>,
}

impl FakeLlm {
    /// Answers every call with whatever `answer` makes of it.
    pub fn new(answer: impl Fn(&Call) -> Result<Value> + Send + Sync + 'static) -> Self {
        Self {
            answer: Box::new(answer),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Answers `request` calls with `request` and `advice` calls with `advice`; a call whose
    /// answer is `None` fails as unreachable.
    pub fn by_schema(request: Option<Value>, advice: Option<Value>) -> Self {
        Self::new(move |call| {
            let wanted = match call.schema_name.as_str() {
                "request" => request.clone(),
                "advice" => advice.clone(),
                _ => None,
            };
            wanted.ok_or_else(unreachable_error)
        })
    }

    /// Every call fails as unreachable.
    pub fn down() -> Self {
        Self::by_schema(None, None)
    }

    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

pub fn unreachable_error() -> Error {
    Error::LlmUnreachable {
        message: "connection refused".to_owned(),
    }
}

#[async_trait]
impl LlmClient for FakeLlm {
    async fn chat_json(
        &self,
        _job: &Job,
        system: &str,
        user: &str,
        schema_name: &str,
        schema: &Value,
    ) -> Result<Value> {
        let call = Call {
            system: system.to_owned(),
            user: user.to_owned(),
            schema_name: schema_name.to_owned(),
            schema: schema.clone(),
        };
        let answer = (self.answer)(&call);
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(call);
        }
        answer
    }
}
