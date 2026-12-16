//! The LLM as an adviser: it parses requests the regex cannot and re-orders near-ties with a
//! reason each. It never supplies a fact and never overrides a hard limit.
//!
//! [`LlmClient`] is the one edge trait; [`client::OpenAiCompatible`] is the real thing and
//! tests pass fakes. [`Tripping`] makes a down LLM cost one failure per session.

pub mod client;
pub mod jobs;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::error::{Error, Result};
use crate::request::ParsedRequest;

pub use client::OpenAiCompatible;
pub use jobs::advise;

#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    ReadRequest,
    OrderNearTies(usize),
    OrderPlans(usize),
    PickNextMove,
    ReadPosterNames(usize),
    SuggestTitles,
    ReadOddNames(usize),
    ReadRefinement,
    SuggestPreference,
    DidYouMean,
}

impl std::fmt::Display for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ReadRequest => f.write_str("reading the request"),
            Self::OrderPlans(n) => write!(f, "ranking {n} close plans"),
            Self::PickNextMove => f.write_str("picking the next search"),
            Self::OrderNearTies(n) => write!(f, "ranking {n} close releases"),
            Self::ReadPosterNames(n) => write!(f, "reading {n} uploader names"),
            Self::SuggestTitles => f.write_str("thinking of other titles"),
            Self::ReadOddNames(n) => write!(f, "reading {n} odd release names"),
            Self::ReadRefinement => f.write_str("reading your change"),
            Self::SuggestPreference => f.write_str("reading your preference"),
            Self::DidYouMean => f.write_str("checking the spelling"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Activity {
    Started(String),
    Finished,
}

/// Reports calls to the adapter. Place this inside a [`Tripping`] so skipped calls stay quiet.
pub struct Announcing {
    inner: Arc<dyn LlmClient>,
    activity: mpsc::UnboundedSender<Activity>,
}

impl Announcing {
    pub fn new(inner: Arc<dyn LlmClient>) -> (Self, mpsc::UnboundedReceiver<Activity>) {
        let (activity, receiver) = mpsc::unbounded_channel();
        (Self { inner, activity }, receiver)
    }
}

#[async_trait]
impl LlmClient for Announcing {
    async fn chat_json(
        &self,
        job: &Job,
        system: &str,
        user: &str,
        schema_name: &str,
        schema: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        let _ = self.activity.send(Activity::Started(job.to_string()));
        let answer = self
            .inner
            .chat_json(job, system, user, schema_name, schema)
            .await;
        let _ = self.activity.send(Activity::Finished);
        answer
    }
}

/// One structured chat call.
#[async_trait]
pub trait LlmClient: Send + Sync {
    /// One chat call with `response_format: {type: "json_schema", json_schema:
    /// {name: schema_name, strict: true, schema}}`; the parsed `message.content`.
    /// Sends only `Content-Type`.
    async fn chat_json(
        &self,
        job: &Job,
        system: &str,
        user: &str,
        schema_name: &str,
        schema: &serde_json::Value,
    ) -> Result<serde_json::Value>;
}

/// Why a decision was made on rules alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesOnlyReason {
    /// The user turned the LLM off (`--no-llm`), or there is none.
    Disabled,
    /// It could not be reached, timed out, or ran out of tokens.
    Unreachable,
    /// It answered, but not with something usable.
    Invalid,
}

impl RulesOnlyReason {
    /// What a failed call means for the rules: running out of tokens counts as unreachable.
    pub fn of(error: &Error) -> RulesOnlyReason {
        match error {
            Error::LlmUnreachable { .. } | Error::LlmTruncated => RulesOnlyReason::Unreachable,
            _ => RulesOnlyReason::Invalid,
        }
    }

    /// The banner line for a first failure, with the clause the rules left out when there is
    /// one. `Disabled` is the user's own choice and says nothing.
    pub fn banner(self, ignored: Option<&str>) -> Option<String> {
        let head = match self {
            RulesOnlyReason::Disabled => return None,
            RulesOnlyReason::Unreachable => "LLM offline: rule-based ranking",
            RulesOnlyReason::Invalid => "LLM advice discarded: rule-based ranking",
        };
        Some(match ignored {
            Some(clause) => format!("{head} (ignored: \"{clause}\")"),
            None => head.to_owned(),
        })
    }
}

/// Where a ranking's order came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdviceSource {
    Llm,
    RulesOnly(RulesOnlyReason),
}

/// The LLM's advice on a set of near-ties.
#[derive(Debug, Clone, PartialEq)]
pub struct Advice {
    pub source: AdviceSource,
    /// Indices into the near-ties that were sent, best first; empty when `RulesOnly`.
    pub order: Vec<usize>,
    /// One per entry of `order`, in the same order.
    pub reasons: Vec<String>,
    /// One per entry of `order`: why the LLM thinks that release is fake or spam, if it does.
    /// Empty when `RulesOnly`.
    pub suspicious: Vec<Option<String>>,
}

impl Advice {
    /// No advice: the rule order stands, for `reason`.
    pub fn rules_only(reason: RulesOnlyReason) -> Advice {
        Advice {
            source: AdviceSource::RulesOnly(reason),
            order: Vec::new(),
            reasons: Vec::new(),
            suspicious: Vec::new(),
        }
    }

    /// The reason given for the row at `rank` (0-based) of the order shown. The advised rows
    /// lead the shown order, so it is the same position in `reasons`.
    pub fn reason_for(&self, rank: usize) -> Option<&str> {
        match self.source {
            AdviceSource::Llm => self.reasons.get(rank).map(String::as_str),
            AdviceSource::RulesOnly(_) => None,
        }
    }

    /// The suspicion raised on the row at `rank` (0-based) of the order shown.
    pub fn suspicious_for(&self, rank: usize) -> Option<&str> {
        match self.source {
            AdviceSource::Llm => self.suspicious.get(rank)?.as_deref(),
            AdviceSource::RulesOnly(_) => None,
        }
    }
}

/// The banner lines for a request parse and the advice that followed it: one line for the
/// first failure, then the parse's notes. For an adapter that does not keep a session.
pub fn banners(parsed: &ParsedRequest, advice: Option<&Advice>) -> Vec<String> {
    let from_parse = parsed
        .degraded
        .map(|r| (r, parsed.ignored_clause.as_deref()));
    let from_advice = advice.and_then(|a| match a.source {
        AdviceSource::RulesOnly(r) => Some((r, None)),
        AdviceSource::Llm => None,
    });
    let failure = [from_parse, from_advice]
        .into_iter()
        .flatten()
        .find_map(|(reason, ignored)| reason.banner(ignored));
    failure
        .into_iter()
        .chain(parsed.notes.iter().cloned())
        .collect()
}

/// Wraps one client for one session (or one `search` run). After a call ends
/// `LlmUnreachable` or `LlmTruncated`, every later call returns `LlmUnreachable` without
/// calling `inner`. It never expires: it has no clock.
pub struct Tripping {
    inner: Arc<dyn LlmClient>,
    tripped: AtomicBool,
}

impl Tripping {
    pub fn new(inner: Arc<dyn LlmClient>) -> Tripping {
        Tripping {
            inner,
            tripped: AtomicBool::new(false),
        }
    }
}

#[async_trait]
impl LlmClient for Tripping {
    async fn chat_json(
        &self,
        job: &Job,
        system: &str,
        user: &str,
        schema_name: &str,
        schema: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        if self.tripped.load(Ordering::SeqCst) {
            return Err(Error::LlmUnreachable {
                message: "skipped: the LLM already failed in this session".to_owned(),
            });
        }
        let answer = self
            .inner
            .chat_json(job, system, user, schema_name, schema)
            .await;
        if matches!(
            answer,
            Err(Error::LlmUnreachable { .. } | Error::LlmTruncated)
        ) {
            self.tripped.store(true, Ordering::SeqCst);
        }
        answer
    }
}

/// A client whose every call fails `LlmUnreachable`: what the CLI uses when it cannot build
/// the real one.
pub struct Unreachable;

#[async_trait]
impl LlmClient for Unreachable {
    async fn chat_json(
        &self,
        _job: &Job,
        _system: &str,
        _user: &str,
        _schema_name: &str,
        _schema: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        Err(Error::LlmUnreachable {
            message: "no LLM client could be built from the configuration".to_owned(),
        })
    }
}
