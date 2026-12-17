//! The dig screen: the title ladder drawn as a descent, so a hard find looks deep and the
//! human can see which rung found the pick and what each rung added.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use usenaut_core::ladder::{Provenance, StepReport};
use usenaut_core::rank::BarReport;

use super::shortlist::{cells, clean, truncate};
use super::theme;
use super::{DigModel, RungState, RungView, ShortlistModel};

/// The ladder's rungs in order, each with its fixed depth. Rung `r` shows only when reported.
const LADDER: [(&str, &str); 5] = [
    ("1", "0 m"),
    ("2a", "−1 km"),
    ("r", "−1.5 km"),
    ("2b", "−2 km"),
    ("3", "−5 km"),
];
/// Columns of the rail on the left, of the telemetry column on the right.
const RAIL_WIDTH: u16 = 16;
const SIDE_WIDTH: u16 = 36;
/// Cells the depth label is right-aligned in; the node follows a space after it.
const DEPTH_WIDTH: usize = 7;
/// Lines the TELEMETRY panel and the SURFACED card take, borders included.
const TELEMETRY_HEIGHT: u16 = 7;
const SURFACED_HEIGHT: u16 = 5;
/// Cells a telemetry label is padded to.
const LABEL_WIDTH: usize = 22;
/// Cells a query line keeps for its count: `4 new · 1 meets ✔` and a space.
const COUNT_WIDTH: u16 = 20;
/// The lines a card's border takes, and the fewest inner lines a card has.
const BORDER: u16 = 2;
const INNER_MIN: u16 = 2;

impl DigModel {
    /// The model from the ladder's reports, the rung that found row 1 and the ranking's
    /// counts. No reports give no rungs: the ladder did not run.
    pub fn build(
        steps: &[StepReport],
        struck: Option<&Provenance>,
        report: &BarReport,
        dropped: usize,
        surfaced: Option<(String, i32, String)>,
    ) -> DigModel {
        let struck = struck.map(rung_of);
        let rungs = if steps.is_empty() {
            Vec::new()
        } else {
            LADDER
                .iter()
                .filter(|(id, _)| *id != "r" || steps.iter().any(|s| s.step == "r"))
                .map(|(id, depth)| {
                    let reports: Vec<&StepReport> =
                        steps.iter().filter(|s| s.step == *id).collect();
                    let queries: Vec<(String, usize, usize)> = reports
                        .iter()
                        .filter(|s| is_query(s))
                        .filter_map(|s| Some((s.query.clone()?, s.new_rows, s.met)))
                        .collect();
                    let rescue = reports
                        .iter()
                        .find_map(|s| s.rescue)
                        .map(|r| (r.read, r.changed));
                    let skipped = reports.iter().find_map(|s| s.skipped.clone());
                    let state = if struck == Some(*id) {
                        RungState::Struck
                    } else if !queries.is_empty() {
                        RungState::Ran
                    } else if let Some(reason) = skipped {
                        RungState::Skipped(reason)
                    } else if reports.is_empty() {
                        RungState::NotNeeded
                    } else {
                        RungState::Ran
                    };
                    RungView {
                        id: (*id).to_owned(),
                        depth: (*depth).to_owned(),
                        state,
                        queries,
                        rescue,
                    }
                })
                .collect()
        };
        DigModel {
            rungs,
            queries: steps.iter().filter(|s| is_query(s)).count(),
            ranked: report.of,
            dropped,
            met: report.met,
            bar: report.bar.to_string(),
            good_4k: report.good_4k.len(),
            surfaced,
        }
    }
}

/// Does this report stand for one query? The rescue report does not: it searches nothing.
fn is_query(step: &StepReport) -> bool {
    step.query.is_some() && step.rescue.is_none()
}

/// The rung a row's provenance says found it.
fn rung_of(provenance: &Provenance) -> &'static str {
    match provenance {
        Provenance::Title(_) => "1",
        Provenance::TmdbAlternative(_) | Provenance::Rule(_) => "2a",
        Provenance::LlmPhrase(_) => "2b",
        Provenance::Archive { .. } => "3",
        Provenance::Inkling { .. } => "inkling",
    }
}

/// What a rung's card says the rung does.
fn what(id: &str) -> &'static str {
    match id {
        "1" => "your words",
        "2a" => "TMDB's other titles",
        "r" => "name rescue",
        "2b" => "LLM phrases",
        "3" => "RAR sets",
        _ => "",
    }
}

fn dim() -> Style {
    Style::new().fg(theme::DIM)
}

fn struck_index(rungs: &[RungView]) -> Option<usize> {
    rungs.iter().position(|r| r.state == RungState::Struck)
}

/// Draw the dig screen from `model.dig`.
pub fn render_dig(frame: &mut Frame, model: &ShortlistModel) {
    let dig = &model.dig;
    let [head, body, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    theme::header(
        frame,
        head,
        &clean(&model.command),
        header_stats(&dig.rungs),
    );
    let [rail, middle, side] = Layout::horizontal([
        Constraint::Length(RAIL_WIDTH),
        Constraint::Fill(1),
        Constraint::Length(SIDE_WIDTH),
    ])
    .areas(body);
    if dig.rungs.is_empty() {
        render_not_run(frame, rail.union(middle));
    } else {
        render_ladder(frame, rail, middle, dig);
    }
    render_side(frame, side, dig);
    theme::key_bar(frame, keys, &[("t", "back"), ("q", "quit")]);
}

/// The header's right-hand text: which rung found the pick, or nothing.
fn header_stats(rungs: &[RungView]) -> Vec<Span<'static>> {
    let Some(rung) = struck_index(rungs).map(|i| &rungs[i]) else {
        return Vec::new();
    };
    let lead = if rung.id == "1" {
        "found at step "
    } else {
        "dug to step "
    };
    vec![
        Span::styled(lead, dim()),
        Span::styled(
            clean(&rung.id),
            Style::new()
                .fg(theme::RESOLUTION)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ]
}

/// The one panel that stands for a search whose ladder did not run.
fn render_not_run(frame: &mut Frame, area: Rect) {
    let area = Rect {
        height: area.height.min(3),
        ..area
    };
    let block = theme::panel("DIG");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(Line::styled(
            "the title ladder did not run for this search",
            dim(),
        )),
        inner,
    );
}

/// The inner lines a rung's card has.
fn inner_lines(rung: &RungView) -> u16 {
    let lines = rung.queries.len() + usize::from(rung.rescue.is_some());
    u16::try_from(lines).unwrap_or(u16::MAX).max(INNER_MIN)
}

/// The rail and the step cards, one card per rung, the rail's node on each card's first line.
fn render_ladder(frame: &mut Frame, rail: Rect, middle: Rect, dig: &DigModel) {
    let struck = struck_index(&dig.rungs);
    let lit = |i: usize| struck.is_some_and(|s| i <= s);
    let mut gauge: Vec<Line> = vec![Line::raw(""); usize::from(middle.height)];
    let mut top = 0u16;
    let mut previous: Option<usize> = None;
    for (i, rung) in dig.rungs.iter().enumerate() {
        let height = inner_lines(rung).saturating_add(BORDER);
        let area = Rect::new(middle.x, middle.y.saturating_add(top), middle.width, height)
            .intersection(middle);
        if area.height > 0 {
            render_card(frame, area, rung, struck == Some(i));
        }
        let node = usize::from(top) + 1;
        if let Some(prev) = previous {
            let colour = if lit(i) {
                theme::RESOLUTION
            } else {
                theme::DIM
            };
            for line in gauge.iter_mut().take(node).skip(prev + 1) {
                *line = rail_line(colour);
            }
        }
        if node < gauge.len() {
            gauge[node] = node_line(rung, lit(i));
        }
        previous = Some(node);
        top = top.saturating_add(height);
    }
    frame.render_widget(Paragraph::new(gauge), rail);
}

/// A rail line between two nodes: the `┃` sits under the node.
fn rail_line(colour: Color) -> Line<'static> {
    Line::from(vec![
        Span::raw(" ".repeat(DEPTH_WIDTH + 1)),
        Span::styled("┃", Style::new().fg(colour)),
    ])
}

/// A rung's node: its depth, the node and its id.
fn node_line(rung: &RungView, lit: bool) -> Line<'static> {
    let colour = if lit { theme::RESOLUTION } else { theme::DIM };
    let node = if rung.state == RungState::Struck {
        "◉"
    } else {
        "◯"
    };
    let depth = clean(&rung.depth);
    let pad = DEPTH_WIDTH.saturating_sub(depth.chars().map(cells).sum());
    Line::from(vec![
        Span::styled(format!("{}{depth} ", " ".repeat(pad)), dim()),
        Span::styled(node, Style::new().fg(colour)),
        Span::styled(
            format!(" {}", clean(&rung.id)),
            Style::new().fg(colour).add_modifier(Modifier::BOLD),
        ),
    ])
}

/// A rounded card titled ` title ` in `colour`; its inner area.
fn card(frame: &mut Frame, area: Rect, title: &str, colour: Color) -> Rect {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(colour))
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(colour).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

/// One rung's card: its queries, its rescue counts, or why it has none.
fn render_card(frame: &mut Frame, area: Rect, rung: &RungView, struck: bool) {
    let id = clean(&rung.id);
    let mut title = match what(&rung.id) {
        "" => format!("STEP {id}"),
        what => format!("STEP {id} · {what}"),
    };
    if struck {
        title.push_str(" · STRUCK");
    }
    let colour = if struck {
        theme::RESOLUTION
    } else {
        theme::DIM
    };
    let inner = card(frame, area, &title, colour);
    let room = usize::from(inner.width.saturating_sub(COUNT_WIDTH));
    let mut lines: Vec<Line> = Vec::new();
    if let Some((read, changed)) = rung.rescue {
        lines.push(Line::raw(format!("read {read} · changed {changed}")));
    }
    for (text, new, met) in &rung.queries {
        let query = truncate(&clean(&format!("\"{text}\"")), room);
        let pad = room.saturating_sub(query.chars().map(cells).sum());
        let (count, style) = if *met > 0 {
            (
                format!("{new} new · {met} meets ✔"),
                Style::new().fg(theme::RESOLUTION),
            )
        } else if *new > 0 {
            (format!("{new} new"), Style::new())
        } else {
            ("0 new".to_owned(), dim())
        };
        let text_style = if *new > 0 { Style::new() } else { dim() };
        lines.push(Line::from(vec![
            Span::styled(format!("{query}{}", " ".repeat(pad)), text_style),
            Span::styled(count, style),
        ]));
    }
    if rung.queries.is_empty() && rung.rescue.is_none() {
        match &rung.state {
            RungState::Skipped(reason) => {
                lines.push(Line::styled(format!("skipped: {}", clean(reason)), dim()));
            }
            RungState::NotNeeded => lines.push(Line::styled("not needed", dim())),
            RungState::Struck | RungState::Ran => {}
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The right column: TELEMETRY, and under it what surfaced.
fn render_side(frame: &mut Frame, side: Rect, dig: &DigModel) {
    let [telemetry, surfaced, _] = Layout::vertical([
        Constraint::Length(TELEMETRY_HEIGHT),
        Constraint::Length(SURFACED_HEIGHT),
        Constraint::Min(0),
    ])
    .areas(side);
    let block = theme::panel("TELEMETRY");
    let inner = block.inner(telemetry);
    frame.render_widget(block, telemetry);
    let line = |label: &str, value: Span<'static>| {
        Line::from(vec![
            Span::styled(format!("{label:<LABEL_WIDTH$}"), dim()),
            value,
        ])
    };
    let good = if dig.good_4k == 0 {
        Span::styled("none", dim())
    } else {
        Span::styled(dig.good_4k.to_string(), Style::new().fg(theme::RESOLUTION))
    };
    let lines = vec![
        line("queries fired", Span::raw(dig.queries.to_string())),
        line("rows ranked", Span::raw(dig.ranked.to_string())),
        line(
            "rows dropped",
            Span::styled(dig.dropped.to_string(), Style::new().fg(theme::PENALTY)),
        ),
        line(
            &format!("meets {}", clean(&dig.bar)),
            Span::styled(dig.met.to_string(), Style::new().fg(theme::RESOLUTION)),
        ),
        line("good 4K", good),
    ];
    frame.render_widget(Paragraph::new(lines), inner);

    let width = usize::from(surfaced.width.saturating_sub(BORDER));
    match &dig.surfaced {
        Some((name, score, facts)) => {
            let inner = card(
                frame,
                surfaced,
                &format!("SURFACED ★ {score}"),
                theme::RESOLUTION,
            );
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(
                        truncate(&clean(name), width),
                        Style::new().add_modifier(Modifier::BOLD),
                    ),
                    Line::styled(truncate(&clean(facts), width), dim()),
                ]),
                inner,
            );
        }
        None => {
            let inner = card(frame, surfaced, "SURFACED", theme::DIM);
            frame.render_widget(
                Paragraph::new(Line::styled("nothing surfaced", dim())),
                inner,
            );
        }
    }
}
