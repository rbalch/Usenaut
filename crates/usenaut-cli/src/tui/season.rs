//! The season-plan screen: the ways to assemble a season as cards, and the selected plan as an
//! episode map, one tile per episode.

use std::collections::BTreeMap;

use ratatui::Frame;
use ratatui::crossterm::event::KeyModifiers;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

use super::shortlist::{clean, truncate};
use super::theme;
use super::{KeyCode, KeyEvent};

/// One episode of a plan as shown.
#[derive(Debug, Clone, PartialEq)]
pub struct EpisodeView {
    pub episode: u32,
    /// The release file's name; empty for an already-have episode with no planned row.
    pub name: String,
    pub from_primary: bool,
    pub already_have: bool,
}

/// One plan as shown.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanView {
    pub number: usize,
    pub summary: String,
    pub inkling: Option<String>,
    pub episodes: Vec<EpisodeView>,
    pub missing: Vec<u32>,
}

/// What the season screen shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SeasonModel {
    pub banners: Vec<String>,
    pub plans: Vec<PlanView>,
    /// The explanation lines of the selected plan, shown in the pane instead of its episodes.
    pub explanation: Option<Vec<String>>,
}

impl SeasonModel {
    /// The model of a session: the banners and, per plan, its episodes (planned and already-have
    /// together, in episode order) and missing numbers. Every text is cleaned of control and
    /// format characters, as the plain prompt prints it.
    pub fn from_season(season: &usenaut_core::get::SeasonSession) -> SeasonModel {
        let plans = season
            .plans
            .iter()
            .enumerate()
            .map(|(i, plan)| {
                let mut by_episode: BTreeMap<u32, EpisodeView> = BTreeMap::new();
                for planned in &plan.episodes {
                    let row = &planned.candidate.row;
                    by_episode.insert(
                        planned.episode,
                        EpisodeView {
                            episode: planned.episode,
                            name: clean(&format!("{}{}", row.name, row.extension)),
                            from_primary: planned.from_primary,
                            already_have: plan.already_have.contains(&planned.episode),
                        },
                    );
                }
                for &episode in &plan.already_have {
                    by_episode.entry(episode).or_insert(EpisodeView {
                        episode,
                        name: String::new(),
                        from_primary: true,
                        already_have: true,
                    });
                }
                PlanView {
                    number: i + 1,
                    summary: clean(&plan.summary),
                    inkling: season
                        .plan_advice
                        .as_ref()
                        .and_then(|advice| advice.reason(i))
                        .map(clean),
                    episodes: by_episode.into_values().collect(),
                    missing: plan.missing.clone(),
                }
            })
            .collect();
        SeasonModel {
            banners: season
                .reading_reason()
                .into_iter()
                .chain(season.banners.iter().map(String::as_str))
                .map(clean)
                .collect(),
            plans,
            explanation: None,
        }
    }
}

/// What a key did.
#[derive(Debug, Clone, PartialEq)]
pub enum SeasonOutcome {
    Desperate,
    /// The cursor moved to this plan.
    Move(usize),
    /// Download this plan.
    Pick(usize),
    /// Toggle the explanation of this plan.
    Explain(usize),
    /// The pane's new first tile row, or first line while the explanation shows.
    Scroll(u16),
    Skip,
    Ignored,
}

/// Tile rows (or explanation lines) one PgUp or PgDn moves the pane; the loop's clamp keeps the
/// result in range.
pub const SEASON_PAGE: u16 = 10;

const KEYS: [(&str, &str); 6] = [
    ("↑↓", "plan"),
    ("enter", "get it"),
    ("D", "desperate"),
    ("1-9", "pick"),
    ("w", "why"),
    ("q", "quit"),
];
const ELLIPSIS: char = '…';
/// Columns of the plan cards when the screen is wide.
const CARD_WIDTH: u16 = 44;
/// Lines of one card, borders included.
const CARD_HEIGHT: u16 = 4;
/// The least the cards shrink to, and the most the map panel is given before they do.
const CARD_MIN: u16 = 20;
const MAP_WIDE: u16 = 50;
/// Columns and lines of one tile, borders included, and the most tiles in a row.
const TILE_WIDTH: u16 = 10;
const TILE_HEIGHT: u16 = 4;
/// The least lines a tile shows: its top edge and its label.
const TILE_MIN_HEIGHT: u16 = 2;
const TILES_PER_ROW: u16 = 6;
/// Lines of the legend and of the SUMMARY panel under the map.
const LEGEND_HEIGHT: u16 = 1;
const SUMMARY_HEIGHT: u16 = 3;

/// The colour of an episode that comes from the plan's one release, one that was filled in from
/// the ranking, one already had, and one missing.
const RELEASE: Color = Color::Green;
const FILLED: Color = Color::Yellow;
/// The colour of the banners above the cards.
const BANNER: Color = Color::Yellow;
const HAVE: Color = Color::DarkGray;
const MISSING: Color = Color::Red;

/// How an episode of a plan stands, in the order that decides it when more than one fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Status {
    Have,
    Release,
    Filled,
    Missing,
}

impl Status {
    fn colour(self) -> Color {
        match self {
            Status::Release => RELEASE,
            Status::Filled => FILLED,
            Status::Have => HAVE,
            Status::Missing => MISSING,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Status::Release => "release",
            Status::Filled => "filled",
            Status::Have => "have",
            Status::Missing => "missing",
        }
    }
}

/// Apply one key.
pub fn on_season_key(
    model: &SeasonModel,
    selected: usize,
    scroll: u16,
    key: KeyEvent,
) -> SeasonOutcome {
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return SeasonOutcome::Skip;
    }
    let plans = model.plans.len();
    let last = plans.saturating_sub(1);
    match key.code {
        KeyCode::Char('j') | KeyCode::Down if plans > 0 => {
            SeasonOutcome::Move((selected + 1).min(last))
        }
        KeyCode::Char('k') | KeyCode::Up if plans > 0 => {
            SeasonOutcome::Move(selected.saturating_sub(1).min(last))
        }
        KeyCode::Enter if selected < plans => SeasonOutcome::Pick(selected),
        KeyCode::Char(c @ '1'..='9') => {
            let n = usize::from(u8::try_from(c).unwrap_or(b'0') - b'0');
            if n <= plans {
                SeasonOutcome::Pick(n - 1)
            } else {
                SeasonOutcome::Ignored
            }
        }
        KeyCode::Char('x' | 'w') if selected < plans => SeasonOutcome::Explain(selected),
        KeyCode::PageDown => SeasonOutcome::Scroll(scroll.saturating_add(SEASON_PAGE)),
        KeyCode::PageUp => SeasonOutcome::Scroll(scroll.saturating_sub(SEASON_PAGE)),
        KeyCode::Char('D') => SeasonOutcome::Desperate,
        KeyCode::Char('q' | 's') | KeyCode::Esc => SeasonOutcome::Skip,
        _ => SeasonOutcome::Ignored,
    }
}

/// `text` cut to `width` characters, ending in `…` when anything was cut.
fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push(ELLIPSIS);
    out
}

/// Every episode of the plan, once, in episode order, with its status: the union of the planned
/// episodes and the missing ones.
fn statuses(plan: &PlanView) -> Vec<(u32, Status)> {
    let mut by_episode: BTreeMap<u32, Status> = BTreeMap::new();
    let mut put = |episode: u32, status: Status| {
        by_episode
            .entry(episode)
            .and_modify(|s| *s = (*s).min(status))
            .or_insert(status);
    };
    for e in &plan.episodes {
        put(
            e.episode,
            if e.already_have {
                Status::Have
            } else if e.from_primary {
                Status::Release
            } else {
                Status::Filled
            },
        );
    }
    for &episode in &plan.missing {
        put(episode, Status::Missing);
    }
    by_episode.into_iter().collect()
}

/// How many episodes of `all` have `status`.
fn count(all: &[(u32, Status)], status: Status) -> usize {
    all.iter().filter(|(_, s)| *s == status).count()
}

/// The parts of the screen.
struct Areas {
    header: Rect,
    banners: Rect,
    cards: Rect,
    map: Rect,
    legend: Rect,
    summary: Rect,
    keys: Rect,
}

fn areas(model: &SeasonModel, area: Rect) -> Areas {
    let banners = u16::try_from(model.banners.len()).unwrap_or(u16::MAX);
    let [header, banners, body, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(banners),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(area);
    // The cards keep their width while the map panel keeps 50; below that they shrink, to 20.
    let cards_width = if body.width.saturating_sub(CARD_WIDTH) >= MAP_WIDE {
        CARD_WIDTH
    } else {
        body.width.saturating_sub(MAP_WIDE).max(CARD_MIN)
    };
    let [cards, right] =
        Layout::horizontal([Constraint::Length(cards_width), Constraint::Fill(1)]).areas(body);
    let [map, legend, summary] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(LEGEND_HEIGHT),
        Constraint::Length(SUMMARY_HEIGHT),
    ])
    .areas(right);
    Areas {
        header,
        banners,
        cards,
        map,
        legend,
        summary,
        keys,
    }
}

/// The map panel on a screen `width` by `height`, less its border: the area the tiles (or the
/// explanation) fill. The renderer and the pane functions share this.
fn map_inner(model: &SeasonModel, width: u16, height: u16) -> Rect {
    let map = areas(model, Rect::new(0, 0, width, height)).map;
    Block::bordered().inner(map)
}

/// Tiles in a row of a map panel whose inside is `inner_width` columns: as many as fit, at least
/// one, at most six.
fn tiles_per_row(inner_width: u16) -> usize {
    usize::from((inner_width / TILE_WIDTH).clamp(1, TILES_PER_ROW))
}

/// Tile rows (or, while the explanation shows, lines) the pane gets on a screen `height` lines
/// tall. The renderer's layout and the loop's scroll limit both read this.
pub fn season_pane_height(model: &SeasonModel, width: u16, height: u16) -> u16 {
    let inner = map_inner(model, width, height).height;
    if model.explanation.is_some() {
        inner
    } else {
        tile_rows_fit(inner)
    }
}

/// Tile rows that fit in `inner` lines: none when not even a tile's label and word do, else at
/// least one (a row cut short loses its bottom edge).
fn tile_rows_fit(inner: u16) -> u16 {
    if inner < TILE_MIN_HEIGHT {
        0
    } else {
        (inner / TILE_HEIGHT).max(1)
    }
}

/// How many tile rows the map holds for plan `selected` on a screen `width` columns wide, or the
/// explanation's lines while it shows.
pub fn season_pane_len(model: &SeasonModel, selected: usize, width: u16) -> usize {
    match (&model.explanation, model.plans.get(selected)) {
        (Some(why), _) => why.len(),
        (None, Some(plan)) => {
            // The height does not change how many tiles fit in a row.
            let per_row = tiles_per_row(map_inner(model, width, 0).width);
            statuses(plan).len().div_ceil(per_row)
        }
        (None, None) => 0,
    }
}

/// The furthest the pane can scroll on a screen `width` columns wide and `height` lines tall: its
/// rows less the ones the drawn pane shows, and 0 when the pane shows none. The loop limits PgDn
/// to this.
pub fn season_scroll_limit(model: &SeasonModel, selected: usize, width: u16, height: u16) -> u16 {
    if season_pane_height(model, width, height) == 0 {
        return 0;
    }
    let furthest = season_pane_len(model, selected, width)
        .saturating_sub(usize::from(season_pane_height(model, width, height)));
    u16::try_from(furthest).unwrap_or(u16::MAX)
}

/// Draw the plans as cards with the cursor on `selected`, and beside them the selected plan's
/// episode map (or the explanation), scrolled by `scroll` tile rows (or lines), clamped at the end.
pub fn render_season(frame: &mut Frame, model: &SeasonModel, selected: usize, scroll: u16) {
    let a = areas(model, frame.area());
    let plan = model.plans.get(selected);
    let all = plan.map(statuses).unwrap_or_default();

    let stats = vec![Span::styled(
        format!("{} plans · {} episodes ", model.plans.len(), all.len()),
        Style::new().fg(theme::DIM),
    )];
    theme::header(frame, a.header, "season plan", stats);

    let banners: Vec<Line> = model
        .banners
        .iter()
        .map(|b| Line::styled(clean(b), Style::new().fg(BANNER)))
        .collect();
    frame.render_widget(Paragraph::new(banners), a.banners);

    render_cards(frame, a.cards, model, selected);

    match (&model.explanation, plan) {
        (Some(why), Some(plan)) => render_why(frame, a.map, plan.number, why, scroll),
        (None, Some(plan)) => render_map(frame, a.map, plan.number, &all, scroll),
        _ => frame.render_widget(theme::panel("EPISODE MAP"), a.map),
    }
    render_legend(frame, a.legend);
    render_summary(frame, a.summary, &all);
    theme::key_bar(frame, a.keys, &KEYS);
}

/// The summary's colour: green when every episode is the release's or already had, yellow when
/// any was filled, dim otherwise.
fn summary_colour(all: &[(u32, Status)]) -> Color {
    if all.iter().any(|(_, s)| *s == Status::Filled) {
        FILLED
    } else if !all.is_empty()
        && all
            .iter()
            .all(|(_, s)| matches!(s, Status::Release | Status::Have))
    {
        RELEASE
    } else {
        theme::DIM
    }
}

/// The cards, as many as fit, the selected one in view.
fn render_cards(frame: &mut Frame, area: Rect, model: &SeasonModel, selected: usize) {
    let visible = usize::from((area.height / CARD_HEIGHT).max(1));
    let first = (selected + 1).saturating_sub(visible);
    for (slot, plan) in model.plans.iter().skip(first).take(visible).enumerate() {
        let y = area.y.saturating_add(
            u16::try_from(slot)
                .unwrap_or(u16::MAX)
                .saturating_mul(CARD_HEIGHT),
        );
        let rect = Rect::new(area.x, y, area.width, CARD_HEIGHT).intersection(area);
        let chosen = first + slot == selected;
        let block = Block::bordered()
            .border_type(if chosen {
                BorderType::Thick
            } else {
                BorderType::Rounded
            })
            .border_style(Style::new().fg(if chosen {
                theme::RESOLUTION
            } else {
                theme::DIM
            }));
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        let all = statuses(plan);
        let number = format!("{} ", plan.number);
        let room = usize::from(inner.width).saturating_sub(number.chars().count());
        let first_line = Line::from(vec![
            Span::styled(number, Style::new().fg(theme::DIM)),
            Span::styled(
                cut(&clean(&plan.summary), room),
                Style::new().fg(summary_colour(&all)),
            ),
        ]);
        let width = usize::from(inner.width);
        let second_line = match &plan.inkling {
            Some(reason) => Line::styled(
                truncate(&format!("inkling: {}", clean(reason)), width),
                Style::new().fg(theme::DIM),
            ),
            None => bar(&all, width),
        };
        frame.render_widget(Paragraph::new(vec![first_line, second_line]), inner);
    }
}

/// A bar of `━` `width` cells wide, split in proportion to the episodes of each status, in the
/// order release, filled, have, missing.
fn bar(all: &[(u32, Status)], width: usize) -> Line<'static> {
    let total = all.len();
    if total == 0 {
        return Line::default();
    }
    let mut spans = Vec::new();
    let mut seen = 0;
    let mut drawn = 0;
    for status in [
        Status::Release,
        Status::Filled,
        Status::Have,
        Status::Missing,
    ] {
        seen += count(all, status);
        let end = (seen * width + total / 2) / total;
        if end > drawn {
            spans.push(Span::styled(
                "━".repeat(end - drawn),
                Style::new().fg(status.colour()),
            ));
            drawn = end;
        }
    }
    Line::from(spans)
}

/// The map panel: one tile per episode, six to a row at most, from tile row `scroll`.
fn render_map(frame: &mut Frame, area: Rect, number: usize, all: &[(u32, Status)], scroll: u16) {
    let title = format!("PLAN {number} · EPISODE MAP");
    let block = theme::panel(&title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let per_row = tiles_per_row(inner.width);
    let rows = all.len().div_ceil(per_row);
    let fit = usize::from(tile_rows_fit(inner.height));
    let first = usize::from(scroll).min(rows.saturating_sub(fit));
    for (row, chunk) in all.chunks(per_row).enumerate().skip(first).take(fit) {
        let y = step_from(inner.y, row - first, TILE_HEIGHT);
        for (col, (episode, status)) in chunk.iter().enumerate() {
            let x = step_from(inner.x, col, TILE_WIDTH);
            let tile = Rect::new(x, y, TILE_WIDTH, TILE_HEIGHT).intersection(inner);
            render_tile(frame, tile, *episode, *status);
        }
    }
}

/// `origin` plus `index` steps of `step`, saturating: a tile's line from its row, or its column
/// from its place in the row.
fn step_from(origin: u16, index: usize, step: u16) -> u16 {
    origin.saturating_add(
        u16::try_from(index)
            .unwrap_or(u16::MAX)
            .saturating_mul(step),
    )
}

fn render_tile(frame: &mut Frame, area: Rect, episode: u32, status: Status) {
    // A tile cut short by the panel's end loses its bottom edge, so its two lines still show.
    let borders = if area.height < TILE_HEIGHT {
        Borders::TOP | Borders::LEFT | Borders::RIGHT
    } else {
        Borders::ALL
    };
    let block = Block::bordered()
        .borders(borders)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(status.colour()));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let label = Line::styled(
        format!("E{episode:02}"),
        Style::new()
            .fg(status.colour())
            .add_modifier(Modifier::BOLD),
    );
    let word = Line::styled(status.word(), Style::new().fg(theme::DIM));
    frame.render_widget(Paragraph::new(vec![label, word]), inner);
}

/// The explanation in place of the map, cut to the panel and scrolled by lines.
fn render_why(frame: &mut Frame, area: Rect, number: usize, why: &[String], scroll: u16) {
    let title = format!("WHY PLAN {number}");
    let block = theme::panel(&title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let lines: Vec<Line> = why
        .iter()
        .map(|l| Line::raw(cut(&clean(l), usize::from(inner.width))))
        .collect();
    let furthest = lines.len().saturating_sub(usize::from(inner.height));
    let first = u16::try_from(usize::from(scroll).min(furthest)).unwrap_or(u16::MAX);
    frame.render_widget(Paragraph::new(lines).scroll((first, 0)), inner);
}

fn render_legend(frame: &mut Frame, area: Rect) {
    let mut spans = vec![Span::raw(" ")];
    for (i, (colour, label)) in [
        (RELEASE, "one release"),
        (FILLED, "filled from ranking"),
        (MISSING, "missing"),
        (HAVE, "already have"),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled("■ ", Style::new().fg(colour)));
        spans.push(Span::styled(label, Style::new().fg(theme::DIM)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// SUMMARY: how many episodes matched the release, diverged, are missing and are already had.
fn render_summary(frame: &mut Frame, area: Rect, all: &[(u32, Status)]) {
    let block = theme::panel("SUMMARY");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut spans = Vec::new();
    let mut part = |status: Status, label: &str| {
        if !spans.is_empty() {
            spans.push(Span::raw("   "));
        }
        spans.push(Span::styled(
            count(all, status).to_string(),
            Style::new()
                .fg(status.colour())
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(format!(" {label}")));
    };
    part(Status::Release, "matched");
    part(Status::Filled, "diverged");
    part(Status::Missing, "missing");
    if count(all, Status::Have) > 0 {
        part(Status::Have, "have");
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), inner);
}
