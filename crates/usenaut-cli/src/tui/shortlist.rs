//! The shortlist screen: drawing and keys.

use ratatui::Frame;
use ratatui::crossterm::event::KeyModifiers;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};
use usenaut_core::get::Action;
use usenaut_core::history::PickedBy;

use super::detail::render_detail;
use super::input::{InputOutcome, LineInput, on_input_key};
use super::{KeyCode, KeyEvent, ShortlistModel};

/// The screen's own state: the cursor and which panels are open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewState {
    pub selected: usize,
    pub explaining: bool,
    pub steps_open: bool,
    pub scroll: u16,
    /// Lines the detail pane was last drawn with; 0 until a draw has said.
    pub pane: u16,
    /// The refine line, while it is open.
    pub refine: Option<LineInput>,
}

/// What a key did.
#[derive(Debug, Clone, PartialEq)]
pub enum KeyOutcome {
    /// The cursor moved to this row.
    Move(usize),
    /// Hand this action to the core.
    Act(Action),
    /// Only the view changed: the new state.
    View(ViewState),
    /// Not a key this screen uses.
    Ignored,
}

const HELP: &str =
    "j/k move · Enter pick · 1-9 pick · x explain · m more · t steps · r refine · q quit";
/// Lines the detail pane has for a row's four facts.
const FACTS: u16 = 4;
/// Lines it has for an explanation: the parts and total, the header and three dropped rows fit.
const EXPLAINED: u16 = 14;
/// The most step lines the steps panel shows.
const STEPS_MAX: u16 = 6;
/// Lines one PgUp or PgDn moves a long breakdown.
const PAGE: u16 = 5;
/// The table keeps at least its header and the cursor's row.
const TABLE_MIN: u16 = 2;
/// Where the refine input's cursor is.
const CURSOR: char = '▏';
const MARKER: &str = "▶ ";
const ELLIPSIS: char = '…';
/// Column widths: number, score, resolution, codec, source, group, size, grade. The grade
/// is the widest text the core grades with (`size unchecked`); only the name is ever cut.
const FIXED: [u16; 8] = [2, 5, 5, 5, 7, 12, 9, 14];
const MIN_NAME: u16 = 8;

fn steps_height(model: &ShortlistModel, state: &ViewState) -> u16 {
    if state.steps_open {
        u16::try_from(model.steps.len()).map_or(STEPS_MAX, |n| n.min(STEPS_MAX))
    } else {
        0
    }
}

/// Lines the detail pane gets on a screen `height` lines tall: what it wants, less what would
/// leave the table without its header and the cursor's row.
pub fn pane_height(model: &ShortlistModel, state: &ViewState, height: u16) -> u16 {
    let rows_of = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    let wanted = if state.explaining { EXPLAINED } else { FACTS };
    let others = rows_of(model.banners.len())
        .saturating_add(steps_height(model, state))
        .saturating_add(u16::from(model.status.is_some()))
        .saturating_add(rows_of(model.report.len()))
        .saturating_add(u16::from(state.refine.is_some()))
        .saturating_add(1);
    wanted.min(height.saturating_sub(others).saturating_sub(TABLE_MIN))
}

/// Draw the screen with the cursor on row `selected`.
pub fn render(frame: &mut Frame, model: &ShortlistModel, state: &ViewState) {
    let selected = state.selected;
    let area = frame.area();
    let rows_of = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    let steps_height = steps_height(model, state);
    let [banners, table, steps, detail, status, report, refine, help] = Layout::vertical([
        Constraint::Length(rows_of(model.banners.len())),
        Constraint::Min(1),
        Constraint::Length(steps_height),
        Constraint::Length(pane_height(model, state, area.height)),
        Constraint::Length(u16::from(model.status.is_some())),
        Constraint::Length(rows_of(model.report.len())),
        Constraint::Length(u16::from(state.refine.is_some())),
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
    let mut table_state = TableState::default().with_selected(Some(selected));
    frame.render_stateful_widget(widget, table, &mut table_state);

    if state.steps_open {
        frame.render_widget(Paragraph::new(steps_text(&model.steps)), steps);
    }
    if let Some(row) = model.rows.get(selected) {
        render_detail(frame, detail, row, state);
    }
    if let Some(line) = &model.status {
        frame.render_widget(Paragraph::new(clean(line)), status);
    }
    frame.render_widget(Paragraph::new(text(&model.report)), report);
    if let Some(input) = &state.refine {
        let before: String = input.text.chars().take(input.cursor).collect();
        let after: String = input.text.chars().skip(input.cursor).collect();
        let line = format!("refine: {}{CURSOR}{}", clean(&before), clean(&after));
        frame.render_widget(Paragraph::new(line), refine);
    }
    frame.render_widget(Paragraph::new(HELP), help);
}

/// Apply one key.
pub fn on_key(model: &ShortlistModel, state: &ViewState, key: KeyEvent) -> KeyOutcome {
    let selected = state.selected;
    let last = model.rows.len().saturating_sub(1);
    // A cursor move closes an open explanation: it only ever shows for the row it describes.
    let moved = |row: usize| {
        if state.explaining {
            KeyOutcome::View(ViewState {
                selected: row,
                explaining: false,
                scroll: 0,
                ..state.clone()
            })
        } else {
            KeyOutcome::Move(row)
        }
    };
    let view = |change: &dyn Fn(&mut ViewState)| {
        let mut next = state.clone();
        change(&mut next);
        KeyOutcome::View(next)
    };
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return KeyOutcome::Act(Action::Skip);
    }
    // An open input takes every other key: q and the digits type into it.
    if let Some(input) = &state.refine {
        return match on_input_key(input, key) {
            InputOutcome::Editing(next) => view(&|s| s.refine = Some(next.clone())),
            InputOutcome::Submit(text) => KeyOutcome::Act(Action::Refine(text)),
            InputOutcome::Cancel => view(&|s| s.refine = None),
        };
    }
    match key.code {
        KeyCode::Char('r') => view(&|s| s.refine = Some(LineInput::default())),
        KeyCode::Char('j') | KeyCode::Down => moved((selected + 1).min(last)),
        KeyCode::Char('k') | KeyCode::Up => moved(selected.saturating_sub(1)),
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
        KeyCode::Char('x') if state.explaining => view(&|s| {
            s.explaining = false;
            s.scroll = 0;
        }),
        KeyCode::Char('x') if selected < model.rows.len() => {
            KeyOutcome::Act(Action::Explain(selected))
        }
        KeyCode::Char('m') => KeyOutcome::Act(Action::More),
        KeyCode::Char('t') => view(&|s| s.steps_open = !s.steps_open),
        KeyCode::PageDown if state.explaining => {
            // The last line the pane can scroll to: what it clamps to when drawn, in the lines
            // it was drawn with.
            let drawn = if state.pane == 0 {
                EXPLAINED
            } else {
                state.pane
            };
            let furthest = model.rows.get(selected).map_or(0, |r| {
                u16::try_from(r.breakdown.len().saturating_sub(usize::from(drawn)))
                    .unwrap_or(u16::MAX)
            });
            view(&|s| s.scroll = s.scroll.saturating_add(PAGE).min(furthest))
        }
        KeyCode::PageUp if state.explaining => view(&|s| s.scroll = s.scroll.saturating_sub(PAGE)),
        KeyCode::Esc if state.steps_open => view(&|s| s.steps_open = false),
        KeyCode::Esc if state.explaining => view(&|s| {
            s.explaining = false;
            s.scroll = 0;
        }),
        KeyCode::Char('q' | 's') | KeyCode::Esc => KeyOutcome::Act(Action::Skip),
        _ => KeyOutcome::Ignored,
    }
}

/// The cursor's first row: the preselected one, else the first.
pub fn start(model: &ShortlistModel) -> ViewState {
    ViewState {
        selected: model.preselected.unwrap_or(0),
        ..ViewState::default()
    }
}

/// The steps panel's lines: all of them, or all but the last few and a `… N more` line.
fn steps_text(steps: &[String]) -> String {
    let room = usize::from(STEPS_MAX);
    if steps.len() <= room {
        return steps
            .iter()
            .map(|l| clean(l))
            .collect::<Vec<_>>()
            .join("\n");
    }
    let shown = room - 1;
    let mut lines: Vec<String> = steps.iter().take(shown).map(|l| clean(l)).collect();
    lines.push(format!("{ELLIPSIS} {} more", steps.len() - shown));
    lines.join("\n")
}

/// Control and format (bidi, zero-width) characters become `?`: a model built by hand can never put an escape on screen.
pub(super) fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || crate::cmd::search::is_format(c) {
                '?'
            } else {
                c
            }
        })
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
