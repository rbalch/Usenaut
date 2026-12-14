//! Acceptance tests for the shortlist screen and its look, on ratatui's `TestBackend`, and its keys.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier};
use usenaut_cli::tui::dialog::{Answer, answer_for, on_confirm_key, render_confirm};
use usenaut_cli::tui::input::{InputOutcome, LineInput, on_input_key};
use usenaut_cli::tui::shortlist::{KeyOutcome, ViewState, on_key, render, start};
use usenaut_cli::tui::theme;
use usenaut_cli::tui::{DroppedView, PartView, RowView, ShortlistModel};
use usenaut_core::get::Action;
use usenaut_core::history::PickedBy;

const HELP: &str =
    "↑↓ move · enter get it · w why · d dropped · m more · / refine · t steps · q quit";
const GIB: u64 = 1024 * 1024 * 1024;

fn part(component: &str, points: i32, detail: &str) -> PartView {
    PartView {
        component: component.to_owned(),
        points,
        detail: detail.to_owned(),
    }
}

fn row(
    number: usize,
    name: &str,
    resolution: &str,
    score: i32,
    size_bytes: u64,
    meets_bar: bool,
    parts: Vec<PartView>,
) -> RowView {
    RowView {
        number,
        score,
        name: name.to_owned(),
        resolution: resolution.to_owned(),
        codec: "hevc".to_owned(),
        source: "web-dl".to_owned(),
        group: "kebab".to_owned(),
        size: "12.3 GiB".to_owned(),
        grade: resolution.to_owned(),
        reason: None,
        suspicious: None,
        found_by: None,
        breakdown: Vec::new(),
        parts,
        size_bytes,
        meets_bar,
        preselected: number == 1,
    }
}

/// The three Dune rows of the approved sketch.
fn model(preselected: Option<usize>) -> ShortlistModel {
    let mut rows = vec![
        row(
            1,
            "Dune.Part.Two.2160p.MAX.WEB-DL.DDP5.1.Atmos.DV.H.265-Kebab.mkv",
            "2160p",
            51,
            23 * GIB,
            true,
            vec![
                part("resolution", 40, "2160p"),
                part("source", 18, "web-dl"),
                part("codec", 10, "hevc"),
                part("size", 20, "8.3 GiB/h, web-dl band 3-10"),
                part("hdr", -40, "DV, no fallback"),
                part("audio", 3, "Atmos"),
            ],
        ),
        row(
            2,
            "Dune_Part_Two-2025-1080p_x264_eng_sub_ita_eng_ac3-ildragonero2.mkv",
            "1080p",
            37,
            3 * GIB,
            true,
            vec![
                part("resolution", 27, "1080p"),
                part("source", 0, "none"),
                part("codec", 10, "h264"),
            ],
        ),
        row(
            3,
            "Dune - Part two.avi",
            "720p",
            13,
            GIB * 42 / 10,
            false,
            vec![
                part("resolution", 13, "720p"),
                part("source", 0, "none"),
                part("codec", 0, "xvid, not listed"),
            ],
        ),
    ];
    rows[0].size = "23.0 GiB".to_owned();
    rows[1].size = "3.0 GiB".to_owned();
    rows[2].size = "4.2 GiB".to_owned();
    rows[1].codec = "h264".to_owned();
    rows[1].source = "-".to_owned();
    rows[1].group = "ildragonero2".to_owned();
    rows[2].codec = "xvid".to_owned();
    rows[2].source = "-".to_owned();
    rows[2].group = "-".to_owned();
    for (i, r) in rows.iter_mut().enumerate() {
        r.preselected = preselected == Some(i);
    }
    ShortlistModel {
        rows,
        preselected,
        banners: vec!["BANNER-LINE".to_owned()],
        report: vec!["meets your 1080p bar: 2 of 3".to_owned()],
        steps: Vec::new(),
        status: None,
        command: "get \"dune part two\"".to_owned(),
        bar: "1080p".to_owned(),
        met: 2,
        of: 3,
        good_4k: 1,
        dropped: 0,
        dropped_reasons: Vec::new(),
        dropped_rows: Vec::new(),
    }
}

fn draw(model: &ShortlistModel, state: &ViewState, width: u16) -> Terminal<TestBackend> {
    draw_sized(model, state, width, 20)
}

fn draw_sized(
    model: &ShortlistModel,
    state: &ViewState,
    width: u16,
    height: u16,
) -> Terminal<TestBackend> {
    let mut terminal = match Terminal::new(TestBackend::new(width, height)) {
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
fn the_screen_shows_every_row_the_banner_and_the_key_bar() {
    let m = model(Some(0));
    let t = draw(&m, &start(&m), 140);
    let ls = lines(&t);
    let all = ls.join("\n");
    assert!(all.contains("BANNER-LINE"), "{all}");
    assert!(all.contains("Kebab"), "{all}");
    assert!(all.contains("ildragonero2"), "{all}");
    assert!(all.contains("Part two.avi"), "{all}");
    assert!(
        ls.last().is_some_and(|l| l.contains(HELP)),
        "the key bar is the last line: {all}"
    );
    assert!(
        !all.contains("bar: 2 of 3"),
        "the report is not drawn: {all}"
    );
    for old in ["Score", "Name", "▶"] {
        assert!(!all.contains(old), "{old}: {all}");
    }
}

#[test]
fn with_nothing_preselected_row_1_still_begins_with_the_marker() {
    let m = model(None);
    assert_eq!(start(&m).selected, 0);
    let ls = lines(&draw(&m, &start(&m), 140));
    let first = ls.iter().find(|l| l.contains("Kebab")).map(String::as_str);
    assert!(first.is_some_and(|l| l.starts_with("│▌")), "{first:?}");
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
    for c in ['c', 'z', 'b'] {
        assert_eq!(
            on_key(&m, &at(0), key(KeyCode::Char(c))),
            KeyOutcome::Ignored,
            "{c}"
        );
    }
}

#[test]
fn a_long_name_is_cut_and_a_grade_shows_whole_only_in_the_selected_rows_facts() {
    let mut m = model(Some(0));
    m.rows[0].name = "A".repeat(300);
    m.rows[1].grade = "size unchecked".to_owned();
    m.rows[2].grade = "below 720p".to_owned();
    let ls = lines(&draw(&m, &at(0), 80));
    assert!(!ls.iter().any(|l| l.contains("size unchecked")), "{ls:?}");
    assert!(!ls.iter().any(|l| l.contains("below 720p")), "{ls:?}");
    assert!(
        ls.iter().any(|l| l.contains("AAAA") && l.contains('…')),
        "{ls:?}"
    );
    let on_row_2 = text_of(&m, &at(1));
    assert!(
        on_row_2.contains("grade size unchecked · meets your 1080p bar"),
        "{on_row_2}"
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
fn a_row_with_neither_reason_nor_flag_shows_its_grade_against_the_bar_and_no_more() {
    let mut m = flagged();
    m.rows[2].grade = "GRADE-THREE".to_owned();
    let all = text_of(&m, &at(2));
    assert_eq!(
        all.matches("GRADE-THREE").count(),
        1,
        "the facts only: {all}"
    );
    assert!(
        all.contains("grade GRADE-THREE · below your 1080p bar"),
        "{all}"
    );
    assert!(!all.contains("LLM:"), "{all}");
    assert!(!all.contains("suspicious"), "{all}");
    assert!(!all.contains("found by"), "{all}");
}

#[test]
fn x_and_w_ask_the_core_to_explain_the_selected_row() {
    let m = model(Some(0));
    for c in ['x', 'w'] {
        assert_eq!(
            on_key(&m, &at(1), key(KeyCode::Char(c))),
            KeyOutcome::Act(Action::Explain(1)),
            "{c}"
        );
    }
    let KeyOutcome::View(v) = on_key(&m, &explaining(0), key(KeyCode::Char('w'))) else {
        panic!("w while explaining must give a view");
    };
    assert!(!v.explaining);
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
    // The DROPPED panel takes 6 lines of the right column: draw tall enough for a 14-line pane.
    let tall = |state: &ViewState| lines(&draw_sized(&m, state, 140, 26)).join("\n");
    assert!(tall(&far).contains("line number 39"));
    assert!(!tall(&back).contains("line number 39"));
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
            .any(|l| l.contains('▌') && l.contains("ildragonero2")),
        "the cursor row is on screen: {screen}"
    );
    let mut m2 = m.clone();
    m2.rows[1].breakdown = m.rows[0].breakdown.clone();
    state.pane = usenaut_cli::tui::shortlist::pane_height(&m2, &state, 140, 16);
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
fn r_and_slash_open_an_empty_refine_input() {
    let m = model(Some(0));
    for c in ['r', '/'] {
        let KeyOutcome::View(v) = on_key(&m, &start(&m), key(KeyCode::Char(c))) else {
            panic!("{c} must give a view");
        };
        assert_eq!(v.refine, Some(LineInput::default()), "{c}");
        let all = lines(&draw(&m, &v, 140)).join("\n");
        assert!(all.contains("refine: "), "{all}");
    }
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
    assert!(
        screen
            .lines()
            .any(|l| l.contains('▌') && l.contains("ildragonero2")),
        "the cursor row: {screen}"
    );
}

#[test]
fn the_input_row_is_counted_in_the_pane_height() {
    let m = model(Some(0));
    let closed = usenaut_cli::tui::shortlist::pane_height(&m, &at(0), 140, 8);
    let open = usenaut_cli::tui::shortlist::pane_height(&m, &open_refine("x"), 140, 8);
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

// ---- TL-01: the look and the shortlist screen ----

mod look {
    use super::*;

    const W: u16 = 140;
    const H: u16 = 38;
    /// The first card's three lines, and the second's and third's first lines, with the banner
    /// above the list: border y=1, legend y=2, a blank, then four lines to a card.
    const CARD1: u16 = 4;
    const CARD2: u16 = 8;
    const CARD3: u16 = 12;

    fn screen() -> Terminal<TestBackend> {
        let m = model(Some(0));
        draw_sized(&m, &start(&m), W, H)
    }

    fn cell(t: &Terminal<TestBackend>, x: u16, y: u16) -> &ratatui::buffer::Cell {
        &t.backend().buffer()[(x, y)]
    }

    fn row_text(t: &Terminal<TestBackend>, y: u16) -> Vec<String> {
        (0..t.backend().buffer().area.width)
            .map(|x| cell(t, x, y).symbol().to_owned())
            .collect()
    }

    /// The x of the list panel's right border: where its top border ends.
    fn list_right(t: &Terminal<TestBackend>) -> u16 {
        let top = row_text(t, 1);
        top.iter().position(|c| c == "╮").map_or(0, |x| x as u16)
    }

    /// The x just past the last cell of `text` in row `y`, found as a run of symbols.
    fn end_of(t: &Terminal<TestBackend>, y: u16, text: &str) -> Option<usize> {
        let syms = row_text(t, y);
        let want: Vec<String> = text.chars().map(String::from).collect();
        (0..syms.len().saturating_sub(want.len()))
            .find(|&x| syms[x..x + want.len()] == want[..])
            .map(|x| x + want.len())
    }

    #[test]
    fn the_chrome_is_a_header_a_rounded_panel_and_a_key_bar() {
        let t = screen();
        assert_eq!(cell(&t, 0, 1).symbol(), "╭");
        let head = row_text(&t, 0).concat();
        assert!(head.contains("◢ USENAUT"), "{head}");
        assert!(head.contains("get \"dune part two\""), "{head}");
        let last = row_text(&t, H - 1).concat();
        assert!(
            last.contains("w why") && last.contains("/ refine"),
            "{last}"
        );
        let titles = row_text(&t, 1).concat();
        assert!(titles.contains("SHORTLIST"), "{titles}");
        assert!(titles.contains("WHY #1 · kebab 2160p web-dl"), "{titles}");
    }

    #[test]
    fn the_header_stats_are_right_aligned_and_good_4k_only_shows_when_there_is_some() {
        let t = screen();
        let head = row_text(&t, 0).concat();
        let stats = "3 ranked  0 dropped  bar 1080p  2/3  good 4K 1";
        assert!(head.contains(stats), "{head}");
        assert!(head.trim_end().ends_with("good 4K 1"), "{head}");
        let at = end_of(&t, 0, "3 ranked").map(|e| e - 8);
        assert_eq!(cell(&t, at.unwrap_or(0) as u16, 0).fg, Color::Green);
        let none = ShortlistModel {
            good_4k: 0,
            ..model(Some(0))
        };
        let t = draw_sized(&none, &start(&none), W, H);
        let head = row_text(&t, 0).concat();
        assert!(head.contains("2/3") && !head.contains("good 4K"), "{head}");
    }

    #[test]
    fn the_legend_names_each_colour_of_the_score_bar() {
        let t = screen();
        let legend = row_text(&t, 2).concat();
        assert!(
            legend.contains("■ resolution  ■ source  ■ codec  ■ size/h  ■ audio  ░ penalty"),
            "{legend}"
        );
        assert_eq!(cell(&t, 2, 2).fg, Color::Green);
        let pen = end_of(&t, 2, "░").map_or(0, |e| e - 1);
        assert_eq!(cell(&t, pen as u16, 2).fg, Color::Red);
    }

    #[test]
    fn the_selected_card_has_the_marker_on_all_three_lines_and_the_others_do_not() {
        let t = screen();
        for y in CARD1..CARD1 + 3 {
            assert_eq!(cell(&t, 1, y).symbol(), "▌", "line {y}");
            assert_eq!(cell(&t, 1, y).fg, Color::Green, "line {y}");
        }
        for y in CARD2..CARD2 + 3 {
            assert_eq!(cell(&t, 1, y).symbol(), " ", "line {y}");
        }
    }

    #[test]
    fn the_selected_card_is_black_across_the_inner_width_and_no_other_card_is() {
        let t = screen();
        let right = list_right(&t);
        assert!(right > 60, "the list panel has a right border: {right}");
        for y in CARD1..CARD1 + 3 {
            for x in 1..right {
                assert_eq!(cell(&t, x, y).bg, Color::Black, "({x},{y})");
            }
        }
        for y in CARD2..CARD2 + 3 {
            for x in 1..right {
                assert_ne!(cell(&t, x, y).bg, Color::Black, "({x},{y})");
            }
        }
    }

    #[test]
    fn a_card_reads_number_star_score_name_and_resolution_codec_source_group() {
        let t = screen();
        let first = row_text(&t, CARD1).concat();
        assert!(first.contains("▌1 ★ 51 "), "{first}");
        assert_eq!(cell(&t, 4, CARD1).symbol(), "★");
        assert_eq!(cell(&t, 4, CARD1).fg, Color::Yellow);
        assert_eq!(cell(&t, 2, CARD1).fg, Color::DarkGray);
        assert!(row_text(&t, CARD2).concat().contains(" 2   37 "));
        assert_eq!(cell(&t, 4, CARD2).symbol(), " ");
        let name = row_text(&t, CARD1 + 1).concat();
        assert!(name.contains("▌      Dune.Part.Two.2160p"), "{name}");
        assert!(cell(&t, 8, CARD1 + 1).modifier.contains(Modifier::BOLD));
        assert!(!cell(&t, 8, CARD2 + 1).modifier.contains(Modifier::BOLD));
        let meta = row_text(&t, CARD1 + 2).concat();
        assert!(meta.contains("2160p hevc · web-dl · kebab"), "{meta}");
        assert_eq!(cell(&t, 8, CARD1 + 2).fg, Color::Green);
        let none = row_text(&t, CARD3 + 2).concat();
        assert!(none.contains("720p xvid · no source · no group"), "{none}");
        assert_eq!(cell(&t, 8, CARD3 + 2).fg, Color::DarkGray);
        let dashed = row_text(&t, CARD2 + 2).concat();
        assert!(
            dashed.contains("1080p h264 · no source · ildragonero2"),
            "{dashed}"
        );
        let mut m = model(Some(0));
        m.rows[1].codec = "-".to_owned();
        let t = draw_sized(&m, &start(&m), W, H);
        assert!(row_text(&t, CARD2 + 2).concat().contains("no codec"));
    }

    #[test]
    fn the_score_bar_stacks_penalties_left_of_the_axis_and_parts_right_of_it() {
        let t = screen();
        let syms = row_text(&t, CARD1);
        let axis = syms
            .iter()
            .skip(1)
            .position(|c| c == "│")
            .map_or(0, |x| x + 1);
        assert!(axis >= 11, "the axis: {axis}");
        for x in axis - 10..axis {
            assert_eq!(cell(&t, x as u16, CARD1).symbol(), "░", "x={x}");
            assert_eq!(cell(&t, x as u16, CARD1).fg, Color::Red);
        }
        assert_eq!(cell(&t, axis as u16, CARD1).fg, Color::DarkGray);
        for x in axis + 1..axis + 11 {
            assert_eq!(cell(&t, x as u16, CARD1).symbol(), "█", "x={x}");
            assert_eq!(cell(&t, x as u16, CARD1).fg, Color::Green, "x={x}");
        }
        for x in axis + 11..axis + 16 {
            assert_eq!(cell(&t, x as u16, CARD1).symbol(), "█", "x={x}");
            assert_eq!(cell(&t, x as u16, CARD1).fg, Color::Cyan, "x={x}");
        }
        assert_eq!(cell(&t, axis as u16 + 16, CARD1).fg, Color::Blue);
        assert!(!row_text(&t, CARD3).concat().contains('░'));
        let mid = row_text(&t, CARD2);
        let axis2 = mid
            .iter()
            .skip(1)
            .position(|c| c == "│")
            .map_or(0, |x| x + 1);
        assert_eq!(axis2, axis, "the axis is one column on every card");
        let greens = (axis2 + 1..axis2 + 16)
            .filter(|&x| cell(&t, x as u16, CARD2).fg == Color::Green)
            .count();
        assert_eq!(greens, 7, "27 points is 7 cells");
    }

    #[test]
    fn a_penalty_wider_than_its_zone_is_capped_at_ten_cells() {
        let mut m = model(Some(0));
        m.rows[0].parts.push(part("hdr", -400, "a lot"));
        let t = draw_sized(&m, &start(&m), W, H);
        let syms = row_text(&t, CARD1);
        assert_eq!(syms.iter().filter(|c| *c == "░").count(), 10);
    }

    #[test]
    fn the_size_column_ends_in_one_column_and_scales_its_bar_to_the_largest_row() {
        let t = screen();
        let ends: Vec<Option<usize>> =
            [(CARD1, "23.0 GiB"), (CARD2, "3.0 GiB"), (CARD3, "4.2 GiB")]
                .iter()
                .map(|&(y, text)| end_of(&t, y, text))
                .collect();
        assert!(ends[0].is_some(), "{ends:?}");
        assert!(ends.iter().all(|e| *e == ends[0]), "{ends:?}");
        let right = usize::from(list_right(&t));
        assert_eq!(ends[0], Some(right - 1), "one cell from the border");
        let count = |y: u16, fg: Color| {
            row_text(&t, y)
                .iter()
                .enumerate()
                .filter(|(x, c)| *c == "▬" && cell(&t, *x as u16, y).fg == fg)
                .count()
        };
        assert_eq!(count(CARD1, Color::Magenta), 12);
        assert_eq!(count(CARD2, Color::Magenta), 2);
        assert_eq!(count(CARD2, Color::DarkGray), 10);
        assert_eq!(count(CARD3, Color::Magenta), 2);
        let size = end_of(&t, CARD1, "23.0 GiB").map_or(0, |e| e - 8) as u16;
        assert_eq!(cell(&t, size, CARD1).fg, Color::Magenta);
        assert!(cell(&t, size, CARD1).modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn the_why_panel_lists_the_selected_rows_parts_and_total_with_no_key_pressed() {
        let t = screen();
        let right = usize::from(list_right(&t));
        let why = |y: u16| row_text(&t, y)[right + 1..].concat();
        let all: String = (0..H).map(why).collect::<Vec<_>>().join("\n");
        for want in [
            "+40 ■ resolution 2160p",
            "+18 ■ source web-dl",
            "+20 ■ size 8.3 GiB/h, web-dl band 3-10",
            "−40 ■ hdr DV, no fallback",
            "+3 ■ audio Atmos",
            "=51 total",
            "grade 2160p · meets your 1080p bar",
        ] {
            assert!(all.contains(want), "{want}: {all}");
        }
        let y = (0..H).find(|&y| why(y).contains("hdr DV")).unwrap_or(0);
        let x = row_text(&t, y).iter().position(|c| c == "−").unwrap_or(0);
        for dx in 0..3 {
            assert_eq!(cell(&t, (x + dx) as u16, y).fg, Color::Red, "dx={dx}");
        }
        let y = (0..H).find(|&y| why(y).contains("=51 total")).unwrap_or(0);
        let x = row_text(&t, y).iter().position(|c| c == "=").unwrap_or(0);
        assert_eq!(cell(&t, x as u16, y).fg, Color::Green);
        assert!(cell(&t, x as u16, y).modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn a_zero_part_is_dim_and_the_title_leaves_out_a_dash() {
        let m = model(Some(0));
        let t = draw_sized(&m, &at(1), W, H);
        let titles = row_text(&t, 1).concat();
        assert!(titles.contains("WHY #2 · ildragonero2 1080p"), "{titles}");
        let right = usize::from(list_right(&t));
        let y = (0..H)
            .find(|&y| {
                row_text(&t, y)[right + 1..]
                    .concat()
                    .contains("■ source none")
            })
            .unwrap_or(0);
        let syms = row_text(&t, y);
        let x = syms.iter().rposition(|c| c == "0").unwrap_or(0);
        assert_eq!(cell(&t, x as u16, y).fg, Color::DarkGray);
        let mut m = model(Some(0));
        m.rows[1].group = "-".to_owned();
        let t = draw_sized(&m, &at(1), W, H);
        let titles = row_text(&t, 1).concat();
        assert!(titles.contains("WHY #2 · 1080p ─"), "{titles}");
        let mut m = model(Some(0));
        m.rows[2].resolution = "-".to_owned();
        let t = draw_sized(&m, &at(2), W, H);
        let titles = row_text(&t, 1).concat();
        assert!(titles.contains("WHY #3 ─"), "{titles}");
    }

    #[test]
    fn the_facts_are_each_shown_only_when_present() {
        let mut m = model(Some(0));
        m.rows[0].found_by = Some("found by an LLM phrase".to_owned());
        m.rows[0].reason = Some("a reason".to_owned());
        m.rows[0].suspicious = Some("fake".to_owned());
        let t = draw_sized(&m, &at(0), W, H);
        let all = (0..H)
            .map(|y| row_text(&t, y).concat())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("grade 2160p · meets your 1080p bar"), "{all}");
        assert!(all.contains("found by an LLM phrase"), "{all}");
        assert!(all.contains("LLM: a reason"), "{all}");
        assert!(all.contains("⚠ suspicious: fake"), "{all}");
        let plain = model(Some(0));
        let t = draw_sized(&plain, &at(0), W, H);
        let all = (0..H)
            .map(|y| row_text(&t, y).concat())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !all.contains("found by") && !all.contains("LLM:") && !all.contains("⚠"),
            "{all}"
        );
    }

    #[test]
    fn explaining_replaces_the_facts_with_the_breakdown_in_the_why_panel() {
        let m = explained();
        let t = draw_sized(&m, &explaining(0), W, H);
        let right = usize::from(list_right(&t));
        let all: String = (0..H)
            .map(|y| row_text(&t, y)[right + 1..].concat())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("WHY #1"), "the panel is there: {all}");
        assert!(
            all.contains("= 51 total") && all.contains("nearest dropped:"),
            "{all}"
        );
        assert!(!all.contains("+40 ■ resolution"), "{all}");
        assert!(!all.contains("grade 2160p"), "{all}");
    }

    #[test]
    fn no_line_of_either_panel_is_a_bare_grade() {
        let m = model(Some(0));
        for selected in 0..3 {
            let t = draw_sized(&m, &at(selected), W, H);
            let right = usize::from(list_right(&t));
            for y in 0..H {
                let syms = row_text(&t, y);
                let left: String = syms[1..right].concat();
                let why: String = syms[right + 2..syms.len() - 1].concat();
                for text in [left, why] {
                    let text = text.trim();
                    assert!(
                        !["2160p", "1080p", "720p"].contains(&text),
                        "row {y}, selected {selected}: {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn only_named_ansi_colours_are_ever_drawn() {
        let m = model(Some(0));
        for state in [at(0), at(1), explaining(0)] {
            let t = draw_sized(&explained_or(&m, &state), &state, W, H);
            assert_eq!(cell(&t, 1, 0).fg, Color::Green, "the brand is in colour");
            for c in t.backend().buffer().content() {
                for colour in [c.fg, c.bg] {
                    assert!(
                        !matches!(colour, Color::Rgb(..) | Color::Indexed(_)),
                        "{c:?}"
                    );
                }
            }
        }
    }

    fn explained_or(m: &ShortlistModel, state: &ViewState) -> ShortlistModel {
        if state.explaining {
            explained()
        } else {
            m.clone()
        }
    }

    #[test]
    fn under_120_columns_why_goes_below_the_list_at_full_width() {
        let m = model(Some(0));
        let t = draw_sized(&m, &start(&m), 100, H);
        let tops: Vec<u16> = (0..H).filter(|&y| cell(&t, 0, y).symbol() == "╭").collect();
        // The list, WHY and the DROPPED panel under it.
        assert_eq!(tops.len(), 3, "{tops:?}");
        assert_eq!(tops[0], 1);
        assert!(tops[1] > tops[0] + 8, "{tops:?}");
        for &y in &tops {
            assert_eq!(cell(&t, 99, y).symbol(), "╮", "row {y}");
        }
        let why = row_text(&t, tops[1]).concat();
        assert!(why.contains("WHY #1"), "{why}");
    }

    #[test]
    fn at_120_columns_the_panels_are_side_by_side() {
        let m = model(Some(0));
        let t = draw_sized(&m, &start(&m), 120, H);
        let top = row_text(&t, 1).concat();
        assert!(top.contains("SHORTLIST") && top.contains("WHY #1"), "{top}");
        let t = draw_sized(&m, &start(&m), 119, H);
        assert!(!row_text(&t, 1).concat().contains("WHY #1"));
    }

    #[test]
    fn the_narrow_list_scrolls_to_keep_the_selected_card_in_view() {
        let m = model(Some(0));
        let state = at(2);
        let t = draw_sized(&m, &state, 100, 20);
        let all = (0..20)
            .map(|y| row_text(&t, y).concat())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("Part two.avi"), "{all}");
        assert!(all.contains("▌"), "{all}");
        let t = draw_sized(&m, &at(0), 100, 20);
        let all = (0..20)
            .map(|y| row_text(&t, y).concat())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            all.contains("Kebab") && !all.contains("Part two.avi"),
            "{all}"
        );
    }

    #[test]
    fn the_pane_height_is_the_why_panels_inner_height_in_both_layouts() {
        let m = model(Some(0));
        let state = start(&m);
        let pane = usenaut_cli::tui::shortlist::pane_height;
        // The rows of `│` under a panel's top border at column `x`: its inner height.
        let inner = |t: &Terminal<TestBackend>, x: u16, top: u16| {
            (top + 1..38)
                .take_while(|&y| cell(t, x, y).symbol() == "│")
                .count()
        };
        // Wide: 38 rows less the header, one banner and the key bar leave 35; the DROPPED panel
        // takes 6 and the borders 2.
        assert_eq!(pane(&m, &state, 140, 38), 27);
        let t = draw_sized(&m, &state, 140, 38);
        let right = row_text(&t, 1).iter().rposition(|c| c == "╭").unwrap_or(0);
        assert_eq!(inner(&t, right as u16, 1), 27);
        // Narrow: the list takes half the 35, the rest is WHY and the DROPPED panel's 6 lines.
        assert_eq!(pane(&m, &state, 100, 38), 10);
        let t = draw_sized(&m, &state, 100, 38);
        let top = (2..38)
            .find(|&y| cell(&t, 0, y).symbol() == "╭")
            .unwrap_or(0);
        assert_eq!(inner(&t, 0, top), 10);
        // The list keeps at least 8 of the 11 body rows, leaving WHY 3 with its borders, and
        // the panel is left out.
        assert_eq!(pane(&m, &state, 100, 14), 1);
    }

    #[test]
    fn the_status_the_refine_input_and_the_banners_sit_above_the_key_bar() {
        let mut m = model(Some(0));
        m.status = Some("STATUS-LINE".to_owned());
        let state = ViewState {
            refine: Some(LineInput::default()),
            ..start(&m)
        };
        let t = draw_sized(&m, &state, W, H);
        let y_of = |text: &str| (0..H).find(|&y| row_text(&t, y).concat().contains(text));
        let status = y_of("STATUS-LINE").unwrap_or(0);
        let refine = y_of("refine: ").unwrap_or(0);
        assert_eq!(refine + 1, H - 1);
        assert_eq!(status + 1, refine);
        assert!(y_of("BANNER-LINE").unwrap_or(H) < status);
    }

    #[test]
    fn w_explains_and_slash_opens_the_refine_input_and_down_and_j_move() {
        let m = model(Some(0));
        assert_eq!(
            on_key(&m, &at(2), key(KeyCode::Char('w'))),
            KeyOutcome::Act(Action::Explain(2))
        );
        let KeyOutcome::View(v) = on_key(&m, &at(0), key(KeyCode::Char('/'))) else {
            panic!("/ must give a view");
        };
        assert_eq!(v.refine, Some(LineInput::default()));
        for k in [KeyCode::Down, KeyCode::Char('j')] {
            assert_eq!(on_key(&m, &at(0), key(k)), KeyOutcome::Move(1), "{k:?}");
        }
    }

    #[test]
    fn an_escape_in_a_name_group_or_command_never_reaches_the_buffer() {
        let mut m = model(Some(0));
        m.rows[0].name = "Dune\x1b]8;;http://evil\x07.mkv".to_owned();
        m.rows[0].group = "gr\x1b[2Joup".to_owned();
        m.command = "get \"x\x1b[31m\"".to_owned();
        m.bar = "10\x1b80p".to_owned();
        let t = draw_sized(&m, &at(0), W, H);
        let all = (0..H)
            .map(|y| row_text(&t, y).concat())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("Dune?]8;;http://evil?.mkv"), "{all}");
        assert!(all.contains("gr?[2Joup"), "{all}");
        assert!(all.contains("get \"x?[31m\""), "{all}");
        assert!(!all.contains(['\x1b', '\x07']), "{all:?}");
    }

    #[test]
    fn the_palette_is_by_meaning_and_a_penalty_is_red_whatever_the_component() {
        assert_eq!(theme::RESOLUTION, Color::Green);
        assert_eq!(theme::SOURCE, Color::Cyan);
        assert_eq!(theme::CODEC, Color::Blue);
        assert_eq!(theme::SIZE, Color::Magenta);
        assert_eq!(theme::AUDIO, Color::Yellow);
        assert_eq!(theme::PENALTY, Color::Red);
        assert_eq!(theme::DIM, Color::DarkGray);
        assert_eq!(theme::SELECTED_BG, Color::Black);
        let colour = theme::component_colour;
        assert_eq!(colour("resolution", 40), Color::Green);
        assert_eq!(colour("source", 0), Color::Cyan);
        assert_eq!(colour("codec", 10), Color::Blue);
        assert_eq!(colour("size", 20), Color::Magenta);
        assert_eq!(colour("audio", 3), Color::Yellow);
        assert_eq!(colour("dual-audio", 3), Color::Yellow);
        for other in ["hdr", "proper", "repack", "mystery"] {
            assert_eq!(colour(other, 5), Color::Reset, "{other}");
        }
        for any in ["hdr", "resolution", "audio", "size", "mystery"] {
            assert_eq!(colour(any, -1), Color::Red, "{any}");
        }
    }

    #[test]
    fn a_panel_header_and_key_bar_draw_with_the_shared_look() {
        use ratatui::layout::Rect;
        use ratatui::text::Span;
        let mut t = match Terminal::new(TestBackend::new(60, 5)) {
            Ok(t) => t,
            Err(e) => panic!("no terminal: {e}"),
        };
        if let Err(e) = t.draw(|f| {
            theme::header(
                f,
                Rect::new(0, 0, 60, 1),
                "get \"x\"",
                vec![Span::raw("STATS")],
            );
            f.render_widget(theme::panel("TITLE"), Rect::new(0, 1, 60, 3));
            theme::key_bar(f, Rect::new(0, 4, 60, 1), &[("w", "why"), ("q", "quit")]);
        }) {
            panic!("draw failed: {e}");
        }
        let head = row_text(&t, 0).concat();
        assert!(head.starts_with(" ◢ USENAUT get \"x\""), "{head}");
        assert!(head.trim_end().ends_with("STATS"), "{head}");
        assert_eq!(cell(&t, 1, 0).fg, Color::Green);
        assert!(cell(&t, 1, 0).modifier.contains(Modifier::BOLD));
        assert_eq!(cell(&t, 12, 0).fg, Color::DarkGray);
        assert_eq!(cell(&t, 0, 1).symbol(), "╭");
        assert_eq!(cell(&t, 0, 1).fg, Color::DarkGray);
        let title = row_text(&t, 1).concat();
        assert!(title.contains(" TITLE "), "{title}");
        assert!(cell(&t, 3, 1).modifier.contains(Modifier::BOLD));
        let keys = row_text(&t, 4).concat();
        assert!(keys.contains("w why") && keys.contains("q quit"), "{keys}");
        let w = keys.find('w').unwrap_or(0);
        assert_eq!(cell(&t, w as u16, 4).fg, Color::Green);
        assert!(cell(&t, w as u16, 4).modifier.contains(Modifier::BOLD));
        assert_eq!(cell(&t, w as u16 + 2, 4).fg, Color::DarkGray);
    }

    /// A string with a bidi override, which ratatui keeps and a terminal would act on.
    fn bidi(marker: &str) -> String {
        format!("{}\u{202e}{}", &marker[..2], &marker[2..])
    }

    /// Every drawn string of the first row and the model holds a U+202E.
    fn hostile() -> ShortlistModel {
        let mut m = model(Some(0));
        let r = &mut m.rows[0];
        r.name = format!("{}.mkv", bidi("nm1"));
        r.resolution = bidi("re1");
        r.codec = bidi("co1");
        r.source = bidi("so1");
        r.group = bidi("gr1");
        r.size = bidi("si1");
        r.grade = bidi("gd1");
        r.found_by = Some(bidi("fb1"));
        r.reason = Some(bidi("rs1"));
        r.suspicious = Some(bidi("sp1"));
        r.parts = vec![PartView {
            component: bidi("pc1"),
            points: 7,
            detail: bidi("pd1"),
        }];
        r.breakdown = vec![bidi("bk1")];
        m.bar = bidi("ba1");
        m.command = format!("get \"{}\"", bidi("cm1"));
        m.banners = vec![bidi("bn1")];
        m.status = Some(bidi("st1"));
        m
    }

    fn screen_text(t: &Terminal<TestBackend>) -> Vec<String> {
        (0..t.backend().buffer().area.height)
            .map(|y| row_text(t, y).concat())
            .collect()
    }

    /// The text of rows `ys` from column `x` on.
    fn region(t: &Terminal<TestBackend>, ys: std::ops::Range<u16>, from: usize) -> String {
        ys.map(|y| row_text(t, y)[from..].concat())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn assert_no_override(t: &Terminal<TestBackend>) {
        let all = screen_text(t).join("\n");
        assert!(!all.contains('\u{202e}'), "{all}");
    }

    #[test]
    fn a_bidi_override_in_any_field_of_a_card_the_header_or_the_title_is_drawn_as_a_question_mark()
    {
        let m = hostile();
        let t = draw_sized(&m, &at(0), W, H);
        assert_no_override(&t);
        let right = usize::from(list_right(&t));
        let head = row_text(&t, 0).concat();
        assert!(head.contains("get \"cm?1\""), "command: {head}");
        assert!(head.contains("bar ba?1"), "stats bar: {head}");
        let title = region(&t, 1..2, right + 1);
        assert!(title.contains("WHY #1 · gr?1 re?1 so?1"), "title: {title}");
        assert!(row_text(&t, CARD1).concat().contains("si?1"), "size");
        let name = row_text(&t, CARD1 + 1).concat();
        assert!(name.contains("nm?1.mkv"), "name: {name}");
        let meta = row_text(&t, CARD1 + 2).concat();
        assert!(meta.contains("re?1 co?1 · so?1 · gr?1"), "line 3: {meta}");
        let why = region(&t, 2..H - 3, right + 1);
        for want in [
            "+7 ■ pc?1 pd?1",
            "grade gd?1 · meets your ba?1 bar",
            "fb?1",
            "LLM: rs?1",
            "⚠ suspicious: sp?1",
        ] {
            assert!(why.contains(want), "{want}: {why}");
        }
        assert!(row_text(&t, H - 3).concat().contains("bn?1"), "banner");
        assert!(row_text(&t, H - 2).concat().contains("st?1"), "status");
    }

    #[test]
    fn a_bidi_override_in_a_breakdown_the_steps_or_the_refine_text_is_drawn_as_a_question_mark() {
        let mut m = hostile();
        let right_of = |t: &Terminal<TestBackend>, ys, text: &str| {
            let right = usize::from(list_right(t));
            assert!(region(t, ys, right + 1).contains(text), "{text}");
        };
        let t = draw_sized(&m, &explaining(0), W, H);
        assert_no_override(&t);
        right_of(&t, 2..H - 3, "bk?1");

        m.steps = vec![bidi("sa1"), bidi("sb1")];
        let open = ViewState {
            steps_open: true,
            ..at(0)
        };
        let t = draw_sized(&m, &open, W, H);
        assert_no_override(&t);
        let list = region(&t, 2..H - 3, 0);
        assert!(list.contains("sa?1") && list.contains("sb?1"), "{list}");

        // More steps than the panel has room for: the cut list is cleaned too.
        m.steps = (0..8).map(|n| bidi(&format!("s{n}1"))).collect();
        let t = draw_sized(&m, &open, W, H);
        assert_no_override(&t);
        let list = region(&t, 2..H - 3, 0);
        assert!(list.contains("s0?1") && list.contains("s4?1"), "{list}");

        let mut input = LineInput::default();
        for c in bidi("rf1").chars() {
            input = typed(&input, KeyCode::Char(c));
        }
        // The cursor at the end puts the override before it; two steps left, after it.
        let two_left = typed(&typed(&input, KeyCode::Left), KeyCode::Left);
        for (input, want) in [(input, "rf?1▏"), (two_left, "rf▏?1")] {
            let refine = ViewState {
                refine: Some(input),
                ..at(0)
            };
            let t = draw_sized(&m, &refine, W, H);
            assert_no_override(&t);
            let line = row_text(&t, H - 2).concat();
            assert!(line.contains(want), "{want}: {line}");
        }
    }

    #[test]
    fn a_small_positive_part_still_draws_one_cell_of_its_colour() {
        let mut m = model(Some(0));
        m.rows[0].parts = vec![part("resolution", 40, "2160p"), part("audio", 1, "Atmos")];
        let t = draw_sized(&m, &start(&m), W, H);
        let yellow = (1..W)
            .filter(|&x| {
                cell(&t, x, CARD1).symbol() == "█" && cell(&t, x, CARD1).fg == Color::Yellow
            })
            .count();
        assert_eq!(yellow, 1, "+1 point is one cell");
        let tiny = (1..W)
            .filter(|&x| {
                cell(&t, x, CARD1).symbol() == "█" && cell(&t, x, CARD1).fg != Color::Green
            })
            .count();
        assert_eq!(tiny, 1);
    }

    #[test]
    fn a_tiny_file_beside_a_huge_one_still_draws_one_magenta_cell() {
        let mut m = model(Some(0));
        m.rows[1].size_bytes = GIB / 10;
        let t = draw_sized(&m, &start(&m), W, H);
        let count = |fg: Color| {
            (1..W)
                .filter(|&x| cell(&t, x, CARD2).symbol() == "▬" && cell(&t, x, CARD2).fg == fg)
                .count()
        };
        assert_eq!(count(Color::Magenta), 1);
        assert_eq!(count(Color::DarkGray), 11);
    }

    #[test]
    fn the_size_column_drops_below_66_inner_cells_and_the_name_and_bar_still_draw() {
        let m = model(Some(0));
        // Row 1 needs 8 + 10 + 1 + 24 cells before the size column and 23 for it: a 68-wide
        // narrow panel has exactly 66 inside.
        let t = draw_sized(&m, &start(&m), 68, H);
        assert!(row_text(&t, CARD1).concat().contains("23.0 GiB"));
        let t = draw_sized(&m, &start(&m), 67, H);
        let first = row_text(&t, CARD1).concat();
        assert!(!first.contains("GiB") && !first.contains('▬'), "{first}");
        assert!(first.contains("░░░░░░░░░░│██████████"), "the bar: {first}");
        assert!(first.contains("▌1 ★ 51 "), "{first}");
        let name = row_text(&t, CARD1 + 1).concat();
        assert!(
            name.contains("Dune.Part.Two.2160p") && name.contains('…'),
            "{name}"
        );
    }

    #[test]
    fn a_row_numbered_10_keeps_its_score_and_lines_2_and_3_in_line_with_row_9() {
        let mut m = model(Some(0));
        let template = m.rows[0].clone();
        m.rows = (1..=10)
            .map(|n| RowView {
                number: n,
                preselected: false,
                name: format!("Release.{n}.mkv"),
                ..template.clone()
            })
            .collect();
        let t = draw_sized(&m, &at(9), W, H);
        // Cards 3 to 10 are on screen, four lines each from y=4.
        let (c9, c10) = (4 + 6 * 4, 4 + 7 * 4);
        assert!(row_text(&t, c10).concat().contains("10"), "row 10 drawn");
        let score_end = |y| end_of(&t, y, "51");
        let name_at = |y: u16, n: usize| {
            end_of(&t, y, &format!("Release.{n}.mkv")).map(|e| e - format!("Release.{n}.mkv").len())
        };
        let res_at = |y| end_of(&t, y, "2160p").map(|e| e - 5);
        assert!(score_end(c9).is_some());
        assert_eq!(score_end(c9), score_end(c10), "score column");
        assert_eq!(name_at(c9 + 1, 9), name_at(c10 + 1, 10), "name column");
        assert_eq!(name_at(c10 + 1, 10), score_end(c10), "name under the score");
        assert_eq!(res_at(c9 + 2), res_at(c10 + 2), "line 3");
        assert_eq!(cell(&t, 1, c10 + 1).symbol(), "▌");
    }
}

// ---- TL-02: the dropped panel and the dropped list ----

mod dropped_screen {
    use super::*;

    const W: u16 = 140;
    const H: u16 = 38;
    const REASONS: [(&str, usize); 5] = [
        ("title mismatch", 21),
        ("sample", 13),
        ("too large", 7),
        ("virus", 2),
        ("extras", 1),
    ];

    fn dropped_row(name: &str, reasons: &[&str]) -> DroppedView {
        DroppedView {
            name: name.to_owned(),
            reasons: reasons.iter().map(|r| (*r).to_owned()).collect(),
        }
    }

    /// The Dune model with 44 dropped rows counted as `REASONS` and `rows` of them listed.
    fn with_dropped(rows: usize) -> ShortlistModel {
        let mut m = model(Some(0));
        m.dropped = 44;
        m.dropped_reasons = REASONS.iter().map(|(r, n)| ((*r).to_owned(), *n)).collect();
        m.dropped_rows = (0..rows)
            .map(|i| dropped_row(&format!("dropped-row-{i:02}.mkv"), &["sample", "too large"]))
            .collect();
        m
    }

    fn open(m: &ShortlistModel) -> ViewState {
        ViewState {
            dropped_open: true,
            ..start(m)
        }
    }

    fn cell(t: &Terminal<TestBackend>, x: u16, y: u16) -> &ratatui::buffer::Cell {
        &t.backend().buffer()[(x, y)]
    }

    fn row_text(t: &Terminal<TestBackend>, y: u16) -> Vec<String> {
        (0..t.backend().buffer().area.width)
            .map(|x| cell(t, x, y).symbol().to_owned())
            .collect()
    }

    fn screen(t: &Terminal<TestBackend>) -> String {
        (0..t.backend().buffer().area.height)
            .map(|y| row_text(t, y).concat())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The row of the DROPPED panel's top border, when one is drawn.
    fn panel_top(t: &Terminal<TestBackend>) -> Option<u16> {
        (1..t.backend().buffer().area.height).find(|&y| {
            let text = row_text(t, y).concat();
            text.contains("DROPPED") && !text.contains("DROPPED ROWS")
        })
    }

    /// The DROPPED panel's columns: the x of its `╭` and `╮`.
    fn panel_span(t: &Terminal<TestBackend>, top: u16) -> (usize, usize) {
        let row = row_text(t, top);
        let left = row.iter().rposition(|c| c == "╭").unwrap_or(0);
        let right = row.iter().rposition(|c| c == "╮").unwrap_or(0);
        (left, right)
    }

    /// The panel's line starting with `reason`, as its `y`.
    fn reason_line(t: &Terminal<TestBackend>, top: u16, reason: &str) -> Option<u16> {
        let (left, _) = panel_span(t, top);
        (top + 1..top + 5).find(|&y| {
            row_text(t, y)[left + 1..]
                .concat()
                .starts_with(&format!("{reason:<15}"))
        })
    }

    fn bar_cells(t: &Terminal<TestBackend>, y: u16) -> Vec<u16> {
        (0..t.backend().buffer().area.width)
            .filter(|&x| cell(t, x, y).symbol() == "▆")
            .collect()
    }

    #[test]
    fn the_panel_is_titled_with_the_count_and_sits_at_the_bottom_of_the_right_column() {
        let m = with_dropped(0);
        let t = draw_sized(&m, &start(&m), W, H);
        let top = panel_top(&t).unwrap_or(0);
        let title = row_text(&t, top).concat();
        assert!(title.contains("44 DROPPED · top reasons"), "{title}");
        // 6 lines high: the bottom border is the row before the banners and the key bar's.
        let (left, _) = panel_span(&t, top);
        assert_eq!(
            cell(&t, left as u16, top + 5).symbol(),
            "╰",
            "{}",
            screen(&t)
        );
        // The banner and the key bar follow it.
        assert_eq!(top + 7, H - 1);
        assert!(left > 80, "right of the list: {left}");
    }

    #[test]
    fn it_lists_the_four_most_common_reasons_and_not_the_fifth() {
        let m = with_dropped(0);
        let t = draw_sized(&m, &start(&m), W, H);
        let top = panel_top(&t).unwrap_or(0);
        for reason in ["title mismatch", "sample", "too large", "virus"] {
            assert!(
                reason_line(&t, top, reason).is_some(),
                "{reason}: {}",
                screen(&t)
            );
        }
        assert!(!screen(&t).contains("extras"), "{}", screen(&t));
    }

    #[test]
    fn a_reason_wider_than_15_is_cut_with_an_ellipsis() {
        let mut m = with_dropped(0);
        m.dropped_reasons = vec![("no English audio".to_owned(), 1)];
        let t = draw_sized(&m, &start(&m), W, H);
        let top = panel_top(&t).unwrap_or(0);
        let all = (top + 1..top + 5)
            .map(|y| row_text(&t, y).concat())
            .collect::<String>();
        assert!(all.contains("no English aud…"), "{all}");
        assert!(!all.contains("no English audio"), "{all}");
    }

    #[test]
    fn the_bars_are_red_scaled_to_the_panel_and_the_count_is_dim() {
        let m = with_dropped(0);
        let t = draw_sized(&m, &start(&m), W, H);
        let top = panel_top(&t).unwrap_or(0);
        let (left, right) = panel_span(&t, top);
        // The inner width less 22 is the longest bar.
        let longest = right - left - 1 - 22;
        for (reason, n) in &REASONS[..4] {
            let y = reason_line(&t, top, reason).unwrap_or(0);
            let bar = bar_cells(&t, y);
            let want = (longest * n / 21).max(1);
            assert_eq!(bar.len(), want, "{reason}");
            assert!(bar.iter().all(|&x| cell(&t, x, y).fg == Color::Red));
            // The count follows the bar, a space between, dim.
            let after = bar.last().map_or(0, |&x| x + 1);
            let count = format!(" {n}");
            let text: String = (after..after + count.len() as u16)
                .map(|x| cell(&t, x, y).symbol().to_owned())
                .collect();
            assert_eq!(text, count, "{reason}");
            assert_eq!(cell(&t, after + 1, y).fg, Color::DarkGray, "{reason}");
        }
        let longest_bar = bar_cells(&t, reason_line(&t, top, "title mismatch").unwrap_or(0));
        assert_eq!(longest_bar.len(), longest);
    }

    #[test]
    fn the_header_counts_the_dropped_rows_in_red_even_when_there_are_none() {
        let m = with_dropped(0);
        let t = draw_sized(&m, &start(&m), W, H);
        let head = row_text(&t, 0).concat();
        assert!(head.contains("3 ranked  44 dropped  bar 1080p"), "{head}");
        let x = head
            .find("44 dropped")
            .map_or(0, |b| head[..b].chars().count());
        assert_eq!(cell(&t, x as u16, 0).fg, Color::Red);
        assert_eq!(cell(&t, x as u16 + 3, 0).fg, Color::DarkGray);
        let zero = model(Some(0));
        let t = draw_sized(&zero, &start(&zero), W, H);
        assert!(row_text(&t, 0).concat().contains("0 dropped"));
    }

    #[test]
    fn with_nothing_dropped_the_panel_says_so_dim_and_the_title_is_plain() {
        let m = model(Some(0));
        let t = draw_sized(&m, &start(&m), W, H);
        let top = panel_top(&t).unwrap_or(0);
        assert_ne!(top, 0, "{}", screen(&t));
        let title = row_text(&t, top).concat();
        assert!(
            title.contains(" DROPPED ") && !title.contains("top reasons"),
            "{title}"
        );
        let (left, _) = panel_span(&t, top);
        let line = row_text(&t, top + 1);
        let at = line
            .concat()
            .find("nothing dropped")
            .map_or(0, |b| line.concat()[..b].chars().count());
        assert!(at > left);
        assert_eq!(cell(&t, at as u16, top + 1).fg, Color::DarkGray);
    }

    #[test]
    fn d_with_nothing_dropped_is_ignored() {
        // A regression pin: it passes before the feature, since `d` is no key yet.
        let m = model(Some(0));
        assert_eq!(
            on_key(&m, &start(&m), key(KeyCode::Char('d'))),
            KeyOutcome::Ignored
        );
    }

    #[test]
    fn the_key_bar_says_d_dropped_after_w_why() {
        let m = with_dropped(0);
        let t = draw_sized(&m, &start(&m), W, H);
        let last = row_text(&t, H - 1).concat();
        assert!(last.contains("w why · d dropped · m more"), "{last}");
    }

    #[test]
    fn d_opens_the_list_in_why_s_place_with_each_name_and_its_reasons() {
        let m = with_dropped(3);
        let KeyOutcome::View(v) = on_key(&m, &start(&m), key(KeyCode::Char('d'))) else {
            panic!("d must give a view");
        };
        assert!(v.dropped_open);
        let t = draw_sized(&m, &v, W, H);
        let all = screen(&t);
        assert!(all.contains("DROPPED ROWS"), "{all}");
        assert!(
            all.lines()
                .any(|l| l.contains("dropped-row-00.mkv [sample, too large]")),
            "{all}"
        );
        assert!(!all.contains("WHY #1"), "the list takes WHY's place: {all}");
        // The DROPPED panel stays drawn under it.
        assert!(panel_top(&t).is_some(), "{all}");
        let line = all
            .lines()
            .find(|l| l.contains("[sample, too large]"))
            .unwrap_or("");
        let y = all.lines().position(|l| l == line).unwrap_or(0) as u16;
        let x = row_text(&t, y)
            .concat()
            .chars()
            .take_while(|_| true)
            .collect::<Vec<_>>();
        let bracket = x.iter().position(|c| *c == '[').unwrap_or(0) as u16;
        assert_eq!(cell(&t, bracket, y).fg, Color::DarkGray);
    }

    #[test]
    fn d_again_and_esc_close_the_list_and_esc_does_not_skip() {
        let m = with_dropped(3);
        for k in [KeyCode::Char('d'), KeyCode::Esc] {
            let KeyOutcome::View(v) = on_key(&m, &open(&m), key(k)) else {
                panic!("{k:?} with the list open must give a view");
            };
            assert!(!v.dropped_open, "{k:?}");
        }
    }

    #[test]
    fn esc_closes_the_list_then_the_steps_panel_then_the_explanation() {
        let m = with_dropped(3);
        let all = ViewState {
            dropped_open: true,
            steps_open: true,
            explaining: true,
            ..start(&m)
        };
        let KeyOutcome::View(a) = on_key(&m, &all, key(KeyCode::Esc)) else {
            panic!("Esc must give a view");
        };
        assert!(!a.dropped_open && a.steps_open && a.explaining, "{a:?}");
        let KeyOutcome::View(b) = on_key(&m, &a, key(KeyCode::Esc)) else {
            panic!("Esc must give a view");
        };
        assert!(!b.steps_open && b.explaining, "{b:?}");
        let KeyOutcome::View(c) = on_key(&m, &b, key(KeyCode::Esc)) else {
            panic!("Esc must give a view");
        };
        assert!(!c.explaining);
        assert_eq!(
            on_key(&m, &c, key(KeyCode::Esc)),
            KeyOutcome::Act(Action::Skip)
        );
    }

    #[test]
    fn d_while_explaining_closes_the_explanation_and_opens_the_list() {
        let m = with_dropped(3);
        let state = ViewState {
            explaining: true,
            scroll: 4,
            ..start(&m)
        };
        let KeyOutcome::View(v) = on_key(&m, &state, key(KeyCode::Char('d'))) else {
            panic!("d must give a view");
        };
        assert!(v.dropped_open);
        assert!(!v.explaining);
        assert_eq!(v.scroll, 0);
    }

    #[test]
    fn pgdn_and_pgup_scroll_the_list_to_its_own_limit_and_reopening_resets_it() {
        let m = with_dropped(30);
        // 140×21: the list's drawn height is 10.
        let pane = usenaut_cli::tui::shortlist::pane_height(&m, &open(&m), W, 21);
        assert_eq!(pane, 10);
        let mut state = ViewState { pane, ..open(&m) };
        for _ in 0..8 {
            let KeyOutcome::View(next) = on_key(&m, &state, key(KeyCode::PageDown)) else {
                panic!("PgDn must give a view");
            };
            state = next;
        }
        assert_eq!(state.dropped_scroll, 20);
        assert_eq!(state.scroll, 0, "the explanation's scroll is its own");
        let shown = screen(&draw_sized(&m, &state, W, 21));
        assert!(shown.contains("dropped-row-29.mkv"), "{shown}");
        assert!(!shown.contains("dropped-row-00.mkv"), "{shown}");
        let KeyOutcome::View(up) = on_key(&m, &state, key(KeyCode::PageUp)) else {
            panic!("PgUp must give a view");
        };
        assert_eq!(up.dropped_scroll, 15);
        // Close and reopen: back to the top.
        let KeyOutcome::View(closed) = on_key(&m, &state, key(KeyCode::Char('d'))) else {
            panic!("d must give a view");
        };
        let KeyOutcome::View(again) = on_key(&m, &closed, key(KeyCode::Char('d'))) else {
            panic!("d must give a view");
        };
        assert!(again.dropped_open);
        assert_eq!(again.dropped_scroll, 0);
        // A stale scroll left on a closed view is cleared on opening, too.
        let stale = ViewState {
            dropped_scroll: 7,
            ..start(&m)
        };
        let KeyOutcome::View(fresh) = on_key(&m, &stale, key(KeyCode::Char('d'))) else {
            panic!("d must give a view");
        };
        assert_eq!(fresh.dropped_scroll, 0);
    }

    #[test]
    fn a_list_shorter_than_its_pane_does_not_scroll() {
        let m = with_dropped(4);
        let state = ViewState {
            pane: 10,
            ..open(&m)
        };
        let KeyOutcome::View(next) = on_key(&m, &state, key(KeyCode::PageDown)) else {
            panic!("PgDn must give a view");
        };
        assert_eq!(next.dropped_scroll, 0);
    }

    #[test]
    fn x_asks_for_the_explanation_and_a_cursor_move_closes_the_list() {
        let m = with_dropped(3);
        assert_eq!(
            on_key(&m, &open(&m), key(KeyCode::Char('x'))),
            KeyOutcome::Act(Action::Explain(0))
        );
        assert_eq!(
            on_key(&m, &open(&m), key(KeyCode::Char('w'))),
            KeyOutcome::Act(Action::Explain(0))
        );
        let KeyOutcome::View(v) = on_key(&m, &open(&m), key(KeyCode::Char('j'))) else {
            panic!("j with the list open must give a view");
        };
        assert!(!v.dropped_open);
        assert_eq!(v.selected, 1);
        let on_two = ViewState {
            selected: 1,
            ..open(&m)
        };
        let KeyOutcome::View(v) = on_key(&m, &on_two, key(KeyCode::Up)) else {
            panic!("Up with the list open must give a view");
        };
        assert!(!v.dropped_open);
        assert_eq!(v.selected, 0);
        // More goes to the screen loop, which clears the list as it does the explanation.
        assert_eq!(
            on_key(&m, &open(&m), key(KeyCode::Char('m'))),
            KeyOutcome::Act(Action::More)
        );
    }

    #[test]
    fn a_long_name_is_cut_and_the_reasons_always_show_whole() {
        let mut m = with_dropped(1);
        m.dropped_rows = vec![dropped_row(
            &"N".repeat(90),
            &["sample", "no English audio"],
        )];
        let t = draw_sized(&m, &open(&m), W, H);
        let all = screen(&t);
        assert!(all.contains("… [sample, no English audio]"), "{all}");
        assert!(!all.contains(&"N".repeat(90)), "{all}");
    }

    #[test]
    fn the_panel_is_left_out_of_a_short_stacked_right_column_and_why_keeps_its_height() {
        let m = model(Some(0));
        let pane = usenaut_cli::tui::shortlist::pane_height;
        // Count the `│` rows under WHY's top border at column 0.
        let why_inner = |t: &Terminal<TestBackend>, height: u16| {
            let top = (2..height)
                .find(|&y| cell(t, 0, y).symbol() == "╭")
                .unwrap_or(0);
            (top + 1..height)
                .take_while(|&y| cell(t, 0, y).symbol() == "│")
                .count()
        };
        // 100×20: the right column is 9 lines, under the 11 the panel needs.
        let t = draw_sized(&m, &start(&m), 100, 20);
        assert_eq!(panel_top(&t), None, "{}", screen(&t));
        assert!(!screen(&t).contains("DROPPED"));
        assert_eq!(
            why_inner(&t, 20),
            usize::from(pane(&m, &start(&m), 100, 20))
        );
        assert_eq!(pane(&m, &start(&m), 100, 20), 7);
        // 100×30: it is drawn under WHY.
        let t = draw_sized(&m, &start(&m), 100, 30);
        let top = panel_top(&t).unwrap_or(0);
        assert_ne!(top, 0, "{}", screen(&t));
        let why = (2..30)
            .find(|&y| cell(&t, 0, y).symbol() == "╭")
            .unwrap_or(0);
        assert!(top > why + 3, "{top} under WHY at {why}");
        assert_eq!(
            why_inner(&t, 30),
            usize::from(pane(&m, &start(&m), 100, 30))
        );
        assert_eq!(pane(&m, &start(&m), 100, 30), 6);
    }

    #[test]
    fn a_rare_reason_still_gets_a_one_cell_bar() {
        let mut m = with_dropped(0);
        m.dropped_reasons = vec![("common".to_owned(), 500), ("rare".to_owned(), 1)];
        let t = draw_sized(&m, &start(&m), W, H);
        let top = panel_top(&t).unwrap_or(0);
        let y = reason_line(&t, top, "rare").unwrap_or(0);
        assert_eq!(bar_cells(&t, y).len(), 1);
    }

    #[test]
    fn the_panel_needs_exactly_the_room_for_its_6_lines_and_3_inner_lines_of_why() {
        let m = model(Some(0));
        let pane = usenaut_cli::tui::shortlist::pane_height;
        // 140 wide: the header, one banner and the key bar leave `height - 3` for the column.
        let t = draw_sized(&m, &start(&m), W, 14);
        assert!(panel_top(&t).is_some(), "11 lines hold it: {}", screen(&t));
        assert_eq!(pane(&m, &start(&m), W, 14), 3);
        let t = draw_sized(&m, &start(&m), W, 13);
        assert_eq!(panel_top(&t), None, "10 lines do not: {}", screen(&t));
        assert_eq!(pane(&m, &start(&m), W, 13), 8);
    }

    #[test]
    fn a_scroll_left_past_the_end_is_clamped_when_the_list_is_drawn() {
        let m = with_dropped(30);
        let state = ViewState {
            dropped_scroll: 20,
            ..open(&m)
        };
        let short = screen(&draw_sized(&m, &state, W, 21));
        assert!(short.contains("dropped-row-29.mkv"), "{short}");
        // Taller: 13 rows fit, so the list shows rows 17 to 29 and no blank line under them.
        let t = draw_sized(&m, &state, W, 24);
        let all = screen(&t);
        let last = all
            .lines()
            .position(|l| l.contains("dropped-row-29.mkv"))
            .unwrap_or(0) as u16;
        let first = all
            .lines()
            .position(|l| l.contains("dropped-row-17.mkv"))
            .unwrap_or(0);
        assert!(first > 0, "{all}");
        let right = row_text(&t, last)
            .iter()
            .rposition(|c| c == "│")
            .unwrap_or(0);
        assert_eq!(cell(&t, right as u16 - 1, last + 1).symbol(), "─", "{all}");
        assert!(!all.contains("dropped-row-16.mkv"), "{all}");
    }

    /// A string with a bidi override, which ratatui keeps and a terminal would act on.
    fn bidi(marker: &str) -> String {
        format!("{}\u{202e}{}", &marker[..2], &marker[2..])
    }

    #[test]
    fn a_bidi_override_in_a_reason_is_drawn_as_a_question_mark() {
        let mut m = with_dropped(0);
        m.dropped_reasons = vec![(bidi("rs1"), 2)];
        let t = draw_sized(&m, &start(&m), W, H);
        let all = screen(&t);
        assert!(!all.contains('\u{202e}'), "{all}");
        assert!(all.contains("rs?1"), "{all}");
    }

    #[test]
    fn a_bidi_override_in_a_dropped_name_or_reason_is_drawn_as_a_question_mark() {
        let mut m = with_dropped(0);
        m.dropped_rows = vec![dropped_row(&bidi("nm1"), &[&bidi("rs2")])];
        let t = draw_sized(&m, &open(&m), W, H);
        let all = screen(&t);
        assert!(!all.contains('\u{202e}'), "{all}");
        assert!(all.contains("nm?1 [rs?2]"), "{all}");
    }
}
