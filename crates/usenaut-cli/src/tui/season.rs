//! The season-plan screen: the ways to assemble a season, and the selected plan episode by episode.

use std::collections::BTreeMap;

use ratatui::Frame;
use ratatui::crossterm::event::KeyModifiers;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

use super::shortlist::clean;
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
                    episodes: by_episode.into_values().collect(),
                    missing: plan.missing.clone(),
                }
            })
            .collect();
        SeasonModel {
            banners: season.banners.iter().map(|b| clean(b)).collect(),
            plans,
            explanation: None,
        }
    }
}

/// What a key did.
#[derive(Debug, Clone, PartialEq)]
pub enum SeasonOutcome {
    /// The cursor moved to this plan.
    Move(usize),
    /// Download this plan.
    Pick(usize),
    /// Toggle the explanation of this plan.
    Explain(usize),
    /// The pane's new first line.
    Scroll(u16),
    Skip,
    Ignored,
}

/// Lines one PgUp or PgDn moves the pane.
pub const SEASON_PAGE: u16 = 10;

const HELP: &str = "j/k move · Enter pick · 1-9 pick · x explain · PgUp/PgDn scroll · q skip";
const MARKER: &str = "▶ ";
const ELLIPSIS: char = '…';
/// Lines the pane keeps, whatever the table asks for.
const PANE_MIN: u16 = 3;
/// Columns of the table beside the summary: the marker, the number column and the spacing.
const SUMMARY_FIXED: usize = 6;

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
        KeyCode::Char('x') if selected < plans => SeasonOutcome::Explain(selected),
        KeyCode::PageDown => SeasonOutcome::Scroll(scroll.saturating_add(SEASON_PAGE)),
        KeyCode::PageUp => SeasonOutcome::Scroll(scroll.saturating_sub(SEASON_PAGE)),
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

/// The pane's lines for plan `plan`: `E01  <name>` with its marks, then the missing line.
fn episode_lines(plan: &PlanView, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = plan
        .episodes
        .iter()
        .map(|e| {
            let head = format!("E{:02}  ", e.episode);
            if e.name.is_empty() && e.already_have {
                return format!("{head}(already have)");
            }
            let mut marks = String::new();
            if !e.from_primary {
                marks.push_str("  filled");
            }
            if e.already_have {
                marks.push_str("  have");
            }
            let room = width
                .saturating_sub(head.chars().count() + marks.chars().count())
                .max(1);
            format!("{head}{}{marks}", cut(&clean(&e.name), room))
        })
        .collect();
    if !plan.missing.is_empty() {
        let list: Vec<String> = plan.missing.iter().map(|n| format!("E{n:02}")).collect();
        lines.push(format!("missing: {}", list.join(", ")));
    }
    lines
}

/// Lines the table gets on a screen `height` lines tall: its header and every plan, less what
/// would leave the pane under its minimum, and never under the header and one row.
fn table_height(model: &SeasonModel, height: u16) -> u16 {
    let banners = u16::try_from(model.banners.len()).unwrap_or(u16::MAX);
    let room = height.saturating_sub(banners).saturating_sub(1);
    u16::try_from(model.plans.len() + 1)
        .unwrap_or(u16::MAX)
        .min(room.saturating_sub(PANE_MIN))
        .max(2)
}

/// Lines the pane gets on a screen `height` lines tall: what is left under the banners, the table
/// and the help line. The renderer's layout and the loop's scroll limit both read this.
pub fn season_pane_height(model: &SeasonModel, height: u16) -> u16 {
    let banners = u16::try_from(model.banners.len()).unwrap_or(u16::MAX);
    height
        .saturating_sub(banners)
        .saturating_sub(table_height(model, height))
        .saturating_sub(1)
}

/// How many lines the pane holds for plan `selected`: the explanation's, or the episodes' and the
/// missing line.
pub fn season_pane_len(model: &SeasonModel, selected: usize) -> usize {
    match (&model.explanation, model.plans.get(selected)) {
        (Some(why), _) => why.len(),
        (None, Some(plan)) => plan.episodes.len() + usize::from(!plan.missing.is_empty()),
        (None, None) => 0,
    }
}

/// The furthest the pane can scroll on a screen `height` lines tall: its lines less the ones the
/// drawn pane shows. The loop limits PgDn to this.
pub fn season_scroll_limit(model: &SeasonModel, selected: usize, height: u16) -> u16 {
    let furthest = season_pane_len(model, selected)
        .saturating_sub(usize::from(season_pane_height(model, height)));
    u16::try_from(furthest).unwrap_or(u16::MAX)
}

/// Draw the plans with the cursor on `selected`, and below them the selected plan's pane (or the
/// explanation), scrolled by `scroll` lines and clamped at the end.
pub fn render_season(frame: &mut Frame, model: &SeasonModel, selected: usize, scroll: u16) {
    let area = frame.area();
    let rows_of = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    let table_height = table_height(model, area.height);
    let banners = rows_of(model.banners.len());
    let [banner_area, table_area, pane_area, help_area] = Layout::vertical([
        Constraint::Length(banners),
        Constraint::Length(table_height),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);

    let text: Vec<String> = model.banners.iter().map(|l| clean(l)).collect();
    frame.render_widget(Paragraph::new(text.join("\n")), banner_area);

    let width = usize::from(table_area.width);
    let header =
        Row::new(["#", "Plan"].map(Cell::from)).style(Style::new().add_modifier(Modifier::BOLD));
    let body = model.plans.iter().map(|p| {
        Row::new([
            Cell::from(p.number.to_string()),
            Cell::from(cut(&clean(&p.summary), width.saturating_sub(SUMMARY_FIXED))),
        ])
    });
    let table = Table::new(body, [Constraint::Length(3), Constraint::Min(1)])
        .header(header)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol(MARKER);
    let mut state = TableState::default().with_selected(Some(selected));
    frame.render_stateful_widget(table, table_area, &mut state);

    let lines: Vec<String> = match (&model.explanation, model.plans.get(selected)) {
        (Some(why), _) => why
            .iter()
            .map(|l| cut(&clean(l), usize::from(pane_area.width)))
            .collect(),
        (None, Some(plan)) => episode_lines(plan, usize::from(pane_area.width)),
        (None, None) => Vec::new(),
    };
    let furthest = lines.len().saturating_sub(usize::from(pane_area.height));
    let first = u16::try_from(usize::from(scroll).min(furthest)).unwrap_or(u16::MAX);
    let lines: Vec<Line> = lines.into_iter().map(Line::raw).collect();
    frame.render_widget(Paragraph::new(lines).scroll((first, 0)), pane_area);
    frame.render_widget(Paragraph::new(HELP), help_area);
}
