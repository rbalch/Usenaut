//! Inkling's activity and its display.

use std::time::{Duration, Instant};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;

use super::shortlist::clean;

const MAX_FIELD: u16 = 44;
const CELL_MS: u128 = 100;
const RING_MS: u128 = 900;
const ECHO_MS: u128 = 700;

#[derive(Debug, Clone, PartialEq)]
pub struct Thinking {
    pub label: String,
    pub started: Instant,
    pub facts: Vec<String>,
}

/// The moon turns once every four frames, one frame per 200 ms.
pub fn moon_frame(elapsed: Duration) -> char {
    ['◜', '◝', '◞', '◟'][((elapsed.as_millis() / 200) % 4) as usize]
}

fn suffix(thinking: &Thinking, elapsed: Duration) -> String {
    format!(
        "inkling · {} · {} s",
        clean(&thinking.label),
        elapsed.as_secs()
    )
}

pub fn thinking_line(thinking: &Thinking, now: Instant) -> Line<'static> {
    let elapsed = now.saturating_duration_since(thinking.started);
    Line::from(format!(
        "{}◉ {}",
        moon_frame(elapsed),
        suffix(thinking, elapsed)
    ))
}

/// Draw two rows, with fact names above the sonar as rings reach them.
pub fn render_thinking_sonar(frame: &mut Frame, area: Rect, thinking: &Thinking, now: Instant) {
    if area.is_empty() || area.height < 2 {
        return;
    }
    let elapsed = now.saturating_duration_since(thinking.started);
    let prefix = Line::from(format!("{}◉ ◖", moon_frame(elapsed)));
    let suffix = Line::from(format!("   {}", suffix(thinking, elapsed)));
    let prefix_width = (prefix.width() as u16).min(area.width);
    let field_width = usize::from(area.width)
        .saturating_sub(prefix.width() + suffix.width())
        .min(usize::from(MAX_FIELD)) as u16;
    let field = Rect::new(area.x + prefix_width, area.y, field_width, 2);
    let suffix_x = field.right();
    frame.render_widget(prefix, Rect::new(area.x, area.y + 1, prefix_width, 1));
    frame.render_widget(
        suffix,
        Rect::new(suffix_x, area.y + 1, area.right() - suffix_x, 1),
    );

    let elapsed = elapsed.as_millis();
    for cell in 0..field.width {
        let lead = ring_at(elapsed, cell);
        let tail = cell + 1 < field.width && ring_at(elapsed, cell + 1);
        let (glyph, style) = if lead || tail {
            let color = match 3 * cell / field.width {
                0 => Color::Cyan,
                1 => Color::Blue,
                _ => Color::DarkGray,
            };
            let style = Style::new().fg(color);
            (
                ")",
                if lead {
                    style.add_modifier(Modifier::BOLD)
                } else {
                    style
                },
            )
        } else if cell.is_multiple_of(8) {
            ("·", Style::new().add_modifier(Modifier::DIM))
        } else {
            continue;
        };
        frame
            .buffer_mut()
            .set_string(field.x + cell, field.y + 1, glyph, style);
    }
    draw_facts(frame, field, &thinking.facts, elapsed);
}

/// The age of the last ring to reach a cell, once one has arrived.
fn since_ring(elapsed: u128, cell: u16) -> Option<u128> {
    elapsed
        .checked_sub(u128::from(cell) * CELL_MS)
        .map(|age| age % RING_MS)
}

fn ring_at(elapsed: u128, cell: u16) -> bool {
    since_ring(elapsed, cell).is_some_and(|age| age < CELL_MS)
}

fn draw_facts(frame: &mut Frame, field: Rect, facts: &[String], elapsed: u128) {
    let count = facts.len().min(4);
    let divisions = count as u16 + 1;
    let yellow = Style::new().fg(Color::Yellow);
    for (i, fact) in facts.iter().take(count).enumerate() {
        let cell = ((i as u16 + 1) * field.width + divisions / 2) / divisions;
        if cell >= field.width {
            continue;
        }
        let x = field.x + cell;
        let (glyph, style) = match since_ring(elapsed, cell) {
            Some(age) if age < ECHO_MS => {
                let line = Line::styled(clean(fact), yellow);
                let width = line.width().min(usize::from(field.width)) as u16;
                let left = cell.saturating_sub(width / 2).min(field.width - width);
                frame.render_widget(line, Rect::new(field.x + left, field.y, width, 1));
                ("◆", yellow.add_modifier(Modifier::BOLD))
            }
            Some(_) => ("◇", yellow),
            None => ("◇", Style::new().add_modifier(Modifier::DIM)),
        };
        // Reset any ring style as well as its glyph.
        let target = &mut frame.buffer_mut()[(x, field.y + 1)];
        target.reset();
        target.set_symbol(glyph).set_style(style);
    }
}
