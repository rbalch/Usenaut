//! Acceptance tests for TP-01: the shortlist screen, on ratatui's `TestBackend`, and its keys.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Modifier;
use usenaut_cli::tui::shortlist::{KeyOutcome, on_key, render, start};
use usenaut_cli::tui::{RowView, ShortlistModel};
use usenaut_core::get::Action;
use usenaut_core::history::PickedBy;

fn row(number: usize, name: &str, resolution: &str) -> RowView {
    RowView {
        number,
        score: 100 - number as i32,
        name: name.to_owned(),
        resolution: resolution.to_owned(),
        codec: "x265".to_owned(),
        source: "WEB-DL".to_owned(),
        group: format!("GRP{number}"),
        size: "12.3 GiB".to_owned(),
        grade: "1080p".to_owned(),
    }
}

fn model(preselected: Option<usize>) -> ShortlistModel {
    ShortlistModel {
        rows: vec![
            row(1, "Dune.Part.Two.2160p-Kebab.mkv", "2160p"),
            row(2, "Dune.Part.Two.1080p-ildragonero2.mkv", "1080p"),
            row(3, "Dune - Part two.avi", "720p"),
        ],
        preselected,
        banners: vec!["BANNER-LINE".to_owned()],
        report: vec!["meets your 1080p bar: 2 of 3".to_owned()],
    }
}

fn draw(model: &ShortlistModel, selected: usize, width: u16) -> Terminal<TestBackend> {
    let mut terminal = match Terminal::new(TestBackend::new(width, 20)) {
        Ok(t) => t,
        Err(e) => panic!("no terminal: {e}"),
    };
    if let Err(e) = terminal.draw(|f| render(f, model, selected)) {
        panic!("draw failed: {e}");
    }
    terminal
}

fn lines(terminal: &Terminal<TestBackend>) -> Vec<String> {
    let buffer = terminal.backend().buffer();
    let width = usize::from(buffer.area.width);
    buffer
        .content()
        .chunks(width)
        .map(|r| r.iter().map(|c| c.symbol()).collect::<String>())
        .collect()
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn the_screen_shows_the_header_all_rows_a_marked_first_row_and_the_key_help() {
    let m = model(Some(0));
    let t = draw(&m, start(&m), 140);
    let ls = lines(&t);
    let all = ls.join("\n");
    assert!(all.contains("BANNER-LINE"), "{all}");
    assert!(all.contains("Kebab"), "{all}");
    assert!(all.contains("ildragonero2"), "{all}");
    assert!(all.contains("Part two.avi"), "{all}");
    assert!(all.contains("meets your 1080p bar: 2 of 3"), "{all}");
    assert!(
        all.contains("j/k move · Enter pick · 1-9 pick · q quit"),
        "{all}"
    );
    assert!(
        all.contains("Score") || all.contains("Name"),
        "a header row: {all}"
    );
    let first = ls.iter().find(|l| l.contains("Kebab")).map(String::as_str);
    assert!(first.is_some_and(|l| l.starts_with('▶')), "{first:?}");
    let second = ls
        .iter()
        .find(|l| l.contains("ildragonero2"))
        .map(String::as_str);
    assert!(second.is_some_and(|l| !l.contains('▶')), "{second:?}");
    // The selected row is highlighted, an unselected one is not.
    let buffer = t.backend().buffer();
    let at = |needle: &str| {
        ls.iter()
            .position(|l| l.contains(needle))
            .map(|y| buffer[(0u16, y as u16)].modifier)
    };
    let highlighted = at("Kebab").is_some_and(|m| m.contains(Modifier::REVERSED));
    let plain = at("ildragonero2").is_some_and(|m| !m.contains(Modifier::REVERSED));
    assert!(highlighted && plain, "highlight: {highlighted} {plain}");
}

#[test]
fn with_nothing_preselected_row_1_still_begins_with_the_marker() {
    let m = model(None);
    assert_eq!(start(&m), 0);
    let ls = lines(&draw(&m, start(&m), 140));
    let first = ls.iter().find(|l| l.contains("Kebab")).map(String::as_str);
    assert!(first.is_some_and(|l| l.starts_with('▶')), "{first:?}");
}

#[test]
fn the_cursor_starts_on_the_preselected_row() {
    let mut m = model(Some(2));
    assert_eq!(start(&m), 2);
    m.preselected = None;
    assert_eq!(start(&m), 0);
}

#[test]
fn a_300_character_name_is_cut_with_an_ellipsis_at_80_columns_and_never_wraps() {
    let mut m = model(Some(0));
    m.rows[0].name = "A".repeat(300);
    let ls = lines(&draw(&m, 0, 80));
    let hit: Vec<&String> = ls.iter().filter(|l| l.contains("AAAA")).collect();
    assert_eq!(hit.len(), 1, "one line, no wrapping: {ls:?}");
    assert!(hit[0].contains('…'), "{}", hit[0]);
    assert!(hit[0].matches('A').count() < 100, "{}", hit[0]);
}

#[test]
fn an_escape_in_a_name_is_drawn_as_a_question_mark_and_never_reaches_the_buffer() {
    let mut m = model(Some(0));
    m.rows[0].name = "Dune\x1b[31m.mkv".to_owned();
    m.banners = vec!["bad\x1b[2Jbanner".to_owned()];
    let t = draw(&m, 0, 140);
    let all = lines(&t).join("\n");
    assert!(all.contains("Dune?[31m.mkv"), "{all}");
    assert!(all.contains("bad?[2Jbanner"), "{all}");
    assert!(!all.contains('\x1b'));
}

#[test]
fn j_moves_down_and_stops_at_the_last_row() {
    let m = model(Some(0));
    let j = || key(KeyCode::Char('j'));
    assert_eq!(on_key(&m, 0, j()), KeyOutcome::Move(1));
    assert_eq!(on_key(&m, 1, j()), KeyOutcome::Move(2));
    assert_eq!(on_key(&m, 2, j()), KeyOutcome::Move(2));
    assert_eq!(on_key(&m, 0, key(KeyCode::Down)), KeyOutcome::Move(1));
}

#[test]
fn k_moves_up_and_stops_at_the_first_row() {
    let m = model(Some(0));
    assert_eq!(on_key(&m, 0, key(KeyCode::Char('k'))), KeyOutcome::Move(0));
    assert_eq!(on_key(&m, 2, key(KeyCode::Char('k'))), KeyOutcome::Move(1));
    assert_eq!(on_key(&m, 1, key(KeyCode::Up)), KeyOutcome::Move(0));
}

#[test]
fn enter_picks_the_selected_row_and_says_whether_it_was_the_preselected_one() {
    let m = model(Some(0));
    assert_eq!(
        on_key(&m, 0, key(KeyCode::Enter)),
        KeyOutcome::Act(Action::PickVia(0, PickedBy::EnterOnPreselected))
    );
    assert_eq!(
        on_key(&m, 1, key(KeyCode::Enter)),
        KeyOutcome::Act(Action::PickVia(1, PickedBy::Typed))
    );
}

#[test]
fn a_digit_picks_that_row_when_it_exists_and_is_ignored_otherwise() {
    let m = model(Some(0));
    assert_eq!(
        on_key(&m, 0, key(KeyCode::Char('3'))),
        KeyOutcome::Act(Action::PickVia(2, PickedBy::Typed))
    );
    assert_eq!(on_key(&m, 0, key(KeyCode::Char('7'))), KeyOutcome::Ignored);
}

#[test]
fn q_s_esc_and_ctrl_c_skip() {
    let m = model(Some(0));
    let skip = KeyOutcome::Act(Action::Skip);
    assert_eq!(on_key(&m, 0, key(KeyCode::Char('q'))), skip);
    assert_eq!(on_key(&m, 0, key(KeyCode::Char('s'))), skip);
    assert_eq!(on_key(&m, 0, key(KeyCode::Esc)), skip);
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(on_key(&m, 0, ctrl_c), skip);
}

#[test]
fn any_other_key_is_ignored() {
    let m = model(Some(0));
    for c in ['x', 'm', 'r', 'c'] {
        assert_eq!(
            on_key(&m, 0, key(KeyCode::Char(c))),
            KeyOutcome::Ignored,
            "{c}"
        );
    }
}

#[test]
fn a_whole_grade_is_drawn_while_only_a_long_name_is_cut() {
    let mut m = model(Some(0));
    m.rows[0].name = "A".repeat(300);
    m.rows[1].grade = "size unchecked".to_owned();
    m.rows[2].grade = "below 720p".to_owned();
    let ls = lines(&draw(&m, 0, 80));
    assert!(ls.iter().any(|l| l.contains("size unchecked")), "{ls:?}");
    assert!(ls.iter().any(|l| l.contains("below 720p")), "{ls:?}");
    assert!(
        ls.iter().any(|l| l.contains("AAAA") && l.contains('…')),
        "{ls:?}"
    );
}
