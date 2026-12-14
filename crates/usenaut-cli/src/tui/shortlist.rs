//! The shortlist screen: drawing and keys.

use ratatui::Frame;
use ratatui::crossterm::event::KeyModifiers;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use usenaut_core::get::Action;
use usenaut_core::history::PickedBy;

use super::detail::{render_detail, why_title};
use super::dropped::{PANEL_HEIGHT, render_dropped_list, render_dropped_panel};
use super::input::{InputOutcome, LineInput, on_input_key};
use super::theme::{self, component_colour};
use super::{KeyCode, KeyEvent, PartView, RowView, ShortlistModel};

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
    /// Is the dropped list in WHY's place?
    pub dropped_open: bool,
    /// How far the dropped list is scrolled.
    pub dropped_scroll: u16,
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

/// The key bar's keys and what they do.
const KEYS: [(&str, &str); 8] = [
    ("↑↓", "move"),
    ("enter", "get it"),
    ("w", "why"),
    ("d", "dropped"),
    ("m", "more"),
    ("/", "refine"),
    ("t", "steps"),
    ("q", "quit"),
];
/// Lines the WHY panel is taken to have before a draw has said.
const EXPLAINED: u16 = 14;
/// The most step lines the steps panel shows.
const STEPS_MAX: u16 = 6;
/// Lines one PgUp or PgDn moves a long breakdown.
const PAGE: u16 = 5;
/// Where the refine input's cursor is.
const CURSOR: char = '▏';
const ELLIPSIS: char = '…';
/// The screen width from which WHY sits beside the list rather than below it.
const WIDE: u16 = 120;
/// The list's share of a wide body, in percent; WHY has the rest.
const LIST_PERCENT: u16 = 58;
/// The fewest rows a narrow body gives the list.
const LIST_MIN: u16 = 8;
/// The lines a panel's border takes.
const BORDER: u16 = 2;
/// The inner lines WHY keeps before the DROPPED panel is left out.
const WHY_MIN: u16 = 3;
/// Cells of the score bar's penalty zone, and the points one cell stands for.
const PENALTY_CELLS: usize = 10;
const POINTS_PER_CELL: i32 = 4;
/// The size column: its bar, the size text, and the cell left before the border.
const SIZE_BAR: usize = 12;
const SIZE_TEXT: usize = 9;
const SIZE_TAIL: usize = SIZE_BAR + 1 + SIZE_TEXT + 1;
/// Cells a card's second and third lines are indented by, after the marker.
const INDENT: usize = 6;
/// A card's lines, and its lines with the blank after it.
const CARD: usize = 3;
const CARD_STRIDE: usize = CARD + 1;
/// The legend and the blank under it.
const LEGEND: usize = 2;
const MARK: &str = "▌";

fn steps_height(model: &ShortlistModel, state: &ViewState) -> u16 {
    if state.steps_open {
        u16::try_from(model.steps.len()).map_or(STEPS_MAX, |n| n.min(STEPS_MAX))
    } else {
        0
    }
}

/// The screen's lines, top to bottom.
struct Chrome {
    header: Rect,
    body: Rect,
    banners: Rect,
    status: Rect,
    refine: Rect,
    keys: Rect,
}

fn chrome(model: &ShortlistModel, state: &ViewState, area: Rect) -> Chrome {
    let rows_of = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    let [header, body, banners, status, refine, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(rows_of(model.banners.len())),
        Constraint::Length(u16::from(model.status.is_some())),
        Constraint::Length(u16::from(state.refine.is_some())),
        Constraint::Length(1),
    ])
    .areas(area);
    Chrome {
        header,
        body,
        banners,
        status,
        refine,
        keys,
    }
}

/// The body's two panels: the list, and WHY beside it or, on a narrow screen, below it.
fn split(body: Rect) -> (Rect, Rect) {
    if body.width >= WIDE {
        let [list, why] = Layout::horizontal([
            Constraint::Percentage(LIST_PERCENT),
            Constraint::Percentage(100 - LIST_PERCENT),
        ])
        .areas(body);
        (list, why)
    } else {
        let list = (body.height / 2).max(LIST_MIN).min(body.height);
        let [list, why] =
            Layout::vertical([Constraint::Length(list), Constraint::Min(0)]).areas(body);
        (list, why)
    }
}

/// The right column's two panels: WHY, and the DROPPED panel at its bottom when the column has
/// the lines for it and for WHY's three inner ones.
fn right_column(column: Rect) -> (Rect, Option<Rect>) {
    if column.height < PANEL_HEIGHT + BORDER + WHY_MIN {
        return (column, None);
    }
    let [why, dropped] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(PANEL_HEIGHT)]).areas(column);
    (why, Some(dropped))
}

/// Lines the WHY panel has inside its border on a screen `width` by `height`; the dropped list,
/// which takes its place, is as tall.
pub fn pane_height(model: &ShortlistModel, state: &ViewState, width: u16, height: u16) -> u16 {
    let chrome = chrome(model, state, Rect::new(0, 0, width, height));
    right_column(split(chrome.body).1)
        .0
        .height
        .saturating_sub(BORDER)
}

/// Draw the screen with the cursor on row `state.selected`.
pub fn render(frame: &mut Frame, model: &ShortlistModel, state: &ViewState) {
    let chrome = chrome(model, state, frame.area());
    theme::header(frame, chrome.header, &clean(&model.command), stats(model));
    let (list, right) = split(chrome.body);
    let (why, dropped) = right_column(right);
    let [list, steps] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(match steps_height(model, state) {
            0 => 0,
            n => n + BORDER,
        }),
    ])
    .areas(list);
    render_list(frame, list, model, state);
    if state.steps_open {
        let block = theme::panel("STEPS");
        let inner = block.inner(steps);
        frame.render_widget(block, steps);
        frame.render_widget(Paragraph::new(steps_text(&model.steps)), inner);
    }
    if state.dropped_open {
        render_dropped_list(frame, why, model, state.dropped_scroll);
    } else {
        let selected = model.rows.get(state.selected);
        let title = selected.map_or_else(|| "WHY".to_owned(), why_title);
        let block = theme::panel(&title);
        let inner = block.inner(why);
        frame.render_widget(block, why);
        if let Some(row) = selected {
            render_detail(frame, inner, row, &model.bar, state);
        }
    }
    if let Some(area) = dropped {
        render_dropped_panel(frame, area, model);
    }

    let text = |lines: &[String]| {
        lines
            .iter()
            .map(|l| clean(l))
            .collect::<Vec<_>>()
            .join("\n")
    };
    frame.render_widget(Paragraph::new(text(&model.banners)), chrome.banners);
    if let Some(line) = &model.status {
        frame.render_widget(Paragraph::new(clean(line)), chrome.status);
    }
    if let Some(input) = &state.refine {
        let before: String = input.text.chars().take(input.cursor).collect();
        let after: String = input.text.chars().skip(input.cursor).collect();
        let line = format!("refine: {}{CURSOR}{}", clean(&before), clean(&after));
        frame.render_widget(Paragraph::new(line), chrome.refine);
    }
    theme::key_bar(frame, chrome.keys, &KEYS);
}

/// The header's stats: how many were ranked and dropped, the bar and how many meet it, the good 4K rows.
fn stats(model: &ShortlistModel) -> Vec<Span<'static>> {
    let dim = Style::new().fg(theme::DIM);
    let good = Style::new().fg(theme::RESOLUTION);
    let mut spans = vec![
        Span::styled(model.of.to_string(), good.add_modifier(Modifier::BOLD)),
        Span::styled(" ranked  ", dim),
        Span::styled(
            model.dropped.to_string(),
            Style::new().fg(theme::PENALTY).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" dropped  ", dim),
        Span::styled("bar ", dim),
        Span::styled(clean(&model.bar), Style::new().fg(theme::AUDIO)),
        Span::raw("  "),
        Span::styled(format!("{}/{}", model.met, model.of), good),
    ];
    if model.good_4k > 0 {
        spans.push(Span::styled("  good 4K ", dim));
        spans.push(Span::styled(model.good_4k.to_string(), good));
    }
    spans.push(Span::raw(" "));
    spans
}

/// The SHORTLIST panel: the legend, then as many cards as fit, the selected one in view.
fn render_list(frame: &mut Frame, area: Rect, model: &ShortlistModel, state: &ViewState) {
    let block = theme::panel("SHORTLIST");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = usize::from(inner.width);
    let room = usize::from(inner.height).saturating_sub(LEGEND);
    let visible = ((room + 1) / CARD_STRIDE).max(1);
    let first = (state.selected + 1).saturating_sub(visible);
    let largest = model.rows.iter().map(|r| r.size_bytes).max().unwrap_or(0);
    // Numbers are right-aligned in the width of the largest one, and the lines under shift with it.
    let digits = model
        .rows
        .iter()
        .map(|r| r.number.to_string().len())
        .max()
        .unwrap_or(1);
    let mut lines = vec![fit(legend(), width, None), Line::raw("")];
    for (i, row) in model.rows.iter().enumerate().skip(first).take(visible) {
        lines.extend(card(row, i == state.selected, largest, digits, width));
        lines.push(Line::raw(""));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn legend() -> Vec<Span<'static>> {
    let dim = Style::new().fg(theme::DIM);
    let mut spans = vec![Span::raw(" ")];
    for (colour, label) in [
        (theme::RESOLUTION, "resolution"),
        (theme::SOURCE, "source"),
        (theme::CODEC, "codec"),
        (theme::SIZE, "size/h"),
        (theme::AUDIO, "audio"),
    ] {
        spans.push(Span::styled("■ ", Style::new().fg(colour)));
        spans.push(Span::styled(format!("{label}  "), dim));
    }
    spans.push(Span::styled("░ ", Style::new().fg(theme::PENALTY)));
    spans.push(Span::styled("penalty", dim));
    spans
}

/// One card: the number, star, score, score bar and size; the name; the resolution and where
/// it came from. Each line is exactly `width` cells, the selected card's on a black background.
fn card(
    row: &RowView,
    selected: bool,
    largest: u64,
    digits: usize,
    width: usize,
) -> [Line<'static>; CARD] {
    let dim = Style::new().fg(theme::DIM);
    let mark = if selected {
        Span::styled(MARK, Style::new().fg(theme::RESOLUTION))
    } else {
        Span::raw(" ")
    };
    let star = if row.preselected {
        Span::styled("★", Style::new().fg(theme::AUDIO))
    } else {
        Span::raw(" ")
    };
    let mut first = vec![
        mark.clone(),
        Span::styled(format!("{:>digits$} ", row.number), dim),
        star,
        Span::styled(
            format!("{:>3} ", row.score),
            Style::new().add_modifier(Modifier::BOLD),
        ),
    ];
    first.extend(score_bar(&row.parts));
    let used: usize = first.iter().map(Span::width).sum();
    if used + SIZE_TAIL <= width {
        first.push(Span::raw(" ".repeat(width - used - SIZE_TAIL)));
        first.extend(size_column(row.size_bytes, largest, &row.size));
    }

    let indent_width = INDENT + digits - 1;
    let indent = Span::raw(" ".repeat(indent_width));
    let name_style = if selected {
        Style::new().add_modifier(Modifier::BOLD)
    } else {
        Style::new()
    };
    let name = truncate(&clean(&row.name), width.saturating_sub(indent_width + 1));
    let second = vec![mark.clone(), indent.clone(), Span::styled(name, name_style)];

    let resolution = if row.meets_bar {
        Style::new().fg(theme::RESOLUTION)
    } else {
        dim
    };
    let field = |value: &str, missing: &str| {
        if value == "-" || value.is_empty() {
            missing.to_owned()
        } else {
            clean(value)
        }
    };
    let meta = format!(
        " {} · {} · {}",
        field(&row.codec, "no codec"),
        field(&row.source, "no source"),
        field(&row.group, "no group"),
    );
    let third = vec![
        mark,
        indent,
        Span::styled(clean(&row.resolution), resolution),
        Span::styled(meta, dim),
    ];
    let background = selected.then_some(theme::SELECTED_BG);
    [first, second, third].map(|spans| fit(spans, width, background))
}

/// The score as a stacked bar: the penalties right-aligned in a zone left of an axis, then
/// each positive part as cells of its colour.
fn score_bar(parts: &[PartView]) -> Vec<Span<'static>> {
    let cells = |points: i32| usize::try_from((points + POINTS_PER_CELL / 2) / POINTS_PER_CELL);
    let penalty: i32 = parts
        .iter()
        .filter(|p| p.points < 0)
        .map(|p| -p.points)
        .sum();
    let penalty = cells(penalty).unwrap_or(0).min(PENALTY_CELLS);
    let mut spans = vec![Span::raw(" ".repeat(PENALTY_CELLS - penalty))];
    if penalty > 0 {
        spans.push(Span::styled(
            "░".repeat(penalty),
            Style::new().fg(theme::PENALTY),
        ));
    }
    spans.push(Span::styled("│", Style::new().fg(theme::DIM)));
    for part in parts.iter().filter(|p| p.points > 0) {
        let n = cells(part.points).unwrap_or(1).max(1);
        spans.push(Span::styled(
            "█".repeat(n),
            Style::new().fg(component_colour(&part.component, part.points)),
        ));
    }
    spans
}

/// The size column: a bar scaled to the largest size on the page, then the size text.
fn size_column(bytes: u64, largest: u64, text: &str) -> Vec<Span<'static>> {
    let filled = if largest == 0 {
        1
    } else {
        // round(12 × bytes / largest), halves up, in integers.
        let scaled = (2 * SIZE_BAR as u128 * u128::from(bytes) + u128::from(largest))
            / (2 * u128::from(largest));
        usize::try_from(scaled).unwrap_or(SIZE_BAR)
    };
    let filled = filled.clamp(1, SIZE_BAR);
    vec![
        Span::styled("▬".repeat(filled), Style::new().fg(theme::SIZE)),
        Span::styled("▬".repeat(SIZE_BAR - filled), Style::new().fg(theme::DIM)),
        Span::styled(
            format!(" {:>SIZE_TEXT$} ", truncate(&clean(text), SIZE_TEXT)),
            Style::new().fg(theme::SIZE).add_modifier(Modifier::BOLD),
        ),
    ]
}

/// `spans` as one line of exactly `width` cells: cut, or padded with spaces. A `background`
/// covers every cell, the padding included.
fn fit(spans: Vec<Span<'static>>, width: usize, background: Option<Color>) -> Line<'static> {
    let mut left = width;
    let mut out = Vec::new();
    for span in spans {
        if left == 0 {
            break;
        }
        let mut kept = String::new();
        for c in span.content.chars() {
            let w = cells(c);
            if w > left {
                break;
            }
            left -= w;
            kept.push(c);
        }
        out.push(Span::styled(kept, span.style));
    }
    out.push(Span::raw(" ".repeat(left)));
    if let Some(bg) = background {
        for span in &mut out {
            span.style = span.style.bg(bg);
        }
    }
    Line::from(out)
}

/// The cells one character takes on screen.
pub(super) fn cells(c: char) -> usize {
    Span::raw(c.to_string()).width()
}

/// Apply one key.
pub fn on_key(model: &ShortlistModel, state: &ViewState, key: KeyEvent) -> KeyOutcome {
    let selected = state.selected;
    let last = model.rows.len().saturating_sub(1);
    // A cursor move closes an open explanation or dropped list: the explanation only ever shows
    // for the row it describes, and the list shares its place.
    let moved = |row: usize| {
        if state.explaining || state.dropped_open {
            KeyOutcome::View(ViewState {
                selected: row,
                explaining: false,
                scroll: 0,
                dropped_open: false,
                dropped_scroll: 0,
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
        KeyCode::Char('r' | '/') => view(&|s| s.refine = Some(LineInput::default())),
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
        KeyCode::Char('x' | 'w') if state.explaining => view(&|s| {
            s.explaining = false;
            s.scroll = 0;
        }),
        KeyCode::Char('x' | 'w') if selected < model.rows.len() => {
            KeyOutcome::Act(Action::Explain(selected))
        }
        KeyCode::Char('d') if state.dropped_open => view(&|s| s.dropped_open = false),
        KeyCode::Char('d') if model.dropped > 0 => view(&|s| {
            s.explaining = false;
            s.scroll = 0;
            s.dropped_open = true;
            s.dropped_scroll = 0;
        }),
        KeyCode::Char('m') => KeyOutcome::Act(Action::More),
        KeyCode::Char('t') => view(&|s| s.steps_open = !s.steps_open),
        KeyCode::PageDown if state.dropped_open => {
            let furthest = u16::try_from(model.dropped_rows.len().saturating_sub(drawn(state)))
                .unwrap_or(u16::MAX);
            view(&|s| s.dropped_scroll = s.dropped_scroll.saturating_add(PAGE).min(furthest))
        }
        KeyCode::PageUp if state.dropped_open => {
            view(&|s| s.dropped_scroll = s.dropped_scroll.saturating_sub(PAGE))
        }
        KeyCode::PageDown if state.explaining => {
            // The last line the pane can scroll to: what it clamps to when drawn, in the lines
            // it was drawn with.
            let drawn = drawn(state);
            let furthest = model.rows.get(selected).map_or(0, |r| {
                u16::try_from(r.breakdown.len().saturating_sub(drawn)).unwrap_or(u16::MAX)
            });
            view(&|s| s.scroll = s.scroll.saturating_add(PAGE).min(furthest))
        }
        KeyCode::PageUp if state.explaining => view(&|s| s.scroll = s.scroll.saturating_sub(PAGE)),
        KeyCode::Esc if state.dropped_open => view(&|s| s.dropped_open = false),
        KeyCode::Esc if state.steps_open => view(&|s| s.steps_open = false),
        KeyCode::Esc if state.explaining => view(&|s| {
            s.explaining = false;
            s.scroll = 0;
        }),
        KeyCode::Char('q' | 's') | KeyCode::Esc => KeyOutcome::Act(Action::Skip),
        _ => KeyOutcome::Ignored,
    }
}

/// The lines the pane was last drawn with, or the lines taken for it before a draw has said.
fn drawn(state: &ViewState) -> usize {
    usize::from(if state.pane == 0 {
        EXPLAINED
    } else {
        state.pane
    })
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

/// `text` cut to `width` cells, ending in `…` when anything was cut.
pub(super) fn truncate(text: &str, width: usize) -> String {
    if text.chars().map(cells).sum::<usize>() <= width {
        return text.to_owned();
    }
    let mut cut = String::new();
    let mut used = 0;
    for c in text.chars() {
        if used + cells(c) + 1 > width {
            break;
        }
        used += cells(c);
        cut.push(c);
    }
    cut.push(ELLIPSIS);
    cut
}
