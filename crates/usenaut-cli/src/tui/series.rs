//! The full-show season chooser.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use usenaut_core::get::{SeasonRow, SeriesSession};

use super::shortlist::{clean, truncate};
use super::theme;
use super::{KeyCode, KeyEvent};

pub struct SeriesModel {
    left: String,
    right: String,
    searched: Option<String>,
    rows: Vec<SeasonRow>,
    banners: Vec<String>,
}

impl SeriesModel {
    pub fn from_series(series: &SeriesSession, typed: &str) -> Self {
        let show = clean(&series.show.name);
        let year = series
            .show
            .premiered_year
            .map_or_else(String::new, |year| format!(" ({year})"));
        let episodes: u64 = series.rows.iter().map(|row| u64::from(row.aired)).sum();
        Self {
            left: format!("\"{}\" · {}", clean(typed), clean(&series.reason)),
            right: format!(
                "{show}{year} · {} seasons · {episodes} episodes",
                series.rows.len()
            ),
            searched: series.searched_line().as_deref().map(clean),
            rows: series.rows.clone(),
            banners: series.banners.iter().map(|line| clean(line)).collect(),
        }
    }

    pub fn opening(&self) -> usize {
        self.rows.iter().rposition(|row| row.found > 0).unwrap_or(0)
    }

    pub fn header_right(&self) -> String {
        self.right.clone()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SeriesOutcome {
    Desperate,
    Move(usize),
    Open(u32),
    Quit,
    Ignored,
}

pub fn on_series_key(model: &SeriesModel, selected: usize, key: KeyEvent) -> SeriesOutcome {
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => SeriesOutcome::Move(selected.saturating_sub(1)),
        KeyCode::Down | KeyCode::Char('j') => {
            SeriesOutcome::Move((selected + 1).min(model.rows.len().saturating_sub(1)))
        }
        KeyCode::Enter => model
            .rows
            .get(selected)
            .map_or(SeriesOutcome::Ignored, |row| {
                SeriesOutcome::Open(row.season)
            }),
        KeyCode::Char('D') => SeriesOutcome::Desperate,
        KeyCode::Char('q') | KeyCode::Esc => SeriesOutcome::Quit,
        _ => SeriesOutcome::Ignored,
    }
}

pub fn render_series(
    frame: &mut Frame,
    model: &SeriesModel,
    selected: usize,
    banner: Option<&str>,
) {
    let area = frame.area();
    let [header, body, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);
    let right = truncate(&model.right, usize::from(area.width / 2));
    theme::header(
        frame,
        header,
        &model.left,
        vec![Span::styled(right, Style::new().fg(theme::DIM))],
    );
    let panel = theme::panel("SEASONS");
    let inner = panel.inner(body);
    frame.render_widget(panel, body);
    let bar_visible = area.width >= 100;
    let note_visible = area.width >= 90;
    let mut notices: Vec<_> = model
        .banners
        .iter()
        .cloned()
        .chain(banner.map(clean))
        .collect();
    let height = usize::from(inner.height);
    let notice_count = notices.len().min(height.saturating_sub(1));
    let last_notices = notices.split_off(notices.len() - notice_count);
    // Keep a season row visible while giving notices priority over headings and footer.
    let spare = height.saturating_sub(notice_count + 1);
    let mut lines = Vec::new();
    if spare > 0 {
        lines.push(Line::styled(
            if note_visible {
                "    season  eps  found   best    notes"
            } else {
                "    season  eps  found   best"
            },
            Style::new().fg(theme::DIM),
        ));
    }
    if spare > 1 {
        lines.push(Line::default());
    }
    let footer = model.searched.as_ref().filter(|_| spare >= 4);
    let reserved = lines.len() + 2 * usize::from(footer.is_some()) + notice_count;
    let row_height = height.saturating_sub(reserved);
    let first = selected.saturating_add(1).saturating_sub(row_height);
    lines.extend(
        model
            .rows
            .iter()
            .enumerate()
            .skip(first)
            .take(row_height)
            .map(|(i, row)| row_line(row, i == selected, bar_visible, note_visible)),
    );
    if let Some(searched) = footer {
        lines.push(Line::default());
        lines.push(Line::styled(
            format!("    {searched}"),
            Style::new().fg(theme::DIM),
        ));
    }
    lines.extend(
        last_notices
            .into_iter()
            .map(|line| Line::styled(format!("    {line}"), Style::new().fg(theme::DIM))),
    );
    frame.render_widget(Paragraph::new(lines), inner);
    frame.render_widget(
        Paragraph::new(theme::key_bar_spaced(&[
            ("↑↓", "season"),
            ("enter", "open its plan"),
            ("D", "desperate"),
            ("q", "quit"),
        ])),
        keys,
    );
}

fn row_line(
    row: &SeasonRow,
    selected: bool,
    bar_visible: bool,
    note_visible: bool,
) -> Line<'static> {
    let color = match (row.found, row.aired) {
        (0, _) => Color::Red,
        (found, aired) if found == aired => Color::Green,
        _ => Color::Yellow,
    };
    let mark = if selected { " ▌  " } else { "    " };
    let found = format!("{}/{}", row.found, row.aired);
    let best = row
        .best
        .map_or_else(|| "—".to_owned(), |best| format!("{best}p"));
    let mut spans = vec![
        Span::raw(format!("{mark}s{:02}     {:>2}   ", row.season, row.aired)),
        Span::styled(format!("{found:<7}"), Style::new().fg(color)),
        Span::raw(format!("{best:<8}")),
    ];
    if bar_visible {
        let per_cell = row.aired.div_ceil(10).max(1);
        let cells = row.found.div_ceil(per_cell).min(10) as usize;
        spans.push(Span::styled("■".repeat(cells), Style::new().fg(color)));
        spans.push(Span::styled(
            "·".repeat(10 - cells),
            Style::new().fg(theme::DIM),
        ));
        spans.push(Span::raw("  "));
    }
    if note_visible {
        spans.push(Span::styled(clean(&row.note), Style::new().fg(theme::DIM)));
    }
    let line = Line::from(spans);
    if selected {
        line.style(Style::new().bg(theme::SELECTED_BG))
    } else {
        line
    }
}
