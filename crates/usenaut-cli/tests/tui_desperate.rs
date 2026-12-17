use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
};
use usenaut_cli::tui::desperate::{
    ConfirmOutcome, FloorOutcome, on_confirm_key, on_floor_key, render_confirm, render_floor,
};
use usenaut_core::{
    get::{DesperatePlan, DesperateSeason, Floor},
    prefs::Bar,
};

#[test]
fn floor_marks_default_and_bar_and_handles_keys() -> Result<(), std::convert::Infallible> {
    let mut screen = Terminal::new(TestBackend::new(140, 38))?;
    let counts = [
        (Floor::P2160, 0),
        (Floor::P1080, 0),
        (Floor::P720, 1),
        (Floor::P480, 2),
        (Floor::Anything, 3),
    ];
    for (bar, labels) in [
        (Bar::P1080, &["1080p (your bar)", "720p (default)"][..]),
        (
            Bar::P720,
            &[
                "720p (your bar, default)",
                "Take every episode available. Lowest resolution?",
            ][..],
        ),
    ] {
        screen.draw(|frame| render_floor(frame, &counts, bar, 2, "French audio"))?;
        let text = format!("{}", screen.backend());
        assert!(text.contains("French audio"), "{text}");
        for label in labels {
            assert!(text.contains(label), "{text}");
        }
    }
    for (key, expected) in [
        (KeyCode::Down, FloorOutcome::Move(3)),
        (KeyCode::Enter, FloorOutcome::Next(Floor::P720)),
        (KeyCode::Esc, FloorOutcome::Back),
    ] {
        assert_eq!(on_floor_key(&counts, 2, KeyEvent::from(key)), expected);
    }
    Ok(())
}

#[test]
fn confirm_shows_total_and_ranges_and_requires_fresh_enter() -> Result<(), std::convert::Infallible>
{
    let mut screen = Terminal::new(TestBackend::new(140, 38))?;
    let mut plan = DesperatePlan::default();
    plan.seasons = (1..=7)
        .map(|season| DesperateSeason {
            season,
            fetch: vec![],
            have: vec![],
            nothing: true,
        })
        .collect();
    plan.episodes = 1;
    plan.bytes = 751_619_276;
    plan.below_bar = 1;
    screen.draw(|frame| render_confirm(frame, &plan, Bar::P1080))?;
    let text = format!("{}", screen.backend());
    assert!(text.contains("s01–s07  nothing available"), "{text}");
    assert!(
        text.contains("1 episode across 1 season · 0.7 GiB · 1 below your bar"),
        "{text}"
    );
    assert_eq!(
        on_confirm_key(&plan, KeyEvent::from(KeyCode::Enter)),
        ConfirmOutcome::Ignored
    );
    assert_eq!(
        on_confirm_key(&plan, KeyEvent::from(KeyCode::Char('Y'))),
        ConfirmOutcome::Go
    );
    assert_eq!(
        on_confirm_key(
            &plan,
            KeyEvent::new_with_kind(
                KeyCode::Char('Y'),
                KeyModifiers::SHIFT,
                KeyEventKind::Repeat
            )
        ),
        ConfirmOutcome::Ignored
    );
    assert_eq!(
        on_confirm_key(&plan, KeyEvent::from(KeyCode::Esc)),
        ConfirmOutcome::Back
    );
    plan.episodes = 0;
    screen.draw(|frame| render_confirm(frame, &plan, Bar::P1080))?;
    assert!(format!("{}", screen.backend()).contains("nothing new to get"));
    assert_eq!(
        on_confirm_key(&plan, KeyEvent::from(KeyCode::Enter)),
        ConfirmOutcome::Ignored
    );
    Ok(())
}

#[test]
fn adjacent_held_seasons_share_a_line_with_episode_numbers() {
    let mut plan = DesperatePlan::default();
    plan.episodes = 1;
    plan.seasons = (8..=9)
        .map(|season| DesperateSeason {
            season,
            fetch: vec![],
            have: vec![1, 3],
            nothing: false,
        })
        .collect();
    let report = usenaut_cli::tui::desperate::confirm_lines(&plan).join("\n");
    assert!(
        report.contains("s08–s09  skipped: already have E01, E03"),
        "{report}"
    );
}
