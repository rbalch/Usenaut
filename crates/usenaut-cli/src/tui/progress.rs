//! The dock screen, the progress view of a download: the release and its facts, an overall
//! gauge, four big-number tiles and the folder the files land in.

use std::time::Duration;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Gauge, Paragraph};
use usenaut_core::download::ProgressEvent;

use super::shortlist::{clean, truncate};
use super::theme;
use crate::cmd::get::{human, percent};

/// What the progress view shows.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressModel {
    pub title: String,
    /// The latest event; `None` before the first.
    pub event: Option<ProgressEvent>,
    /// The first Ctrl-C has been heard and the download is stopping.
    pub stopping: bool,
    /// The command as typed, `get "<text>"`.
    pub command: String,
    /// What the pick is, for example `★ 51 · 2160p · hevc · web-dl · 23.0 GiB`.
    pub facts: Option<String>,
    /// Segments per file, from `[downloads] segments`.
    pub segments: u32,
    /// The rate limit that applies, as typed; `None` for no limit.
    pub rate_cap: Option<String>,
    /// The folder the files land in, with `~` for the home directory and no trailing `/`.
    pub landing: Option<String>,
}

/// What a Ctrl-C does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtrlC {
    /// Ask the running download to stop and keep its `.part` files.
    Stop,
    /// Leave the screen and end the process.
    Exit,
}

const KEYS: [(&str, &str); 1] = [("ctrl-c", "stop, resume later")];
const STOPPING: &str = " stopping…";
const KEEPS_THE_PART: &str = "ctrl-c keeps the .part";
const DOCKING: &str = " · docking";
/// The narrowest a tile goes: `ctrl-c keeps the .part` and its borders.
const TILE_MIN_WIDTH: u16 = 24;
const MAX_TILES: u16 = 4;
/// Lines a tile and the one-gauge panels take, borders included.
const TILE_HEIGHT: u16 = 5;
const PANEL_HEIGHT: u16 = 3;

fn gauge_style() -> Style {
    Style::new().fg(theme::RESOLUTION).bg(Color::Black)
}

fn dim() -> Style {
    Style::new().fg(theme::DIM)
}

/// Draw `model`. Every text that came from outside (the command, the release, the facts, the
/// cap, the folder and each file name) is cleaned of control characters here, whatever built
/// the model.
///
/// On a small terminal the same layout fits fewer items: the header, the overall gauge and the
/// key bar stay; then the release lines, the tiles (the last go first, each wants
/// [`TILE_MIN_WIDTH`] cells), the landing zone and the per-file gauges, in that order of
/// importance.
pub fn render(frame: &mut Frame, model: &ProgressModel) {
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1 + u16::from(model.stopping)),
    ])
    .areas(frame.area());
    header(frame, head, model);
    let keys = if model.stopping {
        let [status, keys] = Layout::vertical([Constraint::Length(1); 2]).areas(foot);
        let line = Span::styled(STOPPING, Style::new().fg(Color::Yellow));
        frame.render_widget(Paragraph::new(line), status);
        keys
    } else {
        foot
    };
    theme::key_bar(frame, keys, &KEYS);
    dock(frame, body, model);
}

/// `<command> · docking`, cut so it never runs into the stats, and the stats right-aligned.
fn header(frame: &mut Frame, area: Rect, model: &ProgressModel) {
    let cap = match &model.rate_cap {
        Some(cap) => format!("cap {}", clean(cap)),
        None => "no cap".to_owned(),
    };
    let stats = format!("{} segments · {cap} · resumable ", model.segments);
    let stats_width = u16::try_from(stats.chars().count()).unwrap_or(u16::MAX);
    let brand_width = u16::try_from(theme::BRAND.chars().count()).unwrap_or(u16::MAX);
    let room = area
        .width
        .saturating_sub(stats_width)
        .saturating_sub(brand_width);
    let command = if room == 0 {
        String::new()
    } else {
        truncate(
            &format!("{}{DOCKING}", clean(&model.command)),
            usize::from(room),
        )
    };
    theme::header(frame, area, &command, vec![Span::styled(stats, dim())]);
}

/// The body: the release lines, then what fits of the gauge, the tiles, the landing zone and
/// the per-file gauges.
fn dock(frame: &mut Frame, area: Rect, model: &ProgressModel) {
    let release = release_lines(model, area.width);
    let event = model.event.as_ref();
    // The overall gauge is kept before the release lines are.
    let panel = if event.is_some() {
        PANEL_HEIGHT.min(area.height)
    } else {
        0
    };
    let release_height = u16::try_from(release.len())
        .unwrap_or(u16::MAX)
        .min(area.height - panel);
    let mut left = area.height - panel - release_height;
    let tiles = if event.is_some() && left >= TILE_HEIGHT {
        TILE_HEIGHT
    } else {
        0
    };
    left -= tiles;
    let land = if tiles > 0 && model.landing.is_some() && left >= PANEL_HEIGHT {
        PANEL_HEIGHT
    } else {
        0
    };
    left -= land;
    // The per-file gauges go before the landing zone, so none show while it is dropped.
    let files = event.map_or(&[][..], |e| e.files.as_slice());
    let own_gauges = if files.len() > 1 && tiles > 0 && (model.landing.is_none() || land > 0) {
        usize::from(left).min(files.len())
    } else {
        0
    };
    let mut y = area.y;
    let mut next = |height: u16| {
        let rect = Rect { y, height, ..area };
        y += height;
        rect
    };
    frame.render_widget(Paragraph::new(release), next(release_height));
    let Some(event) = event else { return };
    let panel_area = next(panel + u16::try_from(own_gauges).unwrap_or(0));
    progress_panel(
        frame,
        panel_area,
        event,
        &files[..own_gauges.min(files.len())],
    );
    if tiles > 0 {
        tile_row(frame, next(tiles), model, event);
    }
    if land > 0
        && let Some(folder) = &model.landing
    {
        landing(frame, next(land), folder);
    }
}

/// The blank line, the release in bold, the facts dim and, with exactly one file in flight,
/// its name dim; each cut to the width.
fn release_lines(model: &ProgressModel, width: u16) -> Vec<Line<'static>> {
    let room = usize::from(width.saturating_sub(1));
    let line = |text: &str, style: Style| {
        Line::from(Span::styled(
            format!(" {}", truncate(&clean(text), room)),
            style,
        ))
    };
    let mut lines = vec![
        Line::raw(""),
        line(&model.title, Style::new().add_modifier(Modifier::BOLD)),
    ];
    if let Some(facts) = &model.facts {
        lines.push(line(facts, dim()));
    }
    if let Some(event) = &model.event
        && let [only] = event.files.as_slice()
    {
        lines.push(line(&only.name, dim()));
    }
    lines
}

/// The `PROGRESS` panel: the overall gauge, then one gauge for each of `files` shown.
fn progress_panel(
    frame: &mut Frame,
    area: Rect,
    event: &ProgressEvent,
    files: &[usenaut_core::download::FileProgress],
) {
    let block = theme::panel("PROGRESS");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let row = |i: u16| Rect {
        y: inner.y + i,
        height: 1,
        ..inner
    };
    let overall = percent(event.bytes_done, event.total).min(100);
    frame.render_widget(
        Gauge::default()
            .gauge_style(gauge_style())
            .ratio(ratio(event.bytes_done, event.total))
            .label(format!(
                "{} / {} · {overall}%",
                human(event.bytes_done as f64),
                human(event.total as f64)
            )),
        row(0),
    );
    for (i, file) in files.iter().enumerate() {
        let percent = format!("{}%", percent(file.bytes_done, file.total).min(100));
        let room = usize::from(inner.width).saturating_sub(percent.chars().count() + 2);
        let label = format!("{}  {percent}", truncate(&clean(&file.name), room));
        frame.render_widget(
            Gauge::default()
                .gauge_style(gauge_style())
                .ratio(ratio(file.bytes_done, file.total))
                .label(label),
            row(u16::try_from(i + 1).unwrap_or(u16::MAX)),
        );
    }
}

/// One big-number tile: a title, a bold value and a dim line.
struct Tile {
    title: &'static str,
    value: String,
    colour: Color,
    note: String,
}

/// As many of the four tiles as there are 24-cell columns, the last dropped first, in equal
/// columns.
fn tile_row(frame: &mut Frame, area: Rect, model: &ProgressModel, event: &ProgressEvent) {
    let rate = if event.bytes_per_sec.is_finite() && event.bytes_per_sec > 0.0 {
        event.bytes_per_sec
    } else {
        0.0
    };
    let cap = match &model.rate_cap {
        Some(cap) => format!("under the {} cap", clean(cap)),
        None => "no cap".to_owned(),
    };
    let tiles = [
        Tile {
            title: "FETCHED",
            value: human(event.bytes_done as f64),
            colour: theme::RESOLUTION,
            note: format!(
                "of {} · {}%",
                human(event.total as f64),
                percent(event.bytes_done, event.total).min(100)
            ),
        },
        Tile {
            title: "RATE",
            value: format!("{}/s", human(rate)),
            colour: Color::Reset,
            note: cap,
        },
        Tile {
            title: "ETA",
            value: eta(event).map_or_else(|| "…".to_owned(), clock),
            colour: Color::Reset,
            note: KEEPS_THE_PART.to_owned(),
        },
        Tile {
            title: "FILES",
            value: format!("{} in flight", event.files.len()),
            colour: Color::Reset,
            note: String::new(),
        },
    ];
    let shown = usize::from((area.width / TILE_MIN_WIDTH).clamp(1, MAX_TILES));
    let columns = Layout::horizontal(vec![Constraint::Fill(1); shown]).split(area);
    for (tile, column) in tiles.iter().zip(columns.iter()) {
        let block = theme::panel(tile.title);
        let inner = block.inner(*column);
        frame.render_widget(block, *column);
        let room = usize::from(inner.width);
        let lines = vec![
            Line::styled(
                truncate(&tile.value, room),
                Style::new().fg(tile.colour).add_modifier(Modifier::BOLD),
            ),
            Line::styled(truncate(&tile.note, room), dim()),
        ];
        frame.render_widget(Paragraph::new(lines).centered(), inner);
    }
}

/// The `LANDING ZONE` panel: the folder, its last component in green.
fn landing(frame: &mut Frame, area: Rect, folder: &str) {
    let block = theme::panel("LANDING ZONE");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let folder = clean(folder);
    let folder = folder.trim_end_matches('/');
    let full = format!("{folder}/");
    let shown: Vec<char> = truncate(&full, usize::from(inner.width)).chars().collect();
    // The last component starts after the last `/` of the folder, and ends before the one
    // appended to it.
    let last_starts = folder
        .rfind('/')
        .map_or(0, |at| folder[..=at].chars().count());
    let last_ends = folder.chars().count();
    let part = |from: usize, to: usize| -> String {
        shown[from.min(shown.len())..to.min(shown.len())]
            .iter()
            .collect()
    };
    let line = Line::from(vec![
        Span::styled(part(0, last_starts), dim()),
        Span::styled(
            part(last_starts, last_ends),
            Style::new().fg(theme::RESOLUTION),
        ),
        Span::styled(part(last_ends, shown.len()), dim()),
    ]);
    frame.render_widget(Paragraph::new(line), inner);
}

fn ratio(done: u64, total: u64) -> f64 {
    if total == 0 {
        1.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0)
    }
}

/// `42 s`, `3 m 5 s` or `1 h 2 m`: seconds under a minute, minutes and seconds under an hour,
/// hours and minutes from there.
fn clock(left: Duration) -> String {
    let secs = left.as_secs();
    match (secs / 3600, secs / 60 % 60, secs % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} m {s} s"),
        (h, m, _) => format!("{h} h {m} m"),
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
