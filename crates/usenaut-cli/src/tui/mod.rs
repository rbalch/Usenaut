//! The full-screen views of `usenaut get`: a view model the command builds from the core's
//! session, a renderer and a key table. Nothing here decides anything: it draws the model and
//! turns keys into the core's `Action`s.

pub mod detail;
pub mod dialog;
pub mod input;
pub mod progress;
pub mod season;
pub mod shortlist;

pub use ratatui::crossterm::event::{KeyCode, KeyEvent};

/// One shortlist row as shown. Every cell is text the plain prompt already prints, through
/// `printable`; it never holds a sig, a URL or a hash.
#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    pub number: usize,
    pub score: i32,
    pub name: String,
    pub resolution: String,
    pub codec: String,
    pub source: String,
    pub group: String,
    pub size: String,
    pub grade: String,
    /// The LLM's reason for this row's place.
    pub reason: Option<String>,
    /// Why the LLM flagged this row as suspicious.
    pub suspicious: Option<String>,
    /// How the row was found, when an LLM phrase did.
    pub found_by: Option<String>,
    /// The explanation lines, when `explain` has run for this row.
    pub breakdown: Vec<String>,
}

/// What the shortlist screen shows.
#[derive(Debug, Clone, PartialEq)]
pub struct ShortlistModel {
    pub rows: Vec<RowView>,
    pub preselected: Option<usize>,
    pub banners: Vec<String>,
    pub report: Vec<String>,
    /// The title ladder's step lines.
    pub steps: Vec<String>,
    /// A one-line notice, such as `no more candidates`.
    pub status: Option<String>,
}
