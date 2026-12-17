//! Usenaut core library.
//!
//! Everything an adapter needs lives here: config, secrets and prefs loading today, and
//! (through planned tasks) search, ranking, the LLM advisor and downloads. Adapters
//! translate; they never hold logic of their own.

pub mod agent;
pub mod config;
pub mod error;
pub mod paths;
pub mod prefs;
pub mod secrets;

// Declared up front so later tasks never need to touch this file.
pub mod doctor;
pub mod download;
pub mod easynews;
pub mod get;
pub mod history;
pub mod indexer;
pub mod ladder;
pub mod learn;
pub mod llm;
pub mod metadata;
pub mod prefs_edit;
pub mod rank;
pub mod release;
pub mod request;
pub mod resolve;
pub mod unrar;

pub use error::{Error, Result};
