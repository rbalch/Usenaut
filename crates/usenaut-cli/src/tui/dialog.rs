//! The yes/no dialog for fetching again what history says was already downloaded.

use ratatui::Frame;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use super::shortlist::clean;

/// The answer to the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
}

/// The question under the dialog's lines.
const QUESTION: &str = "Fetch it again? [y/N]";

/// Draw the dialog: `lines`, then `Fetch it again? [y/N]`, centred. The question is never cut:
/// its row and the blank above it are reserved, and the lines above get what is left, cut
/// into rows of the box's width and ended with `…` when they do not all fit.
pub fn render_confirm(frame: &mut Frame, lines: &[String]) {
    let area = frame.area();
    let inner_width = usize::from(area.width.saturating_sub(2)).max(1);
    let inner_height = usize::from(area.height.saturating_sub(2));
    let cleaned: Vec<String> = lines.iter().map(|l| clean(l)).collect();
    let wanted = cleaned
        .iter()
        .map(|l| columns(l))
        .chain([columns(QUESTION)])
        .max()
        .unwrap_or(0);
    let width = wanted.min(inner_width);
    let mut body: Vec<String> = cleaned.iter().flat_map(|l| rows(l, width)).collect();
    // The blank row and the question come first; a screen too short for the blank drops it.
    let room = inner_height.saturating_sub(2);
    if body.len() > room {
        body.truncate(room);
        if let Some(last) = body.last_mut() {
            while columns(last) + 1 > width && last.pop().is_some() {}
            last.push('…');
        }
    }
    let mut text: Vec<Line> = body.into_iter().map(Line::raw).collect();
    if inner_height >= 2 {
        text.push(Line::raw(""));
    }
    text.push(Line::raw(QUESTION));
    let box_width = u16::try_from(width + 2).unwrap_or(u16::MAX).min(area.width);
    let box_height = u16::try_from(text.len() + 2)
        .unwrap_or(u16::MAX)
        .min(area.height);
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(box_height),
        Constraint::Fill(1),
    ])
    .areas(area);
    let [_, boxed, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(box_width),
        Constraint::Fill(1),
    ])
    .areas(middle);
    frame.render_widget(Clear, boxed);
    frame.render_widget(Paragraph::new(text).block(Block::bordered()), boxed);
}

/// Display columns `text` takes.
fn columns(text: &str) -> usize {
    Span::raw(text).width()
}

/// `line` cut into rows of at most `width` display columns. A row ends after a `/` or before a
/// space when one falls in it, so a path splits between its parts; a token longer than the row
/// is cut hard. Every row takes at least one character, so the cutting always ends.
fn rows(line: &str, width: usize) -> Vec<String> {
    let mut left: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    loop {
        let mut taken = 0;
        let mut used = 0;
        for c in &left {
            let w = columns(&c.to_string());
            if used + w > width && taken > 0 {
                break;
            }
            used += w;
            taken += 1;
        }
        if taken == left.len() {
            out.push(left.iter().collect());
            return out;
        }
        // Where the row may end: after a `/`, or before a space (which is dropped).
        let end = (1..=taken)
            .rev()
            .find(|&i| left[i - 1] == '/' || left.get(i) == Some(&' '))
            .unwrap_or(taken);
        out.push(left[..end].iter().collect());
        left.drain(..end);
        if left.first() == Some(&' ') {
            left.remove(0);
        }
        if left.is_empty() {
            return out;
        }
    }
}

/// Only a plain `y` or `Y` says yes, as at the prompt: Ctrl-Y and Alt-Y do not.
pub fn on_confirm_key(key: KeyEvent) -> Answer {
    match key.code {
        KeyCode::Char('y' | 'Y')
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            Answer::Yes
        }
        _ => Answer::No,
    }
}

/// What an event answers: a key press does, by `on_confirm_key`; a key release, a resize or
/// anything else answers nothing, and the dialog reads again.
pub fn answer_for(event: &Event) -> Option<Answer> {
    match event {
        Event::Key(key) if key.kind != KeyEventKind::Release => Some(on_confirm_key(*key)),
        _ => None,
    }
}
