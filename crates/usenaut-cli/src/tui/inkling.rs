use super::{
    shortlist::clean,
    theme,
    thinking::{Thinking, render_thinking_sonar},
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::time::Instant;
use usenaut_core::agent::{Move, StepRecord};

pub struct InklingModel {
    pub header: String,
    pub rules: Vec<String>,
    pub steps: Vec<StepRecord>,
    pub cap: usize,
    pub thinking: Option<Thinking>,
}

pub fn render_inkling(frame: &mut Frame, model: &InklingModel, now: Instant) {
    let area = frame.area();
    let [title, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    let rules_height = (model.rules.len() as u16)
        .saturating_add(2)
        .min((body.height / 3).max(3));
    let [rules, agent] =
        Layout::vertical([Constraint::Length(rules_height), Constraint::Min(0)]).areas(body);
    let current = model
        .steps
        .last()
        .filter(|step| step.question.is_some() && step.chosen.is_none())
        .map_or_else(|| (model.steps.len() + 1).min(model.cap), |step| step.n);
    theme::header(
        frame,
        title,
        &clean(&model.header),
        vec![Span::raw(format!(
            "step {current} of at most {}",
            model.cap
        ))],
    );
    let left = theme::panel("RULES · first pass");
    let right = theme::panel("INKLING");
    let rules_box = left.inner(rules);
    let rows = right.inner(agent);
    frame.render_widget(left, rules);
    frame.render_widget(right, agent);
    frame.render_widget(
        Paragraph::new(
            model
                .rules
                .iter()
                .map(|line| Line::raw(clean(line)))
                .collect::<Vec<_>>(),
        ),
        rules_box,
    );
    let reserved = 2 * u16::from(model.thinking.is_some());
    let height = rows.height.saturating_sub(reserved);
    let first = model.steps.len().saturating_sub(usize::from(height / 2));
    let mut lines = Vec::new();
    for step in model.steps.iter().skip(first) {
        if step.question.is_some() {
            lines.push(Line::raw(clean(&step.line())));
            lines.push(Line::styled(
                step.choice_line()
                    .map_or_else(String::new, |line| clean(&line)),
                Style::new().fg(theme::DIM),
            ));
            continue;
        }
        let color = if step.kept == 0 {
            Color::Red
        } else if step.meets_bar {
            Color::Green
        } else {
            Color::Yellow
        };
        let mut spans = vec![Span::raw(format!("step {} · ", step.n))];
        if let Some(movement) = &step.mv {
            let label = movement.description();
            let kind = match movement {
                Move::Search { .. } => "search",
                Move::Season { .. } => "season",
                _ => &label,
            };
            spans.push(Span::styled(clean(kind), Style::new().fg(Color::Cyan)));
            spans.push(Span::raw(clean(&label[kind.len()..])));
            if *movement != Move::Stop {
                spans.push(Span::raw(" → "));
                spans.push(Span::styled(clean(&step.outcome()), Style::new().fg(color)));
            }
        } else {
            spans.push(Span::styled("(no usable answer)", Style::new().fg(color)));
        }
        lines.push(Line::from(spans));
        lines.push(Line::styled(
            format!("  why: {}", clean(&step.reason)),
            Style::new().fg(theme::DIM),
        ));
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(rows.x, rows.y, rows.width, height),
    );
    if let Some(thinking) = &model.thinking
        && rows.height >= 2
    {
        render_thinking_sonar(
            frame,
            Rect::new(rows.x, rows.y + height, rows.width, 2),
            thinking,
            now,
        );
    }
}

/// Put the outcome before any query so the sonar can show it in a narrow strip.
pub fn sonar_fact(step: &StepRecord) -> String {
    let outcome = if step.failed {
        "lookup failed".into()
    } else if step.meets_bar {
        format!("{} kept · meets bar", step.kept)
    } else if step.mv.is_none() {
        "no usable answer".into()
    } else {
        format!("{} kept", step.kept)
    };
    format!("step {} · {outcome}", step.n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn header_move_status_and_reason_have_distinct_cues() -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(120, 18))?;
        let model = InklingModel {
            header: "rick and morty s01".into(),
            rules: vec![],
            steps: vec![StepRecord {
                n: 1,
                mv: Some(Move::Search {
                    query: "rick and morty season 1".into(),
                }),
                reason: "try the long form".into(),
                kept: 2,
                ..StepRecord::default()
            }],
            cap: 3,
            thinking: None,
        };
        terminal.draw(|frame| render_inkling(frame, &model, Instant::now()))?;
        let buffer = terminal.backend().buffer();
        for (text, color) in [
            ("USENAUT", Color::Green),
            ("rick and morty s01", theme::DIM),
            ("search", Color::Cyan),
            ("2 kept", Color::Yellow),
            ("try the long form", theme::DIM),
        ] {
            let matching = buffer
                .content
                .chunks(120)
                .flat_map(|row| {
                    let line = row.iter().map(|cell| cell.symbol()).collect::<String>();
                    line.match_indices(text)
                        .map(|(byte, _)| row[line[..byte].chars().count()].fg)
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            assert_eq!(matching, [color], "{text}");
        }
        let top = buffer.content[..120]
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(top.contains("step 2 of at most 3"));
        assert_eq!(sonar_fact(&model.steps[0]), "step 1 · 2 kept");
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn pending_question_keeps_its_step_in_the_header() -> Result<(), Box<dyn std::error::Error>> {
    use ratatui::{Terminal, backend::TestBackend};
    let model = InklingModel {
        header: "Sample".into(),
        rules: vec![],
        cap: 3,
        thinking: None,
        steps: vec![StepRecord {
            n: 1,
            mv: Some(usenaut_core::agent::Move::Ask),
            question: Some("What next?".into()),
            ..StepRecord::default()
        }],
    };
    let mut terminal = Terminal::new(TestBackend::new(140, 38))?;
    terminal.draw(|frame| render_inkling(frame, &model, Instant::now()))?;
    let frame = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(frame.contains("step 1 · asked: What next?"));
    assert!(frame.contains("step 1 of at most 3"));
    Ok(())
}
