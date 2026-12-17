//! Series screen acceptance checks at the actual terminal width.
use ratatui::style::Color;
use ratatui::{Terminal, backend::TestBackend};
use usenaut_cli::tui::series::{SeriesModel, SeriesOutcome, on_series_key, render_series};
use usenaut_cli::tui::{KeyCode, KeyEvent};
use usenaut_core::get::{SeasonRow, SeriesSession};
use usenaut_core::metadata::ShowMatch;

fn model_with_rows(reason: &str, rows: &[(u32, u32, u32)]) -> SeriesModel {
    let mut series = SeriesSession::new(
        ShowMatch {
            tvmaze_id: 216,
            name: "Rick and Morty".to_owned(),
            premiered_year: Some(2013),
            status: "Running".to_owned(),
        },
        reason.to_owned(),
    );
    series.rows = rows
        .iter()
        .copied()
        .map(|(season, aired, found)| SeasonRow {
            season,
            aired,
            found,
            best: (found > 0).then_some(1080),
            have: 0,
            note: "test note".to_owned(),
        })
        .collect();
    series.searched = vec![
        "Rick and Morty s01".to_owned(),
        "Rick and Morty s03".to_owned(),
    ];
    SeriesModel::from_series(&series, "rick and morty")
}

fn model(reason: &str) -> SeriesModel {
    model_with_rows(reason, &[(1, 10, 0), (2, 10, 3), (3, 6, 5)])
}

fn draw(
    model: &SeriesModel,
    width: u16,
) -> Result<ratatui::buffer::Buffer, Box<dyn std::error::Error>> {
    let mut term = Terminal::new(TestBackend::new(width, 38))?;
    term.draw(|frame| render_series(frame, model, model.opening(), None))?;
    Ok(term.backend().buffer().clone())
}

fn text(buffer: &ratatui::buffer::Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

#[test]
fn series_screen_shows_header_rows_bar_and_keys() -> Result<(), Box<dyn std::error::Error>> {
    let m = model("read as TV");
    let screen = draw(&m, 140)?;
    assert_eq!(
        m.header_right(),
        "Rick and Morty (2013) · 3 seasons · 26 episodes"
    );
    assert!(text(&screen, 0).contains("\"rick and morty\" · read as TV"));
    let rows: Vec<_> = (0..38).map(|y| text(&screen, y)).collect();
    let zero = rows
        .iter()
        .position(|line| line.contains("0/10"))
        .ok_or("no zero row")?;
    let partial = rows
        .iter()
        .position(|line| line.contains("3/10"))
        .ok_or("no partial row")?;
    assert!(rows[zero].contains("··········"));
    assert!(rows[partial].contains("■■■·······"));
    let scaled = draw(&model_with_rows("read as TV", &[(1, 20, 5)]), 140)?;
    assert!(
        (0..38)
            .map(|y| text(&scaled, y))
            .any(|row| row.contains("5/20") && row.contains("■■■·······"))
    );
    assert_eq!(
        screen[(
            rows[zero].find("0/10").ok_or("no zero count")? as u16,
            zero as u16
        )]
            .fg,
        Color::Red
    );
    assert_eq!(
        screen[(
            rows[partial].find("3/10").ok_or("no partial count")? as u16,
            partial as u16
        )]
            .fg,
        Color::Yellow
    );
    assert!(
        rows.iter()
            .any(|line| line.contains("▌") && line.contains("s03"))
    );
    assert!(
        rows.iter()
            .any(|line| line.contains("↑↓ season   enter open its plan   D desperate   q quit"))
    );
    Ok(())
}

#[test]
fn series_screen_drops_the_bar_then_notes_and_clips_a_long_reason()
-> Result<(), Box<dyn std::error::Error>> {
    let m = model(&"very long reason ".repeat(20));
    let full = draw(&m, 140)?;
    assert!(text(&full, 0).ends_with(&m.header_right()));
    for (width, notes) in [(95, true), (85, false)] {
        let narrow = draw(&m, width)?;
        let rows: String = (0..38).map(|y| text(&narrow, y)).collect();
        assert!(!rows.contains('■'));
        assert_eq!(rows.contains("test note"), notes);
    }
    Ok(())
}

#[test]
fn series_screen_clamps_moves_and_opens_by_season_number() {
    let m = model_with_rows(
        "read as TV",
        &[(1, 10, 0), (2, 10, 3), (3, 20, 5), (4, 8, 0)],
    );
    assert_eq!(m.opening(), 2);
    for (row, key, expected) in [
        (0, KeyCode::Up, SeriesOutcome::Move(0)),
        (3, KeyCode::Down, SeriesOutcome::Move(3)),
        (2, KeyCode::Enter, SeriesOutcome::Open(3)),
        (2, KeyCode::Char('q'), SeriesOutcome::Quit),
        (2, KeyCode::Char('D'), SeriesOutcome::Desperate),
    ] {
        assert_eq!(on_series_key(&m, row, KeyEvent::from(key)), expected);
    }
}

#[test]
fn crowded_series_keeps_the_selection_and_both_notices_visible()
-> Result<(), Box<dyn std::error::Error>> {
    let mut series = SeriesSession::new(
        ShowMatch {
            tvmaze_id: 216,
            name: "Rick and Morty".to_owned(),
            premiered_year: Some(2013),
            status: "Running".to_owned(),
        },
        "read as TV".to_owned(),
    );
    series.rows = (1..=9)
        .map(|season| SeasonRow {
            season,
            aired: 10,
            found: u32::from(season == 9),
            best: None,
            have: 0,
            note: "test note".to_owned(),
        })
        .collect();
    series.banners.push("history unavailable: test".to_owned());
    series.searched = vec![
        "Rick and Morty s01".to_owned(),
        "Rick and Morty s09".to_owned(),
    ];
    let model = SeriesModel::from_series(&series, "rick and morty");
    let mut term = Terminal::new(TestBackend::new(140, 17))?;
    term.draw(|frame| render_series(frame, &model, 8, Some("s01: nothing to plan")))?;
    let screen = term.backend().buffer();
    let rows: Vec<_> = (0..17).map(|y| text(screen, y)).collect();
    assert!(
        rows.iter()
            .any(|row| row.contains("▌") && row.contains("s09"))
    );
    for notice in ["history unavailable: test", "s01: nothing to plan"] {
        assert!(
            rows.iter().any(|row| row.contains(notice)),
            "{notice}: {rows:?}"
        );
    }
    Ok(())
}
