//! The shortlist screen: drawing and keys.

use ratatui::Frame;
use ratatui::crossterm::event::KeyModifiers;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};
use usenaut_core::get::Action;
use usenaut_core::history::PickedBy;

use super::{KeyCode, KeyEvent, ShortlistModel};

/// What a key did.
#[derive(Debug, Clone, PartialEq)]
pub enum KeyOutcome {
    /// The cursor moved to this row.
    Move(usize),
    /// Hand this action to the core.
    Act(Action),
    /// Not a key this screen uses.
    Ignored,
}

const HELP: &str = "j/k move · Enter pick · 1-9 pick · q quit";
const MARKER: &str = "▶ ";
const ELLIPSIS: char = '…';
/// Column widths: number, score, resolution, codec, source, group, size, grade. The grade
/// is the widest text the core grades with (`size unchecked`); only the name is ever cut.
const FIXED: [u16; 8] = [2, 5, 5, 5, 7, 12, 9, 14];
const MIN_NAME: u16 = 8;

/// Draw the screen with the cursor on row `selected`.
pub fn render(frame: &mut Frame, model: &ShortlistModel, selected: usize) {
    let area = frame.area();
    let rows_of = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    let [banners, table, report, help] = Layout::vertical([
        Constraint::Length(rows_of(model.banners.len())),
        Constraint::Min(1),
        Constraint::Length(rows_of(model.report.len())),
        Constraint::Length(1),
    ])
    .areas(area);

    let text = |lines: &[String]| {
        lines
            .iter()
            .map(|l| clean(l))
            .collect::<Vec<_>>()
            .join("\n")
    };
    frame.render_widget(Paragraph::new(text(&model.banners)), banners);

    let spacing = u16::try_from(FIXED.len()).unwrap_or(0);
    let used = FIXED.iter().sum::<u16>() + spacing + MARKER.chars().count() as u16;
    let name_width = table.width.saturating_sub(used).max(MIN_NAME);
    let fit = |s: &str, w: u16| Cell::from(truncate(&clean(s), usize::from(w)));
    let header = Row::new(
        [
            "#", "Score", "Name", "Res", "Codec", "Source", "Group", "Size", "Grade",
        ]
        .map(Cell::from),
    )
    .style(Style::new().add_modifier(Modifier::BOLD));
    let body = model.rows.iter().map(|r| {
        Row::new([
            fit(&r.number.to_string(), FIXED[0]),
            fit(&r.score.to_string(), FIXED[1]),
            fit(&r.name, name_width),
            fit(&r.resolution, FIXED[2]),
            fit(&r.codec, FIXED[3]),
            fit(&r.source, FIXED[4]),
            fit(&r.group, FIXED[5]),
            fit(&r.size, FIXED[6]),
            fit(&r.grade, FIXED[7]),
        ])
    });
    let widths = [
        Constraint::Length(FIXED[0]),
        Constraint::Length(FIXED[1]),
        Constraint::Length(name_width),
        Constraint::Length(FIXED[2]),
        Constraint::Length(FIXED[3]),
        Constraint::Length(FIXED[4]),
        Constraint::Length(FIXED[5]),
        Constraint::Length(FIXED[6]),
        Constraint::Length(FIXED[7]),
    ];
    let widget = Table::new(body, widths)
        .header(header)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol(MARKER);
    let mut state = TableState::default().with_selected(Some(selected));
    frame.render_stateful_widget(widget, table, &mut state);

    frame.render_widget(Paragraph::new(text(&model.report)), report);
    frame.render_widget(Paragraph::new(HELP), help);
}

/// Apply one key.
pub fn on_key(model: &ShortlistModel, selected: usize, key: KeyEvent) -> KeyOutcome {
    let last = model.rows.len().saturating_sub(1);
    match key.code {
        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            KeyOutcome::Act(Action::Skip)
        }
        KeyCode::Char('j') | KeyCode::Down => KeyOutcome::Move((selected + 1).min(last)),
        KeyCode::Char('k') | KeyCode::Up => KeyOutcome::Move(selected.saturating_sub(1)),
        KeyCode::Enter if selected < model.rows.len() => {
            let by = if model.preselected == Some(selected) {
                PickedBy::EnterOnPreselected
            } else {
                PickedBy::Typed
            };
            KeyOutcome::Act(Action::PickVia(selected, by))
        }
        KeyCode::Char(d @ '1'..='9') => {
            let row = usize::from(d as u8 - b'1');
            if row < model.rows.len() {
                KeyOutcome::Act(Action::PickVia(row, PickedBy::Typed))
            } else {
                KeyOutcome::Ignored
            }
        }
        KeyCode::Char('q' | 's') | KeyCode::Esc => KeyOutcome::Act(Action::Skip),
        _ => KeyOutcome::Ignored,
    }
}

/// The cursor's first row: the preselected one, else the first.
pub fn start(model: &ShortlistModel) -> usize {
    model.preselected.unwrap_or(0)
}

/// Control characters become `?`: a model built by hand can never put an escape on screen.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// `text` cut to `width` characters, ending in `…` when anything was cut.
fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(width.saturating_sub(1)).collect();
    cut.push(ELLIPSIS);
    cut
}
