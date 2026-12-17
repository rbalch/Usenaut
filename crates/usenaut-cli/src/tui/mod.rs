//! The full-screen views of `usenaut get`: a view model the command builds from the core's
//! session, a renderer and a key table. Nothing here decides anything: it draws the model and
//! turns keys into the core's `Action`s.

pub mod ask;
pub mod desperate;
pub mod detail;
pub mod dialog;
pub mod dig;
pub mod dropped;
pub mod inkling;
pub mod input;
pub mod progress;
pub mod season;
pub mod series;
pub mod shortlist;
pub mod theme;
pub mod thinking;

pub use ratatui::crossterm::event::{KeyCode, KeyEvent};

/// One part of a row's score, as the WHY panel and the score bar draw it.
#[derive(Debug, Clone, PartialEq)]
pub struct PartView {
    pub component: String,
    pub points: i32,
    pub detail: String,
}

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
    /// The score, part by part, in the order the core lists them.
    pub parts: Vec<PartView>,
    pub size_bytes: u64,
    /// Whether the row's grade meets the user's bar.
    pub meets_bar: bool,
    pub preselected: bool,
}

/// One dropped row as the dropped list shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DroppedView {
    pub name: String,
    pub reasons: Vec<String>,
}

/// What the shortlist screen shows.
#[derive(Debug, Clone, PartialEq)]
pub struct ShortlistModel {
    pub rows: Vec<RowView>,
    pub preselected: Option<usize>,
    pub banners: Vec<String>,
    pub report: Vec<String>,
    /// The dig screen: the title ladder as a descent.
    pub dig: DigModel,
    /// A one-line notice, such as `no more candidates`.
    pub status: Option<String>,
    pub thinking: Option<thinking::Thinking>,
    /// The header's command: `get "<what was typed>"`.
    pub command: String,
    /// The user's resolution bar, such as `1080p`.
    pub bar: String,
    /// Ranked candidates that meet the bar, and all that were ranked.
    pub met: usize,
    pub of: usize,
    pub good_4k: usize,
    /// How many rows the hard filter dropped.
    pub dropped: usize,
    /// Each reason and how many dropped rows carry it, most common first.
    pub dropped_reasons: Vec<(String, usize)>,
    /// The dropped rows themselves, in the ranking's order.
    pub dropped_rows: Vec<DroppedView>,
}

/// What became of one rung of the title ladder.
#[derive(Debug, Clone, PartialEq)]
pub enum RungState {
    /// The rung that found the row on top of the page.
    Struck,
    /// The rung ran.
    Ran,
    /// The rung did not run, and why.
    Skipped(String),
    /// The ladder stopped before it: no report.
    NotNeeded,
}

/// One rung of the dig screen.
#[derive(Debug, Clone, PartialEq)]
pub struct RungView {
    pub id: String,
    pub depth: String,
    pub state: RungState,
    /// Each query's text, rows it added and rows among them that met the bar.
    pub queries: Vec<(String, usize, usize)>,
    /// Names read and ranks changed, for the name-rescue rung.
    pub rescue: Option<(usize, usize)>,
}

/// What the dig screen shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DigModel {
    pub rungs: Vec<RungView>,
    pub queries: usize,
    pub ranked: usize,
    pub dropped: usize,
    pub met: usize,
    pub bar: String,
    pub good_4k: usize,
    /// Row 1's name, its score, and `<res> · <codec> · <size>`.
    pub surfaced: Option<(String, i32, String)>,
}
