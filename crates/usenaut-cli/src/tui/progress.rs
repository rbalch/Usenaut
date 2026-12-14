//! The progress view: one gauge per file in flight, the overall bytes, the rate and an ETA.

use std::time::Duration;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::{Gauge, Paragraph};
use usenaut_core::download::ProgressEvent;

use super::shortlist::clean;
use crate::cmd::get::{human, percent};

/// What the progress view shows.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressModel {
    pub title: String,
    /// The latest event; `None` before the first.
    pub event: Option<ProgressEvent>,
    /// The first Ctrl-C has been heard and the download is stopping.
    pub stopping: bool,
}

/// What a Ctrl-C does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtrlC {
    /// Ask the running download to stop and keep its `.part` files.
    Stop,
    /// Leave the screen and end the process.
    Exit,
}

const HELP: &str = "Ctrl-C stop (resume later by running the same get)";
const STOPPING: &str = "stopping…";
const BAR: Style = Style::new().fg(Color::Green).bg(Color::DarkGray);

/// Draw `model`: the title, a gauge for each file in flight, the overall gauge with the rate and
/// the ETA, and the help line. Every name is cleaned of control characters here, whatever built
/// the model.
pub fn render(frame: &mut Frame, model: &ProgressModel) {
    let [title, files, overall, status, help] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    frame.render_widget(Paragraph::new(clean(&model.title)), title);
    if let Some(event) = &model.event {
        for (i, file) in event
            .files
            .iter()
            .take(usize::from(files.height))
            .enumerate()
        {
            let row = Rect {
                y: files.y + u16::try_from(i).unwrap_or(0),
                height: 1,
                ..files
            };
            let percent = percent(file.bytes_done, file.total).min(100);
            frame.render_widget(
                Gauge::default()
                    .gauge_style(BAR)
                    .ratio(ratio(file.bytes_done, file.total))
                    .label(format!("{}  {percent}%", clean(&file.name))),
                row,
            );
        }
        let eta = eta(event).map_or_else(|| "--".to_owned(), clock);
        frame.render_widget(
            Gauge::default()
                .gauge_style(BAR)
                .ratio(ratio(event.bytes_done, event.total))
                .label(format!(
                    "{} of {}  {}/s  ETA {eta}",
                    human(event.bytes_done as f64),
                    human(event.total as f64),
                    human(event.bytes_per_sec)
                )),
            overall,
        );
    }
    if model.stopping {
        frame.render_widget(Paragraph::new(STOPPING), status);
    }
    frame.render_widget(Paragraph::new(HELP), help);
}

fn ratio(done: u64, total: u64) -> f64 {
    if total == 0 {
        1.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0)
    }
}

/// `1h02m`, `3m05s` or `42s`.
fn clock(left: Duration) -> String {
    let secs = left.as_secs();
    match (secs / 3600, secs / 60 % 60, secs % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m{s:02}s"),
        (h, m, _) => format!("{h}h{m:02}m"),
    }
}

/// How long the bytes still to come take at the current rate; `None` while the rate is 0.
pub fn eta(event: &ProgressEvent) -> Option<Duration> {
    if !(event.bytes_per_sec.is_finite() && event.bytes_per_sec > 0.0) {
        return None;
    }
    let left = event.total.saturating_sub(event.bytes_done) as f64;
    Duration::try_from_secs_f64(left / event.bytes_per_sec).ok()
}

/// What a Ctrl-C does: the first, while a download runs, stops it; any other, or a second,
/// ends the process, as `main`'s `react` decides it for a signal.
pub fn on_ctrl_c(armed: bool, already_stopping: bool) -> CtrlC {
    if armed && !already_stopping {
        CtrlC::Stop
    } else {
        CtrlC::Exit
    }
}

/// Is `key` a Ctrl-C press? A plain `c` and a release are not.
pub fn is_ctrl_c(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('c')
        && key.modifiers.contains(KeyModifiers::CONTROL)
        && key.kind == KeyEventKind::Press
}
