//! The shared look of every screen: a palette by meaning, panels, the header and the key bar.
//! Only the terminal's named ANSI colours are used, so the user's own theme decides the shades.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};

pub const RESOLUTION: Color = Color::Green;
pub const SOURCE: Color = Color::Cyan;
pub const CODEC: Color = Color::Blue;
pub const SIZE: Color = Color::Magenta;
pub const AUDIO: Color = Color::Yellow;
pub const PENALTY: Color = Color::Red;
pub const DIM: Color = Color::DarkGray;
pub const SELECTED_BG: Color = Color::Black;

/// The colour of a score part: the penalty colour when `points` is negative, else the colour of
/// what the part scores, and the terminal's own for parts with no colour of their own.
pub fn component_colour(component: &str, points: i32) -> Color {
    if points < 0 {
        return PENALTY;
    }
    match component {
        "resolution" => RESOLUTION,
        "source" => SOURCE,
        "codec" => CODEC,
        "size" => SIZE,
        "audio" | "dual-audio" => AUDIO,
        _ => Color::Reset,
    }
}

/// A rounded panel in the dim colour, titled ` TITLE ` in bold dim.
pub fn panel(title: &str) -> Block<'_> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(DIM))
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(DIM).add_modifier(Modifier::BOLD),
        ))
}

/// The brand at the left of the header.
pub const BRAND: &str = " ◢ USENAUT ";

/// The top line: the brand in bold green, `command` dim, and `stats` right-aligned.
pub fn header(frame: &mut Frame, area: Rect, command: &str, stats: Vec<Span<'static>>) {
    let stats_width: usize = stats.iter().map(|s| s.content.chars().count()).sum();
    let stats_width = u16::try_from(stats_width).unwrap_or(u16::MAX);
    let [left, right] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(stats_width)]).areas(area);
    let brand = Span::styled(
        BRAND,
        Style::new().fg(RESOLUTION).add_modifier(Modifier::BOLD),
    );
    let command = Span::styled(command.to_owned(), Style::new().fg(DIM));
    frame.render_widget(Paragraph::new(Line::from(vec![brand, command])), left);
    frame.render_widget(Paragraph::new(Line::from(stats)).right_aligned(), right);
}

/// The bottom line: each key in bold green, then its action dim, joined by dim dots.
pub fn key_bar(frame: &mut Frame, area: Rect, keys: &[(&str, &str)]) {
    frame.render_widget(Paragraph::new(key_line(keys, " · ")), area);
}

fn key_line(keys: &[(&str, &str)], separator: &'static str) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (i, (key, action)) in keys.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(separator, Style::new().fg(DIM)));
        }
        spans.push(Span::styled(
            (*key).to_owned(),
            Style::new().fg(RESOLUTION).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(format!(" {action}"), Style::new().fg(DIM)));
    }
    Line::from(spans)
}

/// The season chooser's spaced key bar.
pub fn key_bar_spaced(keys: &[(&str, &str)]) -> Line<'static> {
    key_line(keys, "   ")
}
