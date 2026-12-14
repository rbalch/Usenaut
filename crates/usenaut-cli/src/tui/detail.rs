//! The detail pane under the table: why the selected row is where it is.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::RowView;
use super::shortlist::{ViewState, clean};

/// The warning style of the `⚠ suspicious` line.
const WARNING: Style = Style::new().fg(Color::Yellow);

/// Draw the pane for `row` in `area`: its grade, the LLM's reason, the suspicion flag and how it
/// was found; or, while `state.explaining`, the row's score breakdown, scrolled by `state.scroll`.
/// Every line is cleaned of control characters here, whatever built the model.
pub fn render_detail(frame: &mut Frame, area: Rect, row: &RowView, state: &ViewState) {
    if state.explaining && !row.breakdown.is_empty() {
        let lines: Vec<Line> = row.breakdown.iter().map(|l| Line::raw(clean(l))).collect();
        let last = lines.len().saturating_sub(usize::from(area.height));
        let scroll = usize::from(state.scroll).min(last);
        let scroll = u16::try_from(scroll).unwrap_or(u16::MAX);
        frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), area);
        return;
    }
    let mut lines = vec![Line::raw(clean(&row.grade))];
    if let Some(reason) = &row.reason {
        lines.push(Line::raw(format!("LLM: {}", clean(reason))));
    }
    if let Some(flag) = &row.suspicious {
        lines.push(Line::styled(
            format!("⚠ suspicious: {}", clean(flag)),
            WARNING,
        ));
    }
    if let Some(found) = &row.found_by {
        lines.push(Line::raw(clean(found)));
    }
    frame.render_widget(Paragraph::new(lines), area);
}
