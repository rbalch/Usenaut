//! Acceptance tests for TP-01: the shortlist screen, on ratatui's `TestBackend`, and its keys.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Modifier;
use usenaut_cli::tui::shortlist::{KeyOutcome, ViewState, on_key, render, start};
use usenaut_cli::tui::{RowView, ShortlistModel};
use usenaut_core::get::Action;
use usenaut_core::history::PickedBy;

const HELP: &str = "j/k move · Enter pick · 1-9 pick · x explain · m more · t steps · q quit";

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
        reason: None,
        suspicious: None,
        found_by: None,
        breakdown: Vec::new(),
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
        steps: Vec::new(),
        status: None,
    }
}

fn draw(model: &ShortlistModel, state: &ViewState, width: u16) -> Terminal<TestBackend> {
    let mut terminal = match Terminal::new(TestBackend::new(width, 20)) {
        Ok(t) => t,
        Err(e) => panic!("no terminal: {e}"),
    };
    if let Err(e) = terminal.draw(|f| render(f, model, state)) {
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

fn at(selected: usize) -> ViewState {
    ViewState {
        selected,
        ..ViewState::default()
    }
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn the_screen_shows_the_header_all_rows_a_marked_first_row_and_the_key_help() {
    let m = model(Some(0));
    let t = draw(&m, &start(&m), 140);
    let ls = lines(&t);
    let all = ls.join("\n");
    assert!(all.contains("BANNER-LINE"), "{all}");
    assert!(all.contains("Kebab"), "{all}");
    assert!(all.contains("ildragonero2"), "{all}");
    assert!(all.contains("Part two.avi"), "{all}");
    assert!(all.contains("meets your 1080p bar: 2 of 3"), "{all}");
    assert!(all.contains(HELP), "{all}");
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
    assert_eq!(start(&m).selected, 0);
    let ls = lines(&draw(&m, &start(&m), 140));
    let first = ls.iter().find(|l| l.contains("Kebab")).map(String::as_str);
    assert!(first.is_some_and(|l| l.starts_with('▶')), "{first:?}");
}

#[test]
fn the_cursor_starts_on_the_preselected_row() {
    let mut m = model(Some(2));
    assert_eq!(start(&m).selected, 2);
    m.preselected = None;
    assert_eq!(start(&m).selected, 0);
}

#[test]
fn a_300_character_name_is_cut_with_an_ellipsis_at_80_columns_and_never_wraps() {
    let mut m = model(Some(0));
    m.rows[0].name = "A".repeat(300);
    let ls = lines(&draw(&m, &at(0), 80));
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
    let t = draw(&m, &at(0), 140);
    let all = lines(&t).join("\n");
    assert!(all.contains("Dune?[31m.mkv"), "{all}");
    assert!(all.contains("bad?[2Jbanner"), "{all}");
    assert!(!all.contains('\x1b'));
}

#[test]
fn j_moves_down_and_stops_at_the_last_row() {
    let m = model(Some(0));
    let j = || key(KeyCode::Char('j'));
    assert_eq!(on_key(&m, &at(0), j()), KeyOutcome::Move(1));
    assert_eq!(on_key(&m, &at(1), j()), KeyOutcome::Move(2));
    assert_eq!(on_key(&m, &at(2), j()), KeyOutcome::Move(2));
    assert_eq!(on_key(&m, &at(0), key(KeyCode::Down)), KeyOutcome::Move(1));
}

#[test]
fn k_moves_up_and_stops_at_the_first_row() {
    let m = model(Some(0));
    assert_eq!(
        on_key(&m, &at(0), key(KeyCode::Char('k'))),
        KeyOutcome::Move(0)
    );
    assert_eq!(
        on_key(&m, &at(2), key(KeyCode::Char('k'))),
        KeyOutcome::Move(1)
    );
    assert_eq!(on_key(&m, &at(1), key(KeyCode::Up)), KeyOutcome::Move(0));
}

#[test]
fn enter_picks_the_selected_row_and_says_whether_it_was_the_preselected_one() {
    let m = model(Some(0));
    assert_eq!(
        on_key(&m, &at(0), key(KeyCode::Enter)),
        KeyOutcome::Act(Action::PickVia(0, PickedBy::EnterOnPreselected))
    );
    assert_eq!(
        on_key(&m, &at(1), key(KeyCode::Enter)),
        KeyOutcome::Act(Action::PickVia(1, PickedBy::Typed))
    );
}

#[test]
fn a_digit_picks_that_row_when_it_exists_and_is_ignored_otherwise() {
    let m = model(Some(0));
    assert_eq!(
        on_key(&m, &at(0), key(KeyCode::Char('3'))),
        KeyOutcome::Act(Action::PickVia(2, PickedBy::Typed))
    );
    assert_eq!(
        on_key(&m, &at(0), key(KeyCode::Char('7'))),
        KeyOutcome::Ignored
    );
}

#[test]
fn q_s_esc_and_ctrl_c_skip() {
    let m = model(Some(0));
    let skip = KeyOutcome::Act(Action::Skip);
    assert_eq!(on_key(&m, &at(0), key(KeyCode::Char('q'))), skip);
    assert_eq!(on_key(&m, &at(0), key(KeyCode::Char('s'))), skip);
    assert_eq!(on_key(&m, &at(0), key(KeyCode::Esc)), skip);
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(on_key(&m, &at(0), ctrl_c), skip);
}

#[test]
fn any_other_key_is_ignored() {
    let m = model(Some(0));
    for c in ['r', 'c', 'z'] {
        assert_eq!(
            on_key(&m, &at(0), key(KeyCode::Char(c))),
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
    let ls = lines(&draw(&m, &at(0), 80));
    assert!(ls.iter().any(|l| l.contains("size unchecked")), "{ls:?}");
    assert!(ls.iter().any(|l| l.contains("below 720p")), "{ls:?}");
    assert!(
        ls.iter().any(|l| l.contains("AAAA") && l.contains('…')),
        "{ls:?}"
    );
}

// ---- TP-04: the detail pane, explain, more and steps ----

fn text_of(m: &ShortlistModel, state: &ViewState) -> String {
    lines(&draw(m, state, 140)).join("\n")
}

fn flagged() -> ShortlistModel {
    let mut m = model(Some(0));
    m.rows[0].reason = Some("canned: 1080p x264".to_owned());
    m.rows[1].reason = Some("canned: 2160p WEB-DL beats 1080p".to_owned());
    m.rows[1].suspicious = Some("canned: DV-only release".to_owned());
    m.rows[1].found_by = Some("found by an LLM phrase".to_owned());
    m
}

#[test]
fn the_pane_shows_the_reason_the_flag_and_how_the_row_was_found() {
    let all = text_of(&flagged(), &at(1));
    assert!(all.contains("1080p"), "{all}");
    assert!(
        all.contains("LLM: canned: 2160p WEB-DL beats 1080p"),
        "{all}"
    );
    assert!(
        all.contains("⚠ suspicious: canned: DV-only release"),
        "{all}"
    );
    assert!(all.contains("found by an LLM phrase"), "{all}");
}

#[test]
fn the_flag_is_drawn_in_a_warning_style() {
    let m = flagged();
    let t = draw(&m, &at(1), 140);
    let ls = lines(&t);
    let y = ls
        .iter()
        .position(|l| l.contains("⚠ suspicious"))
        .unwrap_or(0);
    let x = ls[y].find('⚠').unwrap_or(0);
    let cell = &t.backend().buffer()[(ls[y][..x].chars().count() as u16, y as u16)];
    assert_ne!(cell.fg, ratatui::style::Color::Reset, "{cell:?}");
}

#[test]
fn a_row_with_neither_reason_nor_flag_shows_only_its_grade() {
    let mut m = flagged();
    m.rows[2].grade = "GRADE-THREE".to_owned();
    let all = text_of(&m, &at(2));
    assert_eq!(
        all.matches("GRADE-THREE").count(),
        2,
        "table and pane: {all}"
    );
    assert!(!all.contains("LLM:"), "{all}");
    assert!(!all.contains("suspicious"), "{all}");
    assert!(!all.contains("found by"), "{all}");
}

#[test]
fn x_asks_the_core_to_explain_the_selected_row() {
    let m = model(Some(0));
    assert_eq!(
        on_key(&m, &at(1), key(KeyCode::Char('x'))),
        KeyOutcome::Act(Action::Explain(1))
    );
}

fn explained() -> ShortlistModel {
    let mut m = model(Some(0));
    m.rows[0].breakdown = vec![
        "  +40 resolution 2160p".to_owned(),
        "  +11 codec".to_owned(),
        "  = 51 total".to_owned(),
        "  nearest dropped:".to_owned(),
        "    Dune.Part.Two.720p.mkv".to_owned(),
    ];
    m
}

fn explaining(selected: usize) -> ViewState {
    ViewState {
        selected,
        explaining: true,
        ..ViewState::default()
    }
}

#[test]
fn an_explained_row_shows_its_breakdown_in_the_pane() {
    let all = text_of(&explained(), &explaining(0));
    assert!(all.contains("= 51 total"), "{all}");
    assert!(all.contains("nearest dropped:"), "{all}");
    let off = text_of(&explained(), &at(0));
    assert!(!off.contains("= 51 total"), "{off}");
}

#[test]
fn esc_hides_the_breakdown_first_and_only_then_skips() {
    let m = explained();
    let KeyOutcome::View(v) = on_key(&m, &explaining(0), key(KeyCode::Esc)) else {
        panic!("Esc while explaining must give a view");
    };
    assert!(!v.explaining);
    assert_eq!(v.selected, 0);
    assert_eq!(
        on_key(&m, &v, key(KeyCode::Esc)),
        KeyOutcome::Act(Action::Skip)
    );
}

#[test]
fn x_again_hides_the_breakdown() {
    let m = explained();
    let KeyOutcome::View(v) = on_key(&m, &explaining(0), key(KeyCode::Char('x'))) else {
        panic!("x while explaining must give a view");
    };
    assert!(!v.explaining);
}

#[test]
fn moving_while_explaining_clears_it_on_the_next_row() {
    let m = explained();
    let KeyOutcome::View(v) = on_key(&m, &explaining(0), key(KeyCode::Char('j'))) else {
        panic!("j while explaining must give a view");
    };
    assert!(!v.explaining);
    assert_eq!(v.selected, 1);
}

#[test]
fn a_long_breakdown_scrolls_with_pgdn_and_pgup() {
    let mut m = explained();
    m.rows[0].breakdown = (0..40).map(|n| format!("  line number {n}")).collect();
    let KeyOutcome::View(down) = on_key(&m, &explaining(0), key(KeyCode::PageDown)) else {
        panic!("PgDn must give a view");
    };
    assert!(down.scroll > 0, "{down:?}");
    assert!(down.explaining);
    let shown = text_of(&m, &down);
    assert!(!shown.contains("line number 0\n"), "{shown}");
    // Over-scrolling stops where the pane stops: 40 lines in a 14-line pane.
    let mut far = down.clone();
    for _ in 0..20 {
        let KeyOutcome::View(next) = on_key(&m, &far, key(KeyCode::PageDown)) else {
            panic!("PgDn must give a view");
        };
        far = next;
    }
    assert_eq!(far.scroll, 26, "{far:?}");
    let KeyOutcome::View(back) = on_key(&m, &far, key(KeyCode::PageUp)) else {
        panic!("PgUp must give a view");
    };
    assert_eq!(back.scroll, 21, "the first PgUp moves the pane: {back:?}");
    assert!(text_of(&m, &far).contains("line number 39"));
    assert!(!text_of(&m, &back).contains("line number 39"));
    let KeyOutcome::View(up) = on_key(&m, &down, key(KeyCode::PageUp)) else {
        panic!("PgUp must give a view");
    };
    assert_eq!(up.scroll, 0);
    let KeyOutcome::View(still) = on_key(&m, &up, key(KeyCode::PageUp)) else {
        panic!("PgUp at the top must give a view");
    };
    assert_eq!(still.scroll, 0);
}

#[test]
fn m_asks_the_core_for_the_next_page() {
    let m = model(Some(0));
    assert_eq!(
        on_key(&m, &at(0), key(KeyCode::Char('m'))),
        KeyOutcome::Act(Action::More)
    );
}

#[test]
fn a_status_is_drawn() {
    let mut m = model(Some(0));
    m.status = Some("no more candidates".to_owned());
    assert!(text_of(&m, &at(0)).contains("no more candidates"));
}

#[test]
fn t_toggles_the_steps_panel_which_lists_the_steps() {
    let mut m = model(Some(0));
    m.steps = vec![
        "step 1: STEP-ONE-LINE".to_owned(),
        "step 2: STEP-TWO-LINE".to_owned(),
    ];
    assert!(!text_of(&m, &at(0)).contains("STEP-ONE-LINE"));
    let KeyOutcome::View(open) = on_key(&m, &at(0), key(KeyCode::Char('t'))) else {
        panic!("t must give a view");
    };
    assert!(open.steps_open);
    let all = text_of(&m, &open);
    assert!(
        all.contains("STEP-ONE-LINE") && all.contains("STEP-TWO-LINE"),
        "{all}"
    );
    let KeyOutcome::View(shut) = on_key(&m, &open, key(KeyCode::Char('t'))) else {
        panic!("t again must give a view");
    };
    assert!(!shut.steps_open);
}

#[test]
fn esc_with_the_steps_panel_open_closes_it_and_does_not_skip() {
    let m = model(Some(0));
    let open = ViewState {
        steps_open: true,
        ..ViewState::default()
    };
    let KeyOutcome::View(v) = on_key(&m, &open, key(KeyCode::Esc)) else {
        panic!("Esc with steps open must give a view");
    };
    assert!(!v.steps_open);
    assert_eq!(
        on_key(&m, &open, key(KeyCode::Char('q'))),
        KeyOutcome::Act(Action::Skip)
    );
    assert_eq!(
        on_key(&m, &open, key(KeyCode::Char('s'))),
        KeyOutcome::Act(Action::Skip)
    );
}

#[test]
fn an_escape_in_a_suspicious_reason_never_reaches_the_buffer() {
    let mut m = flagged();
    m.rows[1].suspicious = Some("bad \x1b]8;;http://evil\x07 link".to_owned());
    m.rows[1].reason = Some("r\x1b[2Jeason".to_owned());
    m.steps = vec!["step\x1b[31m".to_owned()];
    m.rows[0].breakdown = vec!["brk\x1b[31m".to_owned()];
    let t = draw(&m, &at(1), 140);
    let all = lines(&t).join("\n");
    assert!(all.contains("suspicious: bad ?]8;;"), "{all}");
    assert!(!all.contains('\x1b') && !all.contains('\x07'), "{all:?}");
    let steps = ViewState {
        steps_open: true,
        selected: 1,
        ..ViewState::default()
    };
    assert!(!text_of(&m, &steps).contains('\x1b'));
    assert!(!text_of(&m, &explaining(0)).contains('\x1b'));
}

#[test]
fn a_bidi_override_in_a_reason_or_a_flag_is_drawn_as_a_question_mark() {
    let mut m = flagged();
    m.rows[1].reason = Some("re\u{202e}ason\u{200b}".to_owned());
    m.rows[1].suspicious = Some("fl\u{202e}ag".to_owned());
    let all = text_of(&m, &at(1));
    assert!(all.contains("LLM: re?ason?"), "{all}");
    assert!(all.contains("suspicious: fl?ag"), "{all}");
    assert!(!all.contains(['\u{202e}', '\u{200b}']), "{all:?}");
}

#[test]
fn a_steps_panel_longer_than_its_room_ends_with_a_count_of_the_rest() {
    let mut m = model(Some(0));
    m.steps = (1..=8).map(|n| format!("STEP-{n}-LINE")).collect();
    let open = ViewState {
        steps_open: true,
        ..ViewState::default()
    };
    let all = text_of(&m, &open);
    assert!(
        all.contains("STEP-1-LINE") && all.contains("STEP-5-LINE"),
        "{all}"
    );
    assert!(!all.contains("STEP-6-LINE"), "{all}");
    assert!(all.contains("… 3 more"), "{all}");
    m.steps.truncate(6);
    let all = text_of(&m, &open);
    assert!(all.contains("STEP-6-LINE") && !all.contains("… "), "{all}");
}

fn draw_at(m: &ShortlistModel, state: &ViewState, height: u16) -> String {
    let mut terminal = match Terminal::new(TestBackend::new(140, height)) {
        Ok(t) => t,
        Err(e) => panic!("no terminal: {e}"),
    };
    if let Err(e) = terminal.draw(|f| render(f, m, state)) {
        panic!("draw failed: {e}");
    }
    lines(&terminal).join("\n")
}

fn dropped_rows() -> ShortlistModel {
    let mut m = explained();
    m.rows[0].breakdown = (0..13).map(|n| format!("  part {n}")).collect();
    m.rows[0].breakdown.push("  nearest dropped:".to_owned());
    m.rows[0]
        .breakdown
        .push("    LAST-DROPPED-ROW.mkv".to_owned());
    m
}

#[test]
fn in_a_short_terminal_the_cursor_row_stays_and_the_pane_scrolls_to_its_last_line() {
    let m = dropped_rows();
    // `j x` on a 16-row screen: the cursor is on row 2, the pane is explaining.
    let mut state = ViewState {
        selected: 1,
        explaining: true,
        ..ViewState::default()
    };
    let screen = draw_at(&m, &state, 16);
    assert!(
        screen
            .lines()
            .any(|l| l.starts_with('▶') && l.contains("ildragonero2")),
        "the cursor row is on screen: {screen}"
    );
    let mut m2 = m.clone();
    m2.rows[1].breakdown = m.rows[0].breakdown.clone();
    state.pane = usenaut_cli::tui::shortlist::pane_height(&m2, &state, 16);
    assert!(state.pane < 14, "the pane gave way: {}", state.pane);
    assert!(!draw_at(&m2, &state, 16).contains("LAST-DROPPED-ROW"));
    for _ in 0..3 {
        let KeyOutcome::View(next) = on_key(&m2, &state, key(KeyCode::PageDown)) else {
            panic!("PgDn must give a view");
        };
        state = next;
    }
    let screen = draw_at(&m2, &state, 16);
    assert!(screen.contains("LAST-DROPPED-ROW"), "{state:?}\n{screen}");
    let KeyOutcome::View(back) = on_key(&m2, &state, key(KeyCode::PageUp)) else {
        panic!("PgUp must give a view");
    };
    assert!(back.scroll < state.scroll, "{back:?} {state:?}");
    assert!(!draw_at(&m2, &back, 16).contains("LAST-DROPPED-ROW"));
}
