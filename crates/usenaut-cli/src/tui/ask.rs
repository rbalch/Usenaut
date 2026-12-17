use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    layout::{Constraint, Flex, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};
use std::ops::Range;
use usenaut_core::agent::Question;

use super::{shortlist::clean, theme};

/// Wrap on word boundaries, keeping all the cleaned text visible before enabling a choice.
fn prompt_lines(text: &str, width: usize) -> Option<Vec<Line<'static>>> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0;
    for word in text.split_whitespace() {
        let cells = Line::raw(word).width();
        if cells > width {
            return None;
        }
        if used > 0 && used + 1 + cells > width {
            lines.push(Line::raw(std::mem::take(&mut current)));
            used = 0;
        }
        if used > 0 {
            current.push(' ');
            used += 1;
        }
        current.push_str(word);
        used += cells;
    }
    if !current.is_empty() {
        lines.push(Line::raw(current));
    }
    Some(lines)
}

pub fn render_ask(frame: &mut Frame, question: &Question, selected: usize) {
    let _ = draw_ask(frame, question, selected);
}

pub(crate) fn draw_ask(frame: &mut Frame, question: &Question, selected: usize) -> Range<usize> {
    let panel_width = frame.area().width;
    let max_height = frame.area().height;
    let options: Vec<_> = question
        .options
        .iter()
        .enumerate()
        .map(|(i, option)| {
            let style = if i == selected {
                Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else {
                Style::new()
            };
            let mut spans = vec![Span::styled(
                format!("{}  {}", i + 1, clean(&option.text)),
                style,
            )];
            if !option.backed_by.is_empty() {
                spans.push(Span::styled(
                    format!("  {}", clean(&option.backed_by)),
                    Style::new().fg(theme::DIM),
                ));
            }
            Line::from(spans)
        })
        .collect();
    let longest = options.iter().map(Line::width).max().unwrap_or(0);
    let question_text = clean(&question.text);
    let longest_word = question_text
        .split_whitespace()
        .map(|word| Line::raw(word).width())
        .max()
        .unwrap_or(0);
    let desired_width = (longest.max(longest_word) + 2).max(96);
    let width = panel_width.min(u16::try_from(desired_width).unwrap_or(u16::MAX));
    let inner_width = usize::from(width.saturating_sub(2));
    let prompt = (inner_width >= 12 && longest <= inner_width)
        .then(|| prompt_lines(&question_text, inner_width))
        .flatten();
    let Some(prompt) =
        prompt.filter(|lines| !lines.is_empty() && lines.len() + 4 <= usize::from(max_height))
    else {
        let area = frame.area();
        frame.render_widget(Clear, area);
        frame.render_widget(
            Paragraph::new("Resize to read the question. Esc stops."),
            area,
        );
        return 0..0;
    };
    let roomy = usize::from(max_height) >= prompt.len() + options.len() + 4;
    let footer = usize::from(roomy) + 1;
    let space = usize::from(max_height).saturating_sub(prompt.len() + footer + 2);
    let rows = space.min(options.len());
    let first = selected.saturating_add(1).saturating_sub(rows);
    let visible = first..first + rows;
    let height = u16::try_from(prompt.len() + rows + footer + 2).unwrap_or(max_height);
    let [vertical] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(frame.area());
    let [area] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(vertical);
    let block = ratatui::widgets::Block::bordered()
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(Style::new().fg(Color::Yellow))
        .title(Span::styled(
            " INKLING ASKS ",
            Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let [prompt_area, choices, keys] = Layout::vertical([
        Constraint::Length(u16::try_from(prompt.len()).unwrap_or(0)),
        Constraint::Min(0),
        Constraint::Length(u16::try_from(footer).unwrap_or(1)),
    ])
    .areas(inner);
    frame.render_widget(Paragraph::new(prompt), prompt_area);
    frame.render_widget(
        Paragraph::new(
            options
                .into_iter()
                .skip(first)
                .take(rows)
                .collect::<Vec<_>>(),
        ),
        choices,
    );
    frame.render_widget(
        Paragraph::new(if roomy {
            "\n ↑↓/jk move · enter choose · esc stop"
        } else {
            "↑↓ move · esc stop"
        })
        .style(Style::new().fg(theme::DIM)),
        keys,
    );
    visible
}

pub(crate) fn on_drawn_key(
    question: &Question,
    selected: usize,
    key: KeyEvent,
    visible: Range<usize>,
) -> AskOutcome {
    let row = match key.code {
        KeyCode::Enter => Some(selected),
        KeyCode::Char(d @ '1'..='5') => Some(usize::from(d as u8 - b'1')),
        _ => None,
    };
    if row.is_some_and(|i| !visible.contains(&i))
        || (visible.is_empty() && key.code != KeyCode::Esc)
    {
        return AskOutcome::Ignored;
    }
    on_ask_key(question, selected, key)
}

#[derive(Debug, PartialEq, Eq)]
pub enum AskOutcome {
    Move(usize),
    Answer(usize),
    Stop,
    Ignored,
}

pub fn on_ask_key(question: &Question, selected: usize, key: KeyEvent) -> AskOutcome {
    if key.modifiers != KeyModifiers::NONE || key.kind != KeyEventKind::Press {
        return AskOutcome::Ignored;
    }
    let answer = |i: usize| match question.options.get(i) {
        Some(option) if option.id == "stop" => AskOutcome::Stop,
        Some(_) => AskOutcome::Answer(i),
        None => AskOutcome::Ignored,
    };
    match key.code {
        KeyCode::Enter => answer(selected),
        KeyCode::Char(c @ '1'..='5') => answer(usize::from(c as u8 - b'1')),
        KeyCode::Esc => AskOutcome::Stop,
        KeyCode::Up | KeyCode::Char('k') => AskOutcome::Move(selected.saturating_sub(1)),
        KeyCode::Down | KeyCode::Char('j') => {
            AskOutcome::Move((selected + 1).min(question.options.len().saturating_sub(1)))
        }
        _ => AskOutcome::Ignored,
    }
}
