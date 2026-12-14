//! The WHY panel: why the selected row is where it is.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::shortlist::{ViewState, clean};
use super::theme::{self, component_colour};
use super::{PartView, RowView};

/// The title of the panel for `row`: `WHY #n · group res source`, with a `-` field left out.
pub fn why_title(row: &RowView) -> String {
    let fields: Vec<String> = [&row.group, &row.resolution, &row.source]
        .into_iter()
        .filter(|f| f.as_str() != "-" && !f.is_empty())
        .map(|f| clean(f))
        .collect();
    if fields.is_empty() {
        format!("WHY #{}", row.number)
    } else {
        format!("WHY #{} · {}", row.number, fields.join(" "))
    }
}

/// Draw the panel's contents for `row` in `area`: one line per score part, the total and the
/// facts; or, while `state.explaining`, the row's score breakdown, scrolled by `state.scroll`.
/// `bar` is the user's resolution bar, which the grade fact names. Every string is cleaned of
/// control characters here, whatever built the model.
pub fn render_detail(frame: &mut Frame, area: Rect, row: &RowView, bar: &str, state: &ViewState) {
    if state.explaining && !row.breakdown.is_empty() {
        let lines: Vec<Line> = row.breakdown.iter().map(|l| Line::raw(clean(l))).collect();
        let last = lines.len().saturating_sub(usize::from(area.height));
        let scroll = usize::from(state.scroll).min(last);
        let scroll = u16::try_from(scroll).unwrap_or(u16::MAX);
        frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), area);
        return;
    }
    let mut lines: Vec<Line> = row.parts.iter().map(part_line).collect();
    lines.push(Line::styled(
        format!("{:>4} total", format!("={}", row.score)),
        Style::new()
            .fg(theme::RESOLUTION)
            .add_modifier(Modifier::BOLD),
    ));
    lines.push(Line::raw(""));
    if let Some(found) = &row.found_by {
        lines.push(Line::raw(clean(found)));
    }
    if !row.grade.is_empty() {
        let verdict = if row.meets_bar { "meets" } else { "below" };
        lines.push(Line::raw(format!(
            "grade {} · {verdict} your {} bar",
            clean(&row.grade),
            clean(bar)
        )));
    }
    if let Some(reason) = &row.reason {
        lines.push(Line::raw(format!("LLM: {}", clean(reason))));
    }
    if let Some(flag) = &row.suspicious {
        lines.push(Line::styled(
            format!("⚠ suspicious: {}", clean(flag)),
            Style::new().fg(theme::AUDIO),
        ));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

/// `+40 ■ resolution 2160p`: the points, the part's colour, its name and detail.
fn part_line(part: &PartView) -> Line<'static> {
    let (text, style) = match part.points {
        0 => ("0".to_owned(), Style::new().fg(theme::DIM)),
        p if p < 0 => (
            format!("−{}", p.unsigned_abs()),
            Style::new().fg(theme::PENALTY),
        ),
        p => (format!("+{p}"), Style::new()),
    };
    let mut spans = vec![
        Span::styled(format!("{text:>4}"), style.add_modifier(Modifier::BOLD)),
        Span::raw(" "),
        Span::styled(
            "■",
            Style::new().fg(component_colour(&part.component, part.points)),
        ),
        Span::raw(format!(" {}", clean(&part.component))),
    ];
    if !part.detail.is_empty() {
        spans.push(Span::raw(format!(" {}", clean(&part.detail))));
    }
    Line::from(spans)
}
