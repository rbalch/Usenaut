use std::convert::Infallible;
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use usenaut_cli::tui::thinking::{Thinking, moon_frame, render_thinking_sonar, thinking_line};

fn reading(facts: &[&str]) -> Thinking {
    Thinking {
        label: "reading the request".to_owned(),
        started: Instant::now(),
        facts: facts.iter().map(|fact| (*fact).to_owned()).collect(),
    }
}

fn draw(ms: u64, facts: &[&str]) -> Result<Buffer, Infallible> {
    let thinking = reading(facts);
    let mut terminal = Terminal::new(TestBackend::new(80, 2))?;
    terminal.draw(|frame| {
        render_thinking_sonar(
            frame,
            frame.area(),
            &thinking,
            thinking.started + Duration::from_millis(ms),
        );
    })?;
    Ok(terminal.backend().buffer().clone())
}

fn text(buf: &Buffer, line: u16, xs: std::ops::Range<u16>) -> String {
    xs.map(|x| buf[(x, line)].symbol()).collect()
}

#[test]
fn moon_cycles_every_two_hundred_milliseconds() {
    assert_eq!(
        [0, 200, 450, 650, 800].map(|ms| moon_frame(Duration::from_millis(ms))),
        ['◜', '◝', '◞', '◟', '◜']
    );
}

#[test]
fn thinking_line_shows_the_label_and_whole_seconds() {
    let thinking = reading(&[]);
    let line =
        |ms| thinking_line(&thinking, thinking.started + Duration::from_millis(ms)).to_string();
    assert_eq!(line(450), "◞◉ inkling · reading the request · 0 s");
    assert!(line(2100).ends_with(" · 2 s"));
}

#[test]
fn sonar_leaves_room_for_every_digit_of_elapsed_seconds() -> Result<(), Infallible> {
    let facts = ["TVmaze", "TMDB"];
    let first = draw(0, &facts)?;
    assert_eq!(text(&first, 1, 0..4), "◜◉ ◖");
    assert_eq!(
        text(&first, 1, 45..80),
        "inkling · reading the request · 0 s"
    );
    let later = draw(10_000, &facts)?;
    assert_eq!(
        text(&later, 1, 44..80),
        "inkling · reading the request · 10 s"
    );
    for (buf, third_space) in [(&first, 44), (&later, 43)] {
        assert_eq!(text(buf, 1, third_space - 2..third_space + 1), "   ");
    }
    Ok(())
}

#[test]
fn facts_echo_on_contact_then_dim_between_rings() -> Result<(), Infallible> {
    let facts = ["TVmaze", "TMDB"];
    let before = draw(0, &facts)?;
    for x in [17, 29] {
        let fact = &before[(x, 1)];
        assert_eq!(fact.symbol(), "◇");
        assert!(fact.modifier.contains(Modifier::DIM));
    }
    let active = draw(1_300, &facts)?;
    let fact = &active[(17, 1)];
    assert_eq!(fact.symbol(), "◆");
    assert_eq!(fact.fg, Color::Yellow);
    assert!(fact.modifier.contains(Modifier::BOLD));
    assert_eq!(text(&active, 0, 14..20), "TVmaze");
    assert!((14..20).all(|x| active[(x, 0)].fg == Color::Yellow));
    let cooling = draw(2_100, &facts)?;
    assert_eq!(cooling[(17, 1)].symbol(), "◇");
    assert_eq!(cooling[(17, 1)].fg, Color::Yellow);
    assert_eq!(text(&cooling, 0, 14..20), "      ");
    Ok(())
}

#[test]
fn rings_have_a_bold_lead_and_a_plain_tail() -> Result<(), Infallible> {
    let buf = draw(300, &[])?;
    for (x, bold) in [(7, true), (6, false)] {
        let cell = &buf[(x, 1)];
        assert_eq!(cell.symbol(), ")");
        assert_eq!(cell.fg, Color::Cyan);
        assert_eq!(cell.modifier.contains(Modifier::BOLD), bold);
    }
    Ok(())
}

#[test]
fn no_facts_draws_only_rings_and_dim_ticks() -> Result<(), Infallible> {
    let buf = draw(0, &[])?;
    assert!(!text(&buf, 1, 0..80).contains(['◇', '◆']));
    assert_eq!(buf[(12, 1)].symbol(), "·");
    assert!(buf[(12, 1)].modifier.contains(Modifier::DIM));
    Ok(())
}

#[test]
fn the_second_ring_lights_the_fact_again() -> Result<(), Infallible> {
    let next = draw(2_200, &["TVmaze", "TMDB"])?;
    let fact = &next[(17, 1)];
    assert_eq!(fact.symbol(), "◆");
    assert_eq!(fact.fg, Color::Yellow);
    assert!(fact.modifier.contains(Modifier::BOLD));
    assert_eq!(text(&next, 0, 14..20), "TVmaze");
    assert!((14..20).all(|x| next[(x, 0)].fg == Color::Yellow));
    Ok(())
}
