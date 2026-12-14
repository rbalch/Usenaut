//! The DROPPED panel, which counts the rows the hard filter threw away by reason, and the
//! DROPPED ROWS list, which names them.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::ShortlistModel;
use super::shortlist::{cells, clean, truncate};
use super::theme;

/// Lines the DROPPED panel takes, its borders included.
pub const PANEL_HEIGHT: u16 = 6;
/// The most reasons the panel shows.
const REASONS_SHOWN: usize = 4;
/// Cells a reason is left-aligned in.
const REASON_WIDTH: usize = 15;
/// Cells of a line that are not the bar: the reason column, a space and the count.
const BAR_OVERHEAD: u16 = 22;
const BAR: &str = "▆";

/// The panel under WHY: a red bar per common reason, scaled to the commonest, then its count.
pub fn render_dropped_panel(frame: &mut Frame, area: Rect, model: &ShortlistModel) {
    let dim = Style::new().fg(theme::DIM);
    let title = if model.dropped == 0 {
        "DROPPED".to_owned()
    } else {
        format!("{} DROPPED · top reasons", model.dropped)
    };
    let block = theme::panel(&title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if model.dropped == 0 {
        frame.render_widget(Paragraph::new(Line::styled("nothing dropped", dim)), inner);
        return;
    }
    let longest = model.dropped_reasons.iter().map(|r| r.1).max().unwrap_or(1);
    let width = usize::from(inner.width.saturating_sub(BAR_OVERHEAD));
    let lines: Vec<Line> = model
        .dropped_reasons
        .iter()
        .take(REASONS_SHOWN)
        .map(|(reason, n)| {
            let bar = (width * n / longest.max(1)).max(1);
            let reason = truncate(&clean(reason), REASON_WIDTH);
            let pad = REASON_WIDTH.saturating_sub(reason.chars().map(cells).sum());
            Line::from(vec![
                Span::raw(format!("{reason}{}", " ".repeat(pad))),
                Span::styled(BAR.repeat(bar), Style::new().fg(theme::PENALTY)),
                Span::styled(format!(" {n}"), dim),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The list that takes WHY's place on `d`: one line per dropped row, scrolled by `scroll`. A
/// line too wide for the panel loses the end of the name, never its reasons.
pub fn render_dropped_list(frame: &mut Frame, area: Rect, model: &ShortlistModel, scroll: u16) {
    let block = theme::panel("DROPPED ROWS");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = usize::from(inner.width);
    // The scroll stops where the last row is on the last line, whatever it was left at.
    let furthest = model
        .dropped_rows
        .len()
        .saturating_sub(usize::from(inner.height));
    let scroll = usize::from(scroll).min(furthest);
    let lines: Vec<Line> = model
        .dropped_rows
        .iter()
        .skip(scroll)
        .take(usize::from(inner.height))
        .map(|row| {
            let reasons: Vec<String> = row.reasons.iter().map(|r| clean(r)).collect();
            let reasons = format!(" [{}]", reasons.join(", "));
            let room = width.saturating_sub(reasons.chars().map(cells).sum());
            Line::from(vec![
                Span::raw(truncate(&clean(&row.name), room)),
                Span::styled(reasons, Style::new().fg(theme::DIM)),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}
