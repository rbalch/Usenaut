//! Acceptance tests for TP-01: the shortlist screen, on ratatui's `TestBackend`, and its keys.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Modifier;
use usenaut_cli::tui::dialog::{Answer, answer_for, on_confirm_key, render_confirm};
use usenaut_cli::tui::input::{InputOutcome, LineInput, on_input_key};
use usenaut_cli::tui::shortlist::{KeyOutcome, ViewState, on_key, render, start};
use usenaut_cli::tui::{RowView, ShortlistModel};
use usenaut_core::get::Action;
use usenaut_core::history::PickedBy;

const HELP: &str =
    "j/k move · Enter pick · 1-9 pick · x explain · m more · t steps · r refine · q quit";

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
    for c in ['w', 'c', 'z'] {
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

fn typed(input: &LineInput, code: KeyCode) -> LineInput {
    match on_input_key(input, key(code)) {
        InputOutcome::Editing(next) => next,
        other => panic!("expected Editing after {code:?}, got {other:?}"),
    }
}

fn type_all(text: &str) -> LineInput {
    text.chars().fold(LineInput::default(), |input, c| {
        typed(&input, KeyCode::Char(c))
    })
}

fn open_refine(text: &str) -> ViewState {
    ViewState {
        refine: Some(type_all(text)),
        ..ViewState::default()
    }
}

#[test]
fn r_opens_an_empty_refine_input() {
    let m = model(Some(0));
    let KeyOutcome::View(v) = on_key(&m, &start(&m), key(KeyCode::Char('r'))) else {
        panic!("r must give a view");
    };
    assert_eq!(v.refine, Some(LineInput::default()));
    let all = lines(&draw(&m, &v, 140)).join("\n");
    assert!(all.contains("refine: "), "{all}");
}

#[test]
fn typing_no_4k_then_enter_submits_and_the_shortlist_maps_it_to_a_refine() {
    let input = type_all("no 4k");
    assert_eq!(input.text, "no 4k");
    assert_eq!(
        on_input_key(&input, key(KeyCode::Enter)),
        InputOutcome::Submit("no 4k".to_owned())
    );
    let m = model(Some(0));
    let state = ViewState {
        refine: Some(input),
        ..ViewState::default()
    };
    assert_eq!(
        on_key(&m, &state, key(KeyCode::Enter)),
        KeyOutcome::Act(Action::Refine("no 4k".to_owned()))
    );
}

#[test]
fn backspace_removes_the_character_before_the_cursor() {
    let input = type_all("abc");
    let next = typed(&input, KeyCode::Backspace);
    assert_eq!(next.text, "ab");
    assert_eq!(next.cursor, 2);
    let empty = typed(&LineInput::default(), KeyCode::Backspace);
    assert_eq!(empty, LineInput::default());
}

#[test]
fn esc_cancels_the_input_and_the_view_closes_it_without_an_action() {
    let input = type_all("x");
    assert_eq!(
        on_input_key(&input, key(KeyCode::Esc)),
        InputOutcome::Cancel
    );
    let m = model(Some(0));
    let state = ViewState {
        refine: Some(input),
        ..ViewState::default()
    };
    let KeyOutcome::View(v) = on_key(&m, &state, key(KeyCode::Esc)) else {
        panic!("Esc must give a view, not an action");
    };
    assert_eq!(v.refine, None);
}

#[test]
fn while_the_input_is_open_q_3_j_and_k_type_and_do_nothing_else() {
    let m = model(Some(0));
    let mut state = ViewState {
        refine: Some(LineInput::default()),
        ..ViewState::default()
    };
    for c in ['q', '3', 'j', 'k', 's', 'm', 'x', 't'] {
        let KeyOutcome::View(next) = on_key(&m, &state, key(KeyCode::Char(c))) else {
            panic!("{c} must only type");
        };
        state = next;
    }
    assert_eq!(
        state.refine.as_ref().map(|i| i.text.as_str()),
        Some("q3jksmxt")
    );
    assert_eq!(state.selected, 0);
}

#[test]
fn ctrl_c_still_skips_with_the_input_open() {
    let m = model(Some(0));
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(
        on_key(&m, &open_refine("no"), ctrl_c),
        KeyOutcome::Act(Action::Skip)
    );
}

#[test]
fn enter_on_empty_or_whitespace_only_text_stays_editing() {
    for text in ["", "   "] {
        let input = type_all(text);
        assert_eq!(
            on_input_key(&input, key(KeyCode::Enter)),
            InputOutcome::Editing(input.clone()),
            "{text:?}"
        );
    }
}

#[test]
fn a_character_typed_after_left_goes_at_the_cursor() {
    let input = type_all("ac");
    let left = typed(&input, KeyCode::Left);
    assert_eq!(left.cursor, 1);
    let next = typed(&left, KeyCode::Char('b'));
    assert_eq!(next.text, "abc");
    assert_eq!(next.cursor, 2);
    let right = typed(&next, KeyCode::Right);
    assert_eq!(right.cursor, 3);
    assert_eq!(typed(&right, KeyCode::Right).cursor, 3);
    assert_eq!(typed(&LineInput::default(), KeyCode::Left).cursor, 0);
}

#[test]
fn the_cursor_counts_chars_not_bytes() {
    let input = type_all("é");
    assert_eq!(input.cursor, 1);
    let gone = typed(&input, KeyCode::Backspace);
    assert_eq!(gone.text, "");
    assert_eq!(gone.cursor, 0);
    let mid = typed(&typed(&type_all("éa"), KeyCode::Left), KeyCode::Char('ö'));
    assert_eq!(mid.text, "éöa");
}

#[test]
fn the_open_input_shows_its_text_and_the_table_keeps_header_and_cursor_row_at_16_rows() {
    let m = model(Some(0));
    let state = ViewState {
        selected: 1,
        ..open_refine("no 4k")
    };
    let screen = draw_at(&m, &state, 16);
    assert!(screen.contains("refine: no 4k"), "{screen}");
    assert!(screen.contains("Score"), "the header: {screen}");
    assert!(
        screen
            .lines()
            .any(|l| l.starts_with('▶') && l.contains("ildragonero2")),
        "the cursor row: {screen}"
    );
}

#[test]
fn the_input_row_is_counted_in_the_pane_height() {
    let m = model(Some(0));
    let closed = usenaut_cli::tui::shortlist::pane_height(&m, &at(0), 8);
    let open = usenaut_cli::tui::shortlist::pane_height(&m, &open_refine("x"), 8);
    assert_eq!(open + 1, closed, "open {open} closed {closed}");
}

#[test]
fn the_dialog_draws_the_earlier_line_with_the_question_under_it() {
    let earlier = "already downloaded on 2026-12-13: /tmp/x/Dune.mkv (ildragonero2.mkv)";
    let mut terminal = match Terminal::new(TestBackend::new(100, 20)) {
        Ok(t) => t,
        Err(e) => panic!("no terminal: {e}"),
    };
    if let Err(e) = terminal.draw(|f| render_confirm(f, &[earlier.to_owned()])) {
        panic!("draw failed: {e}");
    }
    let ls = lines(&terminal);
    let at = ls.iter().position(|l| l.contains(earlier));
    let ask = ls.iter().position(|l| l.contains("Fetch it again? [y/N]"));
    assert!(at.is_some() && ask.is_some(), "{}", ls.join("\n"));
    assert!(ask > at, "the question is under the line");
}

#[test]
fn only_y_says_yes_to_the_dialog() {
    assert_eq!(on_confirm_key(key(KeyCode::Char('y'))), Answer::Yes);
    assert_eq!(on_confirm_key(key(KeyCode::Char('Y'))), Answer::Yes);
    for code in [
        KeyCode::Char('n'),
        KeyCode::Esc,
        KeyCode::Char('q'),
        KeyCode::Enter,
        KeyCode::Char(' '),
        KeyCode::Char('1'),
        KeyCode::Tab,
    ] {
        assert_eq!(on_confirm_key(key(code)), Answer::No, "{code:?}");
    }
}

#[test]
fn a_line_wider_than_the_screen_wraps_and_the_question_still_shows() {
    let long = format!("already downloaded on 2026-12-13: /tmp/{}", "d".repeat(150));
    let mut terminal = match Terminal::new(TestBackend::new(60, 20)) {
        Ok(t) => t,
        Err(e) => panic!("no terminal: {e}"),
    };
    if let Err(e) = terminal.draw(|f| render_confirm(f, &[long])) {
        panic!("draw failed: {e}");
    }
    let all = lines(&terminal).join("\n");
    assert!(all.contains("Fetch it again? [y/N]"), "{all}");
}

fn draw_dialog(lines: &[String], width: u16, height: u16) -> String {
    let mut terminal = match Terminal::new(TestBackend::new(width, height)) {
        Ok(t) => t,
        Err(e) => panic!("no terminal: {e}"),
    };
    if let Err(e) = terminal.draw(|f| render_confirm(f, lines)) {
        panic!("draw failed: {e}");
    }
    lines_of(&terminal)
}

fn lines_of(t: &Terminal<TestBackend>) -> String {
    lines(t).join("\n")
}

#[test]
fn a_path_with_spaces_never_cuts_the_question_at_any_width_or_a_short_height() {
    let earlier = "already downloaded on 2026-12-13: ~/Downloads/movies/Dune Part Two (2024)/Dune Part Two (2024).mkv (Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-ildragonero2.mkv)".to_owned();
    for width in 30..=200 {
        for height in [3, 4, 6, 24] {
            let all = draw_dialog(std::slice::from_ref(&earlier), width, height);
            assert!(
                all.contains("Fetch it again? [y/N]"),
                "{width}x{height}:\n{all}"
            );
        }
    }
}

#[test]
fn a_line_too_long_for_the_rows_left_ends_in_an_ellipsis() {
    let earlier = format!("already downloaded: {}", "word ".repeat(60));
    let all = draw_dialog(&[earlier], 40, 6);
    assert!(all.contains('…'), "{all}");
    assert!(all.contains("Fetch it again? [y/N]"), "{all}");
}

#[test]
fn ctrl_y_and_alt_y_do_not_say_yes() {
    for m in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
        assert_eq!(
            on_confirm_key(KeyEvent::new(KeyCode::Char('y'), m)),
            Answer::No
        );
    }
    let shifted = KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT);
    assert_eq!(on_confirm_key(shifted), Answer::Yes);
}

#[test]
fn only_a_key_press_answers_the_dialog() {
    use ratatui::crossterm::event::{Event, KeyEventKind};
    let press = Event::Key(key(KeyCode::Char('y')));
    assert_eq!(answer_for(&press), Some(Answer::Yes));
    let no = Event::Key(key(KeyCode::Enter));
    assert_eq!(answer_for(&no), Some(Answer::No));
    let mut release = key(KeyCode::Char('y'));
    release.kind = KeyEventKind::Release;
    assert_eq!(answer_for(&Event::Key(release)), None);
    assert_eq!(answer_for(&Event::Resize(80, 24)), None);
}

#[test]
fn control_and_bidi_characters_in_the_dialog_and_the_refine_text_are_drawn_as_question_marks() {
    let all = draw_dialog(&["a\x1b[2Jb\u{202e}c".to_owned()], 80, 10);
    assert!(all.contains("a?[2Jb?c"), "{all}");
    assert!(!all.contains(['\x1b', '\u{202e}']), "{all:?}");
    let state = ViewState {
        refine: Some(type_all("x\u{202e}y")),
        ..ViewState::default()
    };
    let screen = draw_at(&model(Some(0)), &state, 20);
    assert!(screen.contains("refine: x?y"), "{screen}");
    assert!(!screen.contains('\u{202e}'), "{screen:?}");
}

fn rows_of_box(all: &str) -> Vec<String> {
    all.lines()
        .filter(|l| l.trim_start().starts_with('│'))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_wide_character_title_keeps_the_question_and_loses_no_character_to_the_border() {
    let earlier = "already downloaded on 2026-12-13: ~/Downloads/movies/デューン 砂の惑星 PART TWO (2024)/デューン 砂の惑星 PART TWO (2024).mkv".to_owned();
    let squeezed = |text: &str| {
        text.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
    };
    for width in 30..=200u16 {
        for height in [4, 6, 24] {
            let all = draw_dialog(std::slice::from_ref(&earlier), width, height);
            assert!(
                all.contains("Fetch it again? [y/N]"),
                "{width}x{height}:\n{all}"
            );
        }
        // Tall enough to need no cut: every character is on screen, none clipped at the border
        // (a wide character that overflowed its row would be missing here).
        let all = draw_dialog(std::slice::from_ref(&earlier), width, 24);
        let shown: String = rows_of_box(&all)
            .iter()
            .map(|r| squeezed(&r.replace('│', "")))
            .collect();
        assert_eq!(
            shown,
            squeezed(&earlier) + &squeezed("Fetch it again? [y/N]"),
            "{width}:\n{all}"
        );
    }
    // A cut that must happen keeps the `…` on the last shown row.
    let all = draw_dialog(&[earlier], 40, 5);
    assert!(all.contains('…'), "{all}");
}

#[test]
fn a_path_breaks_between_its_parts_not_inside_one() {
    let earlier = "already downloaded on 2026-12-13: /tmp/Movies/Dune Part Two (2024)/Dune Part Two (2024).mkv".to_owned();
    let all = draw_dialog(&[earlier], 50, 12);
    let rows = rows_of_box(&all);
    assert!(rows.iter().any(|r| r.contains("Part Two (2024)/")), "{all}");
    let inner: Vec<String> = rows
        .iter()
        .map(|r| r.replace('│', "").trim().to_owned())
        .collect();
    assert!(inner[0].ends_with("/tmp/Movies/"), "{all}");
    assert!(inner[1].starts_with("Dune Part Two (2024)/"), "{all}");
}

mod season_screen {
    //! Acceptance tests for TP-08: the season-plan screen and its keys.

    use super::{key, lines};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use usenaut_cli::tui::season::{
        EpisodeView, PlanView, SEASON_PAGE, SeasonModel, SeasonOutcome, on_season_key,
        render_season, season_pane_height, season_scroll_limit,
    };

    fn ep(episode: u32, name: &str, from_primary: bool, already_have: bool) -> EpisodeView {
        EpisodeView {
            episode,
            name: name.to_owned(),
            from_primary,
            already_have,
        }
    }

    fn plan(
        number: usize,
        summary: &str,
        episodes: Vec<EpisodeView>,
        missing: Vec<u32>,
    ) -> PlanView {
        PlanView {
            number,
            summary: summary.to_owned(),
            episodes,
            missing,
        }
    }

    fn model() -> SeasonModel {
        SeasonModel {
            banners: vec!["SEASON-BANNER".to_owned()],
            plans: vec![
                plan(
                    1,
                    "22/22 from mmi DVD h264",
                    vec![
                        ep(1, "B5.s05e01.mkv", true, false),
                        ep(2, "B5.s05e02.mkv", true, false),
                        ep(3, "B5.s05e03.mkv", true, false),
                    ],
                    Vec::new(),
                ),
                plan(
                    2,
                    "18/22 from jbinup + 4 filled",
                    vec![
                        ep(1, "J.s05e01.mkv", true, false),
                        ep(2, "OTHER.s05e02.mkv", false, false),
                        ep(3, "J.s05e03.mkv", true, true),
                    ],
                    vec![7, 12],
                ),
                plan(
                    3,
                    "5/22 from unknown uploader hevc + 17 filled",
                    Vec::new(),
                    Vec::new(),
                ),
            ],
            explanation: None,
        }
    }

    fn draw(m: &SeasonModel, selected: usize, scroll: u16, w: u16, h: u16) -> Vec<String> {
        let mut terminal = match Terminal::new(TestBackend::new(w, h)) {
            Ok(t) => t,
            Err(e) => panic!("no terminal: {e}"),
        };
        if let Err(e) = terminal.draw(|f| render_season(f, m, selected, scroll)) {
            panic!("draw failed: {e}");
        }
        lines(&terminal)
    }

    fn press(m: &SeasonModel, selected: usize, scroll: u16, code: KeyCode) -> SeasonOutcome {
        on_season_key(m, selected, scroll, key(code))
    }

    /// Pane lines: those that begin with optional spaces and then `E<nn>`.
    fn pane(ls: &[String]) -> Vec<&String> {
        ls.iter()
            .filter(|l| {
                let t = l.trim_start();
                t.len() >= 3 && t.starts_with('E') && t[1..3].chars().all(|c| c.is_ascii_digit())
            })
            .collect()
    }

    #[test]
    fn three_plans_render_with_the_marker_on_plan_1_and_the_pane_lists_its_episodes() {
        let ls = draw(&model(), 0, 0, 100, 24);
        let all = ls.join("\n");
        assert!(all.contains("SEASON-BANNER"), "{all}");
        for s in [
            "22/22 from mmi DVD h264",
            "18/22 from jbinup + 4 filled",
            "5/22 from unknown uploader hevc + 17 filled",
        ] {
            assert!(all.contains(s), "{s}: {all}");
        }
        let marked: Vec<_> = ls.iter().filter(|l| l.contains('▶')).collect();
        assert_eq!(marked.len(), 1, "{all}");
        assert!(marked[0].contains("22/22 from mmi"), "{all}");
        let p = pane(&ls);
        assert_eq!(p.len(), 3, "{all}");
        assert!(
            p[0].contains("E01") && p[0].contains("B5.s05e01.mkv"),
            "{all}"
        );
        assert!(
            p[2].contains("E03") && p[2].contains("B5.s05e03.mkv"),
            "{all}"
        );
        assert!(
            !p.iter().any(|l| l.contains("filled") || l.contains("have")),
            "{all}"
        );
    }

    #[test]
    fn the_marker_follows_the_selected_plan() {
        let ls = draw(&model(), 1, 0, 100, 24);
        let marked: Vec<_> = ls.iter().filter(|l| l.contains('▶')).collect();
        assert_eq!(marked.len(), 1);
        assert!(marked[0].contains("18/22 from jbinup"), "{marked:?}");
    }

    #[test]
    fn a_filled_episode_shows_filled_and_an_already_have_one_shows_have() {
        let ls = draw(&model(), 1, 0, 100, 24);
        let p = pane(&ls);
        assert_eq!(p.len(), 3, "{ls:?}");
        assert!(
            !p[0].contains("filled") && !p[0].contains("have"),
            "{}",
            p[0]
        );
        assert!(
            p[1].contains("filled") && !p[1].contains("have"),
            "{}",
            p[1]
        );
        assert!(
            p[2].contains("have") && !p[2].contains("filled"),
            "{}",
            p[2]
        );
    }

    #[test]
    fn missing_episodes_render_as_a_last_line() {
        let ls = draw(&model(), 1, 0, 100, 24);
        let all = ls.join("\n");
        assert!(all.contains("missing: E07, E12"), "{all}");
        let at = |needle: &str| ls.iter().position(|l| l.contains(needle));
        assert!(at("missing: E07, E12") > at("E03"), "{all}");
        let none = draw(&model(), 0, 0, 100, 24).join("\n");
        assert!(!none.contains("missing:"), "{none}");
    }

    #[test]
    fn an_already_have_episode_with_no_planned_row_renders_in_episode_order() {
        let mut m = model();
        m.plans[0].episodes = vec![
            ep(4, "B5.s05e04.mkv", true, false),
            ep(5, "", true, true),
            ep(6, "B5.s05e06.mkv", true, false),
        ];
        let ls = draw(&m, 0, 0, 100, 24);
        let p = pane(&ls);
        assert_eq!(p.len(), 3, "{ls:?}");
        assert!(p[0].contains("E04"), "{}", p[0]);
        assert_eq!(p[1].trim_end(), "E05  (already have)", "{ls:?}");
        assert!(p[2].contains("E06"), "{}", p[2]);
    }

    #[test]
    fn an_explanation_replaces_the_episode_list_in_the_pane() {
        let mut m = model();
        m.explanation = Some(vec!["why-line-one".to_owned(), "why-line-two".to_owned()]);
        let ls = draw(&m, 0, 0, 100, 24);
        let all = ls.join("\n");
        assert!(
            all.contains("why-line-one") && all.contains("why-line-two"),
            "{all}"
        );
        assert!(pane(&ls).is_empty(), "{all}");
        assert!(!all.contains("B5.s05e01.mkv"), "{all}");
        assert!(all.contains("22/22 from mmi"), "the table stays: {all}");
    }

    #[test]
    fn the_pane_scrolls_by_lines_and_clamps_at_the_end() {
        let mut m = model();
        m.plans[0].episodes = (1..=22).map(|n| ep(n, "f.mkv", true, false)).collect();
        let ls = draw(&m, 0, 0, 100, 16);
        assert!(pane(&ls).iter().any(|l| l.contains("E01")));
        let ls = draw(&m, 0, 10, 100, 16);
        assert!(!pane(&ls).iter().any(|l| l.contains("E01")), "{ls:?}");
        let ls = draw(&m, 0, 500, 100, 16);
        assert!(pane(&ls).iter().any(|l| l.contains("E22")), "{ls:?}");
    }

    #[test]
    fn the_table_and_the_pane_both_fit_at_80_by_24() {
        let mut m = model();
        m.plans[0].episodes = (1..=22)
            .map(|n| ep(n, "Babylon.5.S05E01.DVDRip.x264-MMI.mkv", true, false))
            .collect();
        let ls = draw(&m, 0, 0, 80, 24);
        let all = ls.join("\n");
        for s in ["22/22 from mmi", "18/22 from jbinup", "5/22 from unknown"] {
            assert!(all.contains(s), "{s}: {all}");
        }
        assert!(pane(&ls).len() >= 3, "{all}");
        assert!(all.contains("E01"), "{all}");
    }

    #[test]
    fn untrusted_text_never_reaches_the_screen_raw() {
        let mut m = model();
        m.banners = vec!["ban\u{1b}[31mner".to_owned()];
        m.plans[0].summary = "sum\u{1b}[2Jmary".to_owned();
        m.plans[0].episodes[0].name = "na\u{1b}[0mme\u{202e}.mkv".to_owned();
        m.explanation = None;
        let all = draw(&m, 0, 0, 100, 24).join("\n");
        assert!(
            !all.contains('\u{1b}') && !all.contains('\u{202e}'),
            "{all}"
        );
        m.explanation = Some(vec!["ex\u{1b}[1mplain".to_owned()]);
        let all = draw(&m, 0, 0, 100, 24).join("\n");
        assert!(!all.contains('\u{1b}'), "{all}");
    }

    #[test]
    fn j_moves_enter_and_digits_pick_and_the_move_clamps() {
        let m = model();
        assert_eq!(press(&m, 0, 0, KeyCode::Char('j')), SeasonOutcome::Move(1));
        assert_eq!(press(&m, 0, 0, KeyCode::Down), SeasonOutcome::Move(1));
        assert_eq!(press(&m, 1, 0, KeyCode::Enter), SeasonOutcome::Pick(1));
        assert_eq!(press(&m, 0, 0, KeyCode::Char('3')), SeasonOutcome::Pick(2));
        assert_eq!(press(&m, 2, 0, KeyCode::Char('j')), SeasonOutcome::Move(2));
        assert_eq!(press(&m, 0, 0, KeyCode::Char('k')), SeasonOutcome::Move(0));
        assert_eq!(press(&m, 2, 0, KeyCode::Up), SeasonOutcome::Move(1));
        assert_eq!(
            press(&m, 1, 0, KeyCode::Char('x')),
            SeasonOutcome::Explain(1)
        );
    }

    #[test]
    fn q_s_esc_and_ctrl_c_skip_and_an_out_of_range_digit_is_ignored() {
        let m = model();
        for code in [KeyCode::Char('q'), KeyCode::Char('s'), KeyCode::Esc] {
            assert_eq!(press(&m, 0, 0, code), SeasonOutcome::Skip, "{code:?}");
        }
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(on_season_key(&m, 0, 0, ctrl_c), SeasonOutcome::Skip);
        assert_eq!(press(&m, 0, 0, KeyCode::Char('c')), SeasonOutcome::Ignored);
        assert_eq!(press(&m, 0, 0, KeyCode::Char('9')), SeasonOutcome::Ignored);
        assert_eq!(press(&m, 0, 0, KeyCode::Char('0')), SeasonOutcome::Ignored);
        assert_eq!(press(&m, 0, 0, KeyCode::Char('z')), SeasonOutcome::Ignored);
    }

    #[test]
    fn page_keys_scroll_by_the_page_and_page_up_saturates_at_zero() {
        let m = model();
        assert_eq!(SEASON_PAGE, 10);
        assert_eq!(
            press(&m, 0, 5, KeyCode::PageDown),
            SeasonOutcome::Scroll(15)
        );
        assert_eq!(press(&m, 0, 5, KeyCode::PageUp), SeasonOutcome::Scroll(0));
        assert_eq!(press(&m, 0, 25, KeyCode::PageUp), SeasonOutcome::Scroll(15));
        assert_eq!(
            press(&m, 0, u16::MAX - 3, KeyCode::PageDown),
            SeasonOutcome::Scroll(u16::MAX)
        );
    }

    #[test]
    fn a_digit_past_the_last_plan_is_ignored() {
        let m = model();
        assert_eq!(press(&m, 0, 0, KeyCode::Char('4')), SeasonOutcome::Ignored);
    }

    fn many(plans: usize, episodes: u32) -> SeasonModel {
        let mut m = model();
        m.plans = (1..=plans)
            .map(|n| {
                plan(
                    n,
                    &format!("plan {n} summary"),
                    (1..=episodes)
                        .map(|e| ep(e, "f.mkv", true, false))
                        .collect(),
                    Vec::new(),
                )
            })
            .collect();
        m
    }

    fn first_episode(ls: &[String]) -> Option<String> {
        pane(ls).first().map(|l| l.trim_start()[..3].to_owned())
    }

    #[test]
    fn page_up_from_the_furthest_scroll_moves_the_view_at_a_short_height() {
        let m = many(3, 22);
        for height in [12u16, 16, 24] {
            let pane_h = season_pane_height(&m, height);
            let furthest = season_scroll_limit(&m, 0, height);
            let at_end = draw(&m, 0, furthest, 80, height);
            // PgDn reaches the last episode at every height.
            assert!(
                pane(&at_end).iter().any(|l| l.contains("E22")),
                "{height}: {at_end:?}"
            );
            // One PgUp from the furthest scroll shows something else.
            let back = draw(&m, 0, furthest.saturating_sub(SEASON_PAGE), 80, height);
            assert_ne!(first_episode(&at_end), first_episode(&back), "{height}");
            // The pane drawn is as tall as the shared height says.
            let top = draw(&m, 0, 0, 80, height);
            assert_eq!(pane(&top).len(), usize::from(pane_h), "{height}: {top:?}");
        }
    }

    #[test]
    fn the_pane_keeps_three_lines_and_the_selected_plan_stays_visible_at_60_by_12() {
        let m = many(9, 22);
        assert_eq!(season_pane_height(&m, 12), 3);
        let ls = draw(&m, 8, 0, 60, 12);
        let all = ls.join("\n");
        let marked: Vec<_> = ls.iter().filter(|l| l.contains('▶')).collect();
        assert_eq!(marked.len(), 1, "{all}");
        assert!(marked[0].contains("plan 9 summary"), "{all}");
        assert_eq!(pane(&ls).len(), 3, "{all}");
    }

    #[test]
    fn a_cut_explanation_line_ends_in_an_ellipsis() {
        let mut m = model();
        m.explanation = Some(vec![format!("E01 from mmi: {}", "x".repeat(200))]);
        let ls = draw(&m, 0, 0, 40, 24);
        let line = ls
            .iter()
            .find(|l| l.starts_with("E01 from mmi"))
            .map(|l| l.trim_end());
        assert!(line.is_some_and(|l| l.ends_with('…')), "{ls:?}");
    }

    #[test]
    fn a_cut_summary_shows_its_ellipsis_at_30_columns() {
        let ls = draw(&model(), 1, 0, 30, 24);
        let row = ls
            .iter()
            .find(|l| l.contains("18/22 from"))
            .map(|l| l.trim_end());
        assert!(row.is_some_and(|l| l.ends_with('…')), "{ls:?}");
    }

    #[test]
    fn the_furthest_scroll_ends_on_the_missing_line() {
        let mut m = many(3, 22);
        m.plans[0].missing = vec![30, 31];
        for height in [12u16, 16, 24] {
            let furthest = season_scroll_limit(&m, 0, height);
            let ls = draw(&m, 0, furthest, 80, height);
            let last = ls.iter().rev().skip(1).find(|l| !l.trim().is_empty());
            assert!(
                last.is_some_and(|l| l.trim_end() == "missing: E30, E31"),
                "{height}: {ls:?}"
            );
        }
    }
}

// ---- TP-10: the progress view ----

mod progress_view {
    use std::time::Duration;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use usenaut_cli::tui::progress::{CtrlC, ProgressModel, eta, is_ctrl_c, on_ctrl_c, render};
    use usenaut_core::download::{FileProgress, ProgressEvent};

    const PROGRESS_HELP: &str = "Ctrl-C stop (resume later by running the same get)";

    fn file(name: &str, done: u64, total: u64) -> FileProgress {
        FileProgress {
            name: name.to_owned(),
            bytes_done: done,
            total,
        }
    }

    fn event(done: u64, total: u64, rate: f64, files: Vec<FileProgress>) -> ProgressEvent {
        ProgressEvent {
            bytes_done: done,
            total,
            bytes_per_sec: rate,
            files,
        }
    }

    fn model(event: Option<ProgressEvent>) -> ProgressModel {
        ProgressModel {
            title: "Dune Part Two (2024)".to_owned(),
            event,
            stopping: false,
        }
    }

    fn screen(model: &ProgressModel) -> String {
        let mut terminal = match Terminal::new(TestBackend::new(100, 20)) {
            Ok(t) => t,
            Err(e) => panic!("no terminal: {e}"),
        };
        if let Err(e) = terminal.draw(|f| render(f, model)) {
            panic!("draw failed: {e}");
        }
        let buffer = terminal.backend().buffer();
        let width = usize::from(buffer.area.width);
        buffer
            .content()
            .chunks(width)
            .map(|r| r.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn ctrl(code: KeyCode, kind: KeyEventKind) -> KeyEvent {
        let mut key = KeyEvent::new(code, KeyModifiers::CONTROL);
        key.kind = kind;
        key
    }

    #[test]
    fn two_files_draw_their_names_percentages_and_the_overall_gauge() {
        let files = vec![
            file("E01 Show.S01E01.mkv", 250, 1000),
            file("E02 Show.S01E02.mkv", 500, 1000),
        ];
        let text = screen(&model(Some(event(750, 2000, 1500.0, files))));
        assert!(text.contains("Dune Part Two (2024)"), "{text}");
        assert!(text.contains("E01 Show.S01E01.mkv"), "{text}");
        assert!(text.contains("25%"), "{text}");
        assert!(text.contains("E02 Show.S01E02.mkv"), "{text}");
        assert!(text.contains("50%"), "{text}");
        assert!(text.contains("750 B of 2.0 KiB"), "overall: {text}");
        assert!(text.contains("1.5 KiB/s"), "rate: {text}");
        assert!(text.contains(PROGRESS_HELP), "{text}");
    }

    #[test]
    fn the_eta_is_the_bytes_left_over_the_rate_and_none_at_rate_zero() {
        let fast = event(0, 10_000_000, 1_000_000.0, Vec::new());
        assert_eq!(eta(&fast), Some(Duration::from_secs(10)));
        let stalled = event(0, 10_000_000, 0.0, Vec::new());
        assert_eq!(eta(&stalled), None);
    }

    #[test]
    fn the_eta_is_drawn_and_a_dash_pair_stands_in_for_it_at_rate_zero() {
        let moving = screen(&model(Some(event(
            0,
            10_000_000,
            1_000_000.0,
            vec![file("f.mkv", 0, 10_000_000)],
        ))));
        assert!(moving.contains("ETA 10s"), "{moving}");
        let stalled = screen(&model(Some(event(
            0,
            10_000_000,
            0.0,
            vec![file("f.mkv", 0, 10_000_000)],
        ))));
        assert!(stalled.contains("ETA --"), "{stalled}");
    }

    #[test]
    fn before_the_first_event_the_title_and_the_help_line_are_drawn() {
        let text = screen(&model(None));
        assert!(text.contains("Dune Part Two (2024)"), "{text}");
        assert!(text.contains(PROGRESS_HELP), "{text}");
        assert!(!text.contains('%'), "no gauge yet: {text}");
    }

    #[test]
    fn stopping_is_shown_once_the_first_ctrl_c_is_heard() {
        let mut m = model(None);
        assert!(!screen(&m).contains("stopping…"));
        m.stopping = true;
        assert!(screen(&m).contains("stopping…"), "{}", screen(&m));
    }

    #[test]
    fn an_escape_sequence_in_a_file_name_is_drawn_without_the_escape() {
        let files = vec![file("evil\x1b[2Jname.mkv", 1, 2)];
        let text = screen(&model(Some(event(1, 2, 1.0, files))));
        assert!(!text.contains('\x1b'), "{text:?}");
        // The terminal's buffer drops a raw escape by itself; the model's cleaning is what turns
        // it into a visible `?`, so that is what proves the name was cleaned.
        assert!(text.contains("evil?[2Jname.mkv"), "{text}");
    }

    #[test]
    fn the_first_ctrl_c_stops_a_running_download_and_any_other_exits() {
        assert_eq!(on_ctrl_c(true, false), CtrlC::Stop);
        assert_eq!(on_ctrl_c(true, true), CtrlC::Exit);
        assert_eq!(on_ctrl_c(false, false), CtrlC::Exit);
    }

    #[test]
    fn only_a_ctrl_c_press_is_a_ctrl_c() {
        assert!(is_ctrl_c(&ctrl(KeyCode::Char('c'), KeyEventKind::Press)));
        assert!(!is_ctrl_c(&ctrl(KeyCode::Char('c'), KeyEventKind::Release)));
        let plain = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
        assert!(!is_ctrl_c(&plain));
        assert!(!is_ctrl_c(&ctrl(KeyCode::Char('x'), KeyEventKind::Press)));
    }
}
