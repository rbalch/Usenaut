use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Clear, Paragraph},
};
use usenaut_core::{
    get::{DesperatePlan, Floor},
    prefs::Bar,
};

pub fn floor_label(floor: Floor, bar: Bar, count: usize) -> String {
    let tag = match (floor.label() == bar.to_string(), floor == Floor::P720) {
        (true, true) => " (your bar, default)",
        (true, false) => " (your bar)",
        (false, true) => " (default)",
        (false, false) => "",
    };
    format!("{}{tag} {count} new", floor.label())
}

pub fn render_floor(
    frame: &mut Frame,
    counts: &[(Floor, usize)],
    bar: Bar,
    selected: usize,
    audio: &str,
) {
    draw_floor(frame, counts, bar, selected, audio);
}

pub(crate) fn draw_floor(
    frame: &mut Frame,
    counts: &[(Floor, usize)],
    bar: Bar,
    selected: usize,
    audio: &str,
) -> bool {
    let question = if bar == Bar::P720 {
        "Take every episode available. Lowest resolution?".to_owned()
    } else {
        format!("Take every episode available, even below your {bar} bar. Lowest resolution?")
    };
    let mut lines = vec![Line::raw(question), Line::default()];
    for (index, &(floor, count)) in counts.iter().enumerate() {
        let marker = if selected == index { "▶ " } else { "  " };
        lines.push(Line::styled(
            format!("{marker}{}", floor_label(floor, bar, count)),
            if selected == index {
                Style::new().fg(Color::Yellow)
            } else {
                Style::new()
            },
        ));
    }
    lines.extend([
        Line::default(),
        Line::styled(
            format!(
                "no samples · {} · blocked sources stay blocked · history skips what you have",
                super::shortlist::clean(audio)
            ),
            Style::new().fg(super::theme::DIM),
        ),
        Line::raw("↑↓ floor · enter next · esc back"),
    ]);
    draw_panel(frame, " GO DESPERATE ", lines)
}

fn draw_panel(frame: &mut Frame, title: &str, lines: Vec<Line<'static>>) -> bool {
    let area = frame.area();
    let block = Block::bordered()
        .title(title)
        .border_style(Style::new().fg(Color::Yellow));
    let inner = block.inner(area);
    let fits = usize::from(inner.width) >= lines.iter().map(Line::width).max().unwrap_or_default()
        && usize::from(inner.height) >= lines.len();
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(if fits {
            lines
        } else {
            vec![Line::raw("Resize to read the plan · esc back")]
        }),
        inner,
    );
    fits
}

#[derive(Debug, PartialEq, Eq)]
pub enum FloorOutcome {
    Move(usize),
    Next(Floor),
    Back,
    Ignored,
}

pub fn on_floor_key(counts: &[(Floor, usize)], selected: usize, key: KeyEvent) -> FloorOutcome {
    if key.kind != KeyEventKind::Press || key.modifiers != KeyModifiers::NONE {
        return FloorOutcome::Ignored;
    }
    match key.code {
        KeyCode::Up => FloorOutcome::Move(selected.saturating_sub(1)),
        KeyCode::Down => FloorOutcome::Move((selected + 1).min(counts.len().saturating_sub(1))),
        KeyCode::Enter => counts
            .get(selected)
            .map_or(FloorOutcome::Ignored, |&(floor, _)| {
                FloorOutcome::Next(floor)
            }),
        KeyCode::Esc => FloorOutcome::Back,
        _ => FloorOutcome::Ignored,
    }
}

pub fn confirm_lines(plan: &DesperatePlan) -> Vec<String> {
    if plan.episodes == 0 {
        return vec!["nothing new to get".into()];
    }
    let season_count = plan
        .seasons
        .iter()
        .filter(|season| !season.fetch.is_empty())
        .count()
        .max(1);
    let plural = |n| if n == 1 { "" } else { "s" };
    let size = plan.bytes as f64 / (1u64 << 30) as f64;
    let mut lines = vec![format!(
        "{} episode{} across {season_count} season{} · {size:.1} GiB · {} below your bar",
        plan.episodes,
        plural(plan.episodes),
        plural(season_count),
        plan.below_bar
    )];
    let mut start = 0;
    while let Some(season) = plan.seasons.get(start) {
        let status = season_status(season);
        let mut end = start;
        while plan.seasons.get(end + 1).is_some_and(|next| {
            next.season == plan.seasons[end].season.saturating_add(1)
                && season_status(next) == status
        }) {
            end += 1;
        }
        let label = if end == start {
            format!("s{:02}", season.season)
        } else {
            format!("s{:02}–s{:02}", season.season, plan.seasons[end].season)
        };
        lines.push(format!("{label}  {status}"));
        start = end + 1;
    }
    lines.push("Run the same request again later: it gets only what is new.".into());
    lines
}

fn season_status(season: &usenaut_core::get::DesperateSeason) -> String {
    if season.nothing {
        return "nothing available".into();
    }
    let mut desc = Vec::new();
    if !season.fetch.is_empty() {
        desc.push(format!(
            "fetch {}",
            episode_numbers(season.fetch.iter().map(|ep| ep.episode))
        ));
    }
    if !season.have.is_empty() {
        desc.push(format!(
            "skipped: already have {}",
            episode_numbers(season.have.iter().copied())
        ));
    }
    desc.join(" · ")
}

fn episode_numbers(numbers: impl Iterator<Item = u32>) -> String {
    numbers
        .map(|episode| format!("E{episode:02}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn render_confirm(frame: &mut Frame, plan: &DesperatePlan, _bar: Bar) {
    draw_confirm(frame, plan, 0);
}

#[derive(Default)]
pub(crate) struct ConfirmView {
    pub readable: bool,
    pub last: usize,
}

pub(crate) fn draw_confirm(frame: &mut Frame, plan: &DesperatePlan, scroll: usize) -> ConfirmView {
    const TITLE: &str = " GET EVERYTHING AVAILABLE? ";
    let keys = match plan.episodes {
        0 => "esc back".into(),
        1 => "Y get 1 episode · esc back".into(),
        n => format!("Y get {n} episodes · esc back"),
    };
    let mut report = confirm_lines(plan).into_iter();
    let summary = Line::raw(report.next().unwrap_or_default());
    let width = usize::from(frame.area().width.saturating_sub(2));
    let height = usize::from(frame.area().height.saturating_sub(2));
    let mut details = Vec::new();
    for line in report {
        if Line::raw(&line).width() <= width {
            details.push(Line::raw(line));
            continue;
        }
        let mut current = String::from("  ");
        for word in line.split_whitespace() {
            if Line::raw(&current).width() + Line::raw(word).width() + 1 > width {
                details.push(Line::raw(std::mem::replace(&mut current, "  ".into())));
            }
            if !current.ends_with(' ') {
                current.push(' ');
            }
            current.push_str(word);
        }
        details.push(Line::raw(current));
    }
    let mut footer = keys;
    let page = height.saturating_sub(3);
    let last = details.len().saturating_sub(page);
    if last > 0 {
        footer.push_str(" · ↑↓ details");
    }
    let viewable = page > 0 || details.is_empty();
    let lines = std::iter::once(summary)
        .chain(details.into_iter().skip(scroll.min(last)).take(page))
        .chain([Line::default(), Line::raw(footer)])
        .collect();
    let fits = if viewable {
        draw_panel(frame, TITLE, lines)
    } else {
        draw_panel(
            frame,
            TITLE,
            vec![Line::raw("Resize to read the plan · esc back"); 3],
        );
        false
    };
    ConfirmView {
        readable: fits,
        last,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfirmOutcome {
    Go,
    Back,
    Ignored,
}

pub fn on_confirm_key(plan: &DesperatePlan, key: KeyEvent) -> ConfirmOutcome {
    if key.kind != KeyEventKind::Press
        || !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
    {
        return ConfirmOutcome::Ignored;
    }
    match key.code {
        KeyCode::Char('Y') if plan.episodes > 0 => ConfirmOutcome::Go,
        KeyCode::Esc => ConfirmOutcome::Back,
        _ => ConfirmOutcome::Ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn a_short_floor_hides_choices_and_long_details_scroll() -> Result<(), std::convert::Infallible>
    {
        let mut terminal = Terminal::new(TestBackend::new(140, 7))?;
        let counts = Floor::ALL.map(|floor| (floor, 0));
        let mut visible = true;
        terminal
            .draw(|frame| visible = draw_floor(frame, &counts, Bar::P1080, 2, "French audio"))?;
        assert!(!visible);
        terminal.backend_mut().resize(140, 38);
        terminal
            .draw(|frame| visible = draw_floor(frame, &counts, Bar::P1080, 2, "French audio"))?;
        assert!(visible);

        let mut plan = DesperatePlan::default();
        plan.episodes = 1;
        plan.seasons = (1..=40)
            .map(|season| usenaut_core::get::DesperateSeason {
                season,
                have: vec![season],
                fetch: vec![],
                nothing: false,
            })
            .collect();
        let mut view = ConfirmView::default();
        terminal.draw(|frame| view = draw_confirm(frame, &plan, 0))?;
        assert!(view.readable && view.last > 0);
        assert!(!format!("{}", terminal.backend()).contains("s40"));
        terminal.draw(|frame| {
            draw_confirm(frame, &plan, view.last);
        })?;
        let text = format!("{}", terminal.backend());
        assert!(
            text.contains("s40") && text.contains("Y get 1 episode"),
            "{text}"
        );
        Ok(())
    }
}
