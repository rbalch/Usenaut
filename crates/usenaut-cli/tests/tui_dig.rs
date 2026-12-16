//! Acceptance tests for TL-03: the dig screen, drawn from the title ladder's reports, and the
//! keys that open and close it. The steps-panel tests TP-04 had in `tui.rs` live here, redrawn.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Cell;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Color;
use usenaut_cli::tui::dig::render_dig;
use usenaut_cli::tui::shortlist::{KeyOutcome, ViewState, on_key, render};
use usenaut_cli::tui::{DigModel, RowView, RungState, RungView, ShortlistModel};
use usenaut_core::get::Action;
use usenaut_core::ladder::{Provenance, RescueCounts, StepReport};
use usenaut_core::prefs::Bar;
use usenaut_core::rank::BarReport;

const W: u16 = 140;
const H: u16 = 38;
/// The right column's left edge at 140 columns: the 36-column telemetry panel.
const SIDE: u16 = W - 36;
/// The rail's width.
const RAIL: u16 = 16;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn term(w: u16, h: u16, draw: impl Fn(&mut ratatui::Frame)) -> Terminal<TestBackend> {
    let mut terminal = match Terminal::new(TestBackend::new(w, h)) {
        Ok(t) => t,
        Err(e) => panic!("no terminal: {e}"),
    };
    if let Err(e) = terminal.draw(|f| draw(f)) {
        panic!("draw failed: {e}");
    }
    terminal
}

fn cell(t: &Terminal<TestBackend>, x: u16, y: u16) -> Cell {
    t.backend().buffer()[(x, y)].clone()
}

/// Row `y` as one string per cell.
fn row(t: &Terminal<TestBackend>, y: u16) -> Vec<String> {
    let w = t.backend().buffer().area.width;
    (0..w).map(|x| cell(t, x, y).symbol().to_owned()).collect()
}

/// Cells `from..to` of rows `ys`, joined, a newline between rows.
fn region(t: &Terminal<TestBackend>, ys: std::ops::Range<u16>, from: u16, to: u16) -> String {
    ys.map(|y| row(t, y)[usize::from(from)..usize::from(to)].concat())
        .collect::<Vec<_>>()
        .join("\n")
}

fn all(t: &Terminal<TestBackend>) -> String {
    let h = t.backend().buffer().area.height;
    let w = t.backend().buffer().area.width;
    region(t, 0..h, 0, w)
}

/// Where `needle` starts in cells, within columns `from..to`, searching every row.
fn find(t: &Terminal<TestBackend>, needle: &str, from: u16, to: u16) -> Option<(u16, u16)> {
    let h = t.backend().buffer().area.height;
    for y in 0..h {
        let cells = row(t, y);
        let text: Vec<&str> = cells[usize::from(from)..usize::from(to)]
            .iter()
            .map(String::as_str)
            .collect();
        let line = text.concat();
        if let Some(at) = line.find(needle) {
            let x = line[..at].chars().count();
            return Some((from + u16::try_from(x).unwrap_or(0), y));
        }
    }
    None
}

fn at(t: &Terminal<TestBackend>, needle: &str, from: u16, to: u16) -> (u16, u16) {
    match find(t, needle, from, to) {
        Some(p) => p,
        None => panic!("no {needle:?} in columns {from}..{to}:\n{}", all(t)),
    }
}

/// The card whose title row holds `title`: its top-left `╭` and the row of its `╰`.
fn card(t: &Terminal<TestBackend>, title: &str, from: u16, to: u16) -> (u16, u16, u16) {
    let (tx, y0) = at(t, title, from, to);
    let cells = row(t, y0);
    let x0 = (from..=tx)
        .rev()
        .find(|&x| cells[usize::from(x)] == "╭")
        .unwrap_or_else(|| panic!("no ╭ before {title:?}"));
    let y1 = (y0 + 1..t.backend().buffer().area.height)
        .find(|&y| row(t, y)[usize::from(x0)] == "╰")
        .unwrap_or_else(|| panic!("card {title:?} has no bottom"));
    (x0, y0, y1)
}

fn q(text: &str, new: usize, met: usize) -> (String, usize, usize) {
    (text.to_owned(), new, met)
}

fn rung(id: &str, depth: &str, state: RungState, queries: Vec<(String, usize, usize)>) -> RungView {
    RungView {
        id: id.to_owned(),
        depth: depth.to_owned(),
        state,
        queries,
        rescue: None,
    }
}

/// The Transformers climb of the sketch: step 1 empty, 2a struck, 2b and 3 not needed.
fn climb() -> DigModel {
    DigModel {
        rungs: vec![
            rung(
                "1",
                "0 m",
                RungState::Ran,
                vec![q("transformers revenge of the fallen", 0, 0)],
            ),
            rung(
                "2a",
                "−1 km",
                RungState::Struck,
                vec![
                    q("transformers 2 2009", 4, 1),
                    q("transformers 2 revenge of the fallen 2009", 0, 0),
                    q("transformers ii revenge of the fallen 2009", 0, 0),
                    q("transformers 2009", 0, 0),
                ],
            ),
            rung("2b", "−2 km", RungState::NotNeeded, Vec::new()),
            rung("3", "−5 km", RungState::NotNeeded, Vec::new()),
        ],
        queries: 5,
        ranked: 4,
        dropped: 297,
        met: 1,
        bar: "1080p".to_owned(),
        good_4k: 0,
        surfaced: Some((
            "Transformers 2 - Die Rache.mp4".to_owned(),
            37,
            "1080p · h264 · 4.2 GiB".to_owned(),
        )),
    }
}

fn row_view(number: usize) -> RowView {
    RowView {
        number,
        score: 37,
        name: format!("Transformers.2.{number}.mp4"),
        resolution: "1080p".to_owned(),
        codec: "h264".to_owned(),
        source: "-".to_owned(),
        group: "-".to_owned(),
        size: "4.2 GiB".to_owned(),
        grade: "1080p".to_owned(),
        reason: None,
        suspicious: None,
        found_by: None,
        breakdown: Vec::new(),
        parts: Vec::new(),
        size_bytes: 4_200_000_000,
        meets_bar: true,
        preselected: number == 1,
    }
}

fn shortlist(dig: DigModel) -> ShortlistModel {
    ShortlistModel {
        rows: vec![row_view(1), row_view(2)],
        preselected: Some(0),
        banners: Vec::new(),
        report: Vec::new(),
        status: None,
        thinking: None,
        command: "get \"transformers revenge of the fallen\"".to_owned(),
        bar: "1080p".to_owned(),
        met: 1,
        of: 4,
        good_4k: 0,
        dropped: 297,
        dropped_reasons: vec![("too small".to_owned(), 297)],
        dropped_rows: Vec::new(),
        dig,
    }
}

fn draw(dig: DigModel, w: u16, h: u16) -> Terminal<TestBackend> {
    let m = shortlist(dig);
    term(w, h, |f| render_dig(f, &m))
}

fn screen() -> Terminal<TestBackend> {
    draw(climb(), W, H)
}

/// A string with a bidi override, which ratatui keeps and a terminal would act on.
fn bidi(marker: &str) -> String {
    format!("{}\u{202e}{}", &marker[..2], &marker[2..])
}

// ---- the screen ----

#[test]
fn the_rail_holds_the_nodes_in_ladder_order_with_the_struck_one_filled() {
    let t = screen();
    let rail: Vec<(u16, String)> = (0..H)
        .map(|y| (y, region(&t, y..y + 1, 0, RAIL).trim().to_owned()))
        .filter(|(_, s)| s.contains('◯') || s.contains('◉'))
        .collect();
    let nodes: Vec<&str> = rail.iter().map(|(_, s)| s.as_str()).collect();
    assert_eq!(
        nodes,
        ["0 m ◯ 1", "−1 km ◉ 2a", "−2 km ◯ 2b", "−5 km ◯ 3"],
        "{}",
        all(&t)
    );
    assert!(rail.windows(2).all(|w| w[0].0 < w[1].0), "{rail:?}");
}

#[test]
fn the_rail_is_green_down_to_the_struck_rung_and_dim_below_it() {
    let t = screen();
    let (nx, y1) = at(&t, "◯", 0, RAIL);
    let (_, y2a) = at(&t, "◉", 0, RAIL);
    let (_, y2b) = at(&t, "−2 km", 0, RAIL);
    assert!(
        y2a > y1 + 1 && y2b > y2a + 1,
        "rungs are apart: {y1} {y2a} {y2b}"
    );
    for y in y1 + 1..y2a {
        let c = cell(&t, nx, y);
        assert_eq!((c.symbol(), c.fg), ("┃", Color::Green), "above 2a, row {y}");
    }
    for y in y2a + 1..y2b {
        let c = cell(&t, nx, y);
        assert_eq!(
            (c.symbol(), c.fg),
            ("┃", Color::DarkGray),
            "below 2a, row {y}"
        );
    }
}

#[test]
fn the_struck_card_is_titled_struck_and_has_a_green_border_the_rest_dim() {
    let t = screen();
    let (x0, y0, y1) = card(&t, "STEP 2a · TMDB's other titles · STRUCK", RAIL, SIDE);
    for (x, y) in [(x0, y0), (x0, y1), (x0, y0 + 1), (SIDE - 1, y0 + 1)] {
        assert_eq!(cell(&t, x, y).fg, Color::Green, "border at {x},{y}");
    }
    let (x1, y1_0, _) = card(&t, "STEP 1 · your words", RAIL, SIDE);
    assert_eq!(cell(&t, x1, y1_0).fg, Color::DarkGray);
    let (x2, y2_0, _) = card(&t, "STEP 2b · LLM phrases", RAIL, SIDE);
    assert_eq!(cell(&t, x2, y2_0).fg, Color::DarkGray);
    let (x3, y3_0, _) = card(&t, "STEP 3 · RAR sets", RAIL, SIDE);
    assert_eq!(cell(&t, x3, y3_0).fg, Color::DarkGray);
    let text = region(&t, 0..H, RAIL, SIDE);
    assert_eq!(text.matches("STRUCK").count(), 1, "{text}");
}

#[test]
fn the_struck_card_lists_its_queries_and_what_each_added() {
    let t = screen();
    let (x0, y0, y1) = card(&t, "STEP 2a · TMDB's other titles · STRUCK", RAIL, SIDE);
    let body = region(&t, y0 + 1..y1, x0, SIDE);
    assert!(body.contains("\"transformers 2 2009\""), "{body}");
    assert!(body.contains("4 new · 1 meets ✔"), "{body}");
    for want in [
        "\"transformers 2 revenge of the fallen 2009\"",
        "\"transformers ii revenge of the fallen 2009\"",
        "\"transformers 2009\"",
    ] {
        assert!(body.contains(want), "{want}: {body}");
    }
    assert_eq!(body.matches("0 new").count(), 3, "{body}");
    let (mx, my) = at(&t, "4 new", x0, SIDE);
    for dx in 0.."4 new · 1 meets ✔".chars().count() as u16 {
        assert_eq!(cell(&t, mx + dx, my).fg, Color::Green, "met cell {dx}");
    }
    let (zx, zy) = at(&t, "0 new", x0, SIDE);
    assert_eq!(cell(&t, zx, zy).fg, Color::DarkGray);
}

#[test]
fn a_query_that_added_rows_but_met_nothing_reads_n_new_in_the_plain_colour() {
    let mut d = climb();
    d.rungs[0].queries = vec![q("plain words", 3, 0)];
    let t = draw(d, W, H);
    let (x0, y0, y1) = card(&t, "STEP 1 · your words", RAIL, SIDE);
    let body = region(&t, y0 + 1..y1, x0, SIDE);
    assert!(body.contains("3 new") && !body.contains("meets"), "{body}");
    let (x, y) = at(&t, "3 new", x0, SIDE);
    assert_ne!(cell(&t, x, y).fg, Color::Green);
    assert_ne!(cell(&t, x, y).fg, Color::DarkGray);
}

#[test]
fn step_one_holds_its_query_with_zero_new_dim() {
    let t = screen();
    let (x0, y0, y1) = card(&t, "STEP 1 · your words", RAIL, SIDE);
    let body = region(&t, y0 + 1..y1, x0, SIDE);
    assert!(
        body.contains("\"transformers revenge of the fallen\"") && body.contains("0 new"),
        "{body}"
    );
    let (x, y) = at(&t, "0 new", x0, SIDE);
    assert_eq!(cell(&t, x, y).fg, Color::DarkGray);
}

#[test]
fn a_rung_with_no_report_says_not_needed_dim_in_its_own_card() {
    let t = screen();
    for title in ["STEP 2b · LLM phrases", "STEP 3 · RAR sets"] {
        let (x0, y0, y1) = card(&t, title, RAIL, SIDE);
        let body = region(&t, y0 + 1..y1, x0, SIDE);
        assert!(body.contains("not needed"), "{title}: {body}");
        let (x, y) = at(&t, "not needed", x0, SIDE);
        assert_eq!(cell(&t, x, y).fg, Color::DarkGray, "{title}");
    }
}

#[test]
fn a_skipped_rung_says_why_and_the_rescue_rung_reads_its_counts() {
    let mut d = climb();
    d.rungs[2] = rung(
        "2b",
        "−2 km",
        RungState::Skipped("llm unreachable".to_owned()),
        Vec::new(),
    );
    d.rungs.insert(
        2,
        RungView {
            rescue: Some((12, 3)),
            ..rung("r", "−1.5 km", RungState::Ran, Vec::new())
        },
    );
    let t = draw(d, W, H);
    let (x0, y0, y1) = card(&t, "STEP 2b · LLM phrases", RAIL, SIDE);
    let body = region(&t, y0 + 1..y1, x0, SIDE);
    assert!(body.contains("skipped: llm unreachable"), "{body}");
    let (x0, y0, y1) = card(&t, "STEP r · name rescue", RAIL, SIDE);
    let body = region(&t, y0 + 1..y1, x0, SIDE);
    assert!(body.contains("read 12 · changed 3"), "{body}");
    let ids: Vec<String> = (0..H)
        .map(|y| region(&t, y..y + 1, 0, RAIL))
        .filter(|s| s.contains('◯') || s.contains('◉'))
        .map(|s| s.split_whitespace().last().unwrap_or("").to_owned())
        .collect();
    assert_eq!(ids, ["1", "2a", "r", "2b", "3"]);
    assert!(region(&t, 0..H, 0, RAIL).contains("−1.5 km"));
}

#[test]
fn the_telemetry_panel_holds_each_count_in_its_own_line_and_colour() {
    let t = screen();
    let (x0, y0, y1) = card(&t, "TELEMETRY", SIDE, W);
    assert_eq!(x0, SIDE);
    let line = |label: &str| {
        let (x, y) = at(&t, label, SIDE, W);
        assert!(y > y0 && y < y1, "{label} is inside the panel");
        (x, y, region(&t, y..y + 1, x, W))
    };
    let (x, y, text) = line("queries fired");
    assert!(text.trim_end_matches([' ', '│']).ends_with('5'), "{text}");
    assert_eq!(cell(&t, x, y).fg, Color::DarkGray);
    let (_, _, text) = line("rows ranked");
    assert!(text.trim_end_matches([' ', '│']).ends_with('4'), "{text}");
    let (x, y, text) = line("rows dropped");
    assert!(text.contains("297"), "{text}");
    let (vx, vy) = at(&t, "297", x, W);
    assert_eq!((vy, cell(&t, vx, vy).fg), (y, Color::Red));
    let (x, y, text) = line("meets 1080p");
    assert!(text.trim_end_matches([' ', '│']).ends_with('1'), "{text}");
    let last = x + 22;
    assert_eq!(cell(&t, last, y).fg, Color::Green);
    let (x, y, text) = line("good 4K");
    assert!(text.contains("none"), "{text}");
    assert_eq!(cell(&t, x + 22, y).fg, Color::DarkGray);
}

#[test]
fn good_4k_shows_its_count_when_there_is_any() {
    let mut d = climb();
    d.good_4k = 3;
    let t = draw(d, W, H);
    let (x, y) = at(&t, "good 4K", SIDE, W);
    let text = region(&t, y..y + 1, x, W);
    assert!(text.contains('3') && !text.contains("none"), "{text}");
}

#[test]
fn the_surfaced_card_has_a_green_border_the_score_the_name_and_the_facts() {
    let t = screen();
    let (x0, y0, y1) = card(&t, "SURFACED ★ 37", SIDE, W);
    assert_eq!(x0, SIDE);
    assert_eq!(cell(&t, x0, y0).fg, Color::Green);
    let body = region(&t, y0 + 1..y1, x0, W);
    assert!(body.contains("Transformers 2 - Die Rache.mp4"), "{body}");
    assert!(body.contains("1080p · h264 · 4.2 GiB"), "{body}");
    let (_, tele_top, tele_bottom) = card(&t, "TELEMETRY", SIDE, W);
    assert!(
        tele_top < y0 && tele_bottom < y0,
        "SURFACED is under TELEMETRY"
    );
}

#[test]
fn with_nothing_surfaced_the_card_is_dim_and_says_so() {
    let mut d = climb();
    d.surfaced = None;
    let t = draw(d, W, H);
    let (x0, y0, y1) = card(&t, "SURFACED", SIDE, W);
    assert_eq!(cell(&t, x0, y0).fg, Color::DarkGray);
    assert!(region(&t, y0..y0 + 1, x0, W).find('★').is_none());
    assert!(
        region(&t, y0 + 1..y1, x0, W).contains("nothing surfaced"),
        "{}",
        all(&t)
    );
}

#[test]
fn the_header_names_the_rung_that_struck() {
    let t = screen();
    let head = row(&t, 0).concat();
    assert!(
        head.contains("get \"transformers revenge of the fallen\""),
        "{head}"
    );
    assert!(head.trim_end().ends_with("dug to step 2a"), "{head}");

    let mut d = climb();
    d.rungs[0].state = RungState::Struck;
    d.rungs[1].state = RungState::NotNeeded;
    let head = row(&draw(d, W, H), 0).concat();
    assert!(head.trim_end().ends_with("found at step 1"), "{head}");
    assert!(!head.contains("dug to"), "{head}");

    let mut d = climb();
    d.rungs[1].state = RungState::Ran;
    let head = row(&draw(d, W, H), 0).concat();
    assert!(
        !head.contains("dug to") && !head.contains("found at"),
        "{head}"
    );
}

#[test]
fn the_key_bar_offers_back_and_quit() {
    let t = screen();
    assert!(row(&t, H - 1).concat().contains("t back · q quit"));
}

#[test]
fn a_search_with_no_ladder_says_so_beside_the_telemetry() {
    let mut d = climb();
    d.rungs.clear();
    let t = draw(d, W, H);
    let text = all(&t);
    assert!(
        text.contains("the title ladder did not run for this search"),
        "{text}"
    );
    assert!(!text.contains("STEP 1") && !text.contains("◯") && !text.contains("◉"));
    let (x, _, _) = card(&t, "TELEMETRY", SIDE, W);
    assert_eq!(x, SIDE);
    let (px, _) = at(&t, "the title ladder did not run", 0, SIDE);
    assert!(px < SIDE);
    let head = row(&t, 0).concat();
    assert!(
        !head.contains("dug to") && !head.contains("found at"),
        "{head}"
    );
}

#[test]
fn a_no_dig_climb_draws_step_one_and_leaves_the_rest_not_needed() {
    let d = DigModel::build(
        &[report("1", Some("dune part two"), 5, 2)],
        None,
        &bars(5, 2),
        0,
        None,
    );
    let t = draw(d, W, H);
    let text = all(&t);
    assert_eq!(text.matches("not needed").count(), 3, "{text}");
    assert!(text.contains("\"dune part two\"") && text.contains("5 new · 2 meets ✔"));
    assert!(
        !text.contains("did not run") && !text.contains("STRUCK"),
        "{text}"
    );
    assert!(text.contains("nothing surfaced"));
}

#[test]
fn a_tiny_terminal_draws_without_panicking() {
    for (w, h) in [(80, 24), (40, 10), (20, 3), (5, 2), (1, 1)] {
        let _ = draw(climb(), w, h);
        let mut d = climb();
        d.rungs.clear();
        let _ = draw(d, w, h);
    }
}

// ---- text from the model is data ----

#[test]
fn a_bidi_override_in_a_query_the_reason_or_the_command_is_drawn_as_a_question_mark() {
    let mut d = climb();
    d.rungs[1].queries[0].0 = bidi("qa1");
    d.rungs[0].queries[0].0 = bidi("qb1");
    d.rungs[2] = rung("2b", "−2 km", RungState::Skipped(bidi("sk1")), Vec::new());
    let mut m = shortlist(d);
    m.command = format!("get \"{}\"", bidi("cm1"));
    let t = term(W, H, |f| render_dig(f, &m));
    assert!(!all(&t).contains('\u{202e}'), "{}", all(&t));
    assert!(row(&t, 0).concat().contains("get \"cm?1\""));
    let (x0, y0, y1) = card(&t, "STEP 2a", RAIL, SIDE);
    assert!(region(&t, y0 + 1..y1, x0, SIDE).contains("\"qa?1\""));
    let (x0, y0, y1) = card(&t, "STEP 1", RAIL, SIDE);
    assert!(region(&t, y0 + 1..y1, x0, SIDE).contains("\"qb?1\""));
    let (x0, y0, y1) = card(&t, "STEP 2b", RAIL, SIDE);
    assert!(region(&t, y0 + 1..y1, x0, SIDE).contains("skipped: sk?1"));
}

#[test]
fn a_bidi_override_in_the_telemetry_the_surfaced_card_or_a_rung_label_is_drawn_as_a_question_mark()
{
    let mut d = climb();
    d.bar = bidi("ba1");
    d.surfaced = Some((bidi("nm1"), 37, bidi("ft1")));
    d.rungs[1].id = "2\u{202e}a".to_owned();
    d.rungs[1].depth = bidi("dp1");
    let t = draw(d, W, H);
    assert!(!all(&t).contains('\u{202e}'), "{}", all(&t));
    let (_, y0, y1) = card(&t, "TELEMETRY", SIDE, W);
    assert!(region(&t, y0..y1, SIDE, W).contains("meets ba?1"));
    let (_, y0, y1) = card(&t, "SURFACED", SIDE, W);
    let body = region(&t, y0..y1, SIDE, W);
    assert!(body.contains("nm?1") && body.contains("ft?1"), "{body}");
    let rail = region(&t, 0..H, 0, RAIL);
    assert!(rail.contains("dp?1") && rail.contains("2?a"), "{rail}");
    assert!(region(&t, 0..H, RAIL, SIDE).contains("STEP 2?a"));
    let head = row(&t, 0).concat();
    assert!(head.trim_end().ends_with("dug to step 2?a"), "{head}");
}

// ---- keys ----

fn state() -> ViewState {
    ViewState::default()
}

fn full(m: &ShortlistModel, s: &ViewState) -> String {
    all(&term(W, H, |f| render(f, m, s)))
}

#[test]
fn t_opens_the_dig_in_place_of_the_shortlist_and_t_or_esc_closes_it() {
    let m = shortlist(climb());
    let KeyOutcome::View(open) = on_key(&m, &state(), key(KeyCode::Char('t'))) else {
        panic!("t must give a view");
    };
    assert!(open.steps_open);
    let text = full(&m, &open);
    assert!(
        text.contains("TELEMETRY") && !text.contains("SHORTLIST"),
        "{text}"
    );
    assert!(full(&m, &state()).contains("SHORTLIST"));
    for k in [KeyCode::Char('t'), KeyCode::Esc] {
        let KeyOutcome::View(shut) = on_key(&m, &open, key(k)) else {
            panic!("{k:?} with the dig open must give a view, not a skip");
        };
        assert!(!shut.steps_open, "{k:?}");
        let text = full(&m, &shut);
        assert!(
            text.contains("SHORTLIST") && !text.contains("TELEMETRY"),
            "{k:?}"
        );
    }
}

#[test]
fn q_and_s_still_skip_with_the_dig_open() {
    let m = shortlist(climb());
    let open = ViewState {
        steps_open: true,
        ..state()
    };
    for c in ['q', 's'] {
        assert_eq!(
            on_key(&m, &open, key(KeyCode::Char(c))),
            KeyOutcome::Act(Action::Skip),
            "{c}"
        );
    }
}

#[test]
fn every_other_key_is_ignored_while_the_dig_shows() {
    let m = shortlist(climb());
    let open = ViewState {
        steps_open: true,
        ..state()
    };
    let keys = [
        KeyCode::Char('1'),
        KeyCode::Char('2'),
        KeyCode::Enter,
        KeyCode::Char('m'),
        KeyCode::Char('x'),
        KeyCode::Char('w'),
        KeyCode::Char('d'),
        KeyCode::Char('/'),
        KeyCode::Char('r'),
        KeyCode::Char('j'),
        KeyCode::Char('k'),
        KeyCode::Down,
        KeyCode::Up,
        KeyCode::PageDown,
        KeyCode::PageUp,
    ];
    for k in keys {
        assert_eq!(on_key(&m, &open, key(k)), KeyOutcome::Ignored, "{k:?}");
    }
}

#[test]
fn esc_closes_the_dig_first_and_leaves_the_dropped_list_open() {
    let m = shortlist(climb());
    let both = ViewState {
        steps_open: true,
        dropped_open: true,
        dropped_scroll: 2,
        ..state()
    };
    let KeyOutcome::View(v) = on_key(&m, &both, key(KeyCode::Esc)) else {
        panic!("Esc must give a view");
    };
    assert!(
        !v.steps_open && v.dropped_open && v.dropped_scroll == 2,
        "{v:?}"
    );
}

// ---- the model ----

fn report(step: &str, query: Option<&str>, new_rows: usize, met: usize) -> StepReport {
    StepReport {
        step: step.to_owned(),
        query: query.map(str::to_owned),
        new_rows,
        met,
        skipped: None,
        rescue: None,
    }
}

fn bars(of: usize, met: usize) -> BarReport {
    BarReport {
        bar: Bar::P1080,
        met,
        of,
        good_4k: Vec::new(),
    }
}

fn transformers() -> Vec<StepReport> {
    vec![
        report("1", Some("transformers revenge of the fallen"), 0, 0),
        report("2a", Some("transformers 2 2009"), 4, 1),
        report(
            "2a",
            Some("transformers 2 revenge of the fallen 2009"),
            0,
            0,
        ),
        report(
            "2a",
            Some("transformers ii revenge of the fallen 2009"),
            0,
            0,
        ),
        report("2a", Some("transformers 2009"), 0, 0),
    ]
}

fn struck_2a() -> Provenance {
    Provenance::TmdbAlternative("transformers 2 2009".into())
}

fn ids(d: &DigModel) -> Vec<&str> {
    d.rungs.iter().map(|r| r.id.as_str()).collect()
}

#[test]
fn the_transformers_reports_build_the_climb_of_the_sketch() {
    let struck = struck_2a();
    let surfaced = Some((
        "Die Rache.mp4".to_owned(),
        37,
        "1080p · h264 · 4.2 GiB".to_owned(),
    ));
    let d = DigModel::build(
        &transformers(),
        Some(&struck),
        &bars(4, 1),
        297,
        surfaced.clone(),
    );
    assert_eq!(ids(&d), ["1", "2a", "2b", "3"]);
    let state = |i: usize| d.rungs[i].state.clone();
    assert_eq!(state(0), RungState::Ran);
    assert_eq!(state(1), RungState::Struck);
    assert_eq!(state(2), RungState::NotNeeded);
    assert_eq!(state(3), RungState::NotNeeded);
    assert_eq!(
        d.rungs[0].queries,
        vec![q("transformers revenge of the fallen", 0, 0)]
    );
    assert_eq!(d.rungs[1].queries.len(), 4);
    assert_eq!(d.rungs[1].queries[0], q("transformers 2 2009", 4, 1));
    assert_eq!(d.rungs[1].queries[3], q("transformers 2009", 0, 0));
    assert!(d.rungs[2].queries.is_empty() && d.rungs[3].queries.is_empty());
    assert_eq!(d.queries, 5);
    assert_eq!((d.ranked, d.met, d.dropped, d.good_4k), (4, 1, 297, 0));
    assert_eq!(d.bar, "1080p");
    assert_eq!(d.surfaced, surfaced);
}

#[test]
fn each_rung_has_its_fixed_depth() {
    let reports = [
        report("1", Some("a"), 1, 0),
        report("2a", Some("b"), 1, 0),
        report("r", None, 0, 0),
        report("2b", Some("c"), 1, 0),
        report("3", Some("d"), 1, 0),
    ];
    let mut reports = reports.to_vec();
    reports[2].rescue = Some(RescueCounts {
        read: 1,
        changed: 1,
    });
    let d = DigModel::build(&reports, None, &bars(1, 0), 0, None);
    let depth: Vec<(&str, &str)> = d
        .rungs
        .iter()
        .map(|r| (r.id.as_str(), r.depth.as_str()))
        .collect();
    assert_eq!(
        depth,
        [
            ("1", "0 m"),
            ("2a", "−1 km"),
            ("r", "−1.5 km"),
            ("2b", "−2 km"),
            ("3", "−5 km")
        ]
    );
}

#[test]
fn a_rescue_report_adds_rung_r_between_2a_and_2b_and_is_not_a_query() {
    // Core's own report has no query; a report that did carry one is still no query.
    for query in [None, Some("names read")] {
        let mut reports = transformers();
        reports.push(StepReport {
            rescue: Some(RescueCounts {
                read: 12,
                changed: 3,
            }),
            ..report("r", query, 0, 0)
        });
        let struck = struck_2a();
        let d = DigModel::build(&reports, Some(&struck), &bars(4, 1), 0, None);
        assert_eq!(ids(&d), ["1", "2a", "r", "2b", "3"], "{query:?}");
        assert_eq!(d.rungs[2].rescue, Some((12, 3)), "{query:?}");
        assert!(d.rungs[2].queries.is_empty(), "{query:?}");
        assert_eq!(d.rungs[2].state, RungState::Ran, "{query:?}");
        assert_eq!(d.queries, 5, "{query:?}");
        assert_eq!(d.rungs[1].rescue, None, "{query:?}");
    }
}

#[test]
fn no_rung_r_without_a_rescue_report() {
    let d = DigModel::build(&transformers(), None, &bars(4, 1), 0, None);
    assert!(!ids(&d).contains(&"r"));
}

#[test]
fn a_provenance_maps_to_its_rung() {
    let archive = Provenance::Archive {
        queries: vec![("x".to_owned(), false)],
    };
    let cases = [
        (Provenance::Title("t".into()), "1"),
        (Provenance::TmdbAlternative("t".into()), "2a"),
        (Provenance::Rule("t".into()), "2a"),
        (Provenance::LlmPhrase("t".into()), "2b"),
        (archive, "3"),
    ];
    let reports = [
        report("1", Some("a"), 1, 0),
        report("2a", Some("b"), 1, 0),
        report("2b", Some("c"), 1, 0),
        report("3", Some("d"), 1, 0),
    ];
    for (provenance, want) in cases {
        let d = DigModel::build(&reports, Some(&provenance), &bars(1, 1), 0, None);
        let struck: Vec<&str> = d
            .rungs
            .iter()
            .filter(|r| r.state == RungState::Struck)
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(struck, [want], "{provenance:?}");
        let ran = d.rungs.iter().filter(|r| r.state == RungState::Ran).count();
        assert_eq!(ran, 3, "{provenance:?}");
    }
}

#[test]
fn with_no_struck_rung_none_is_struck() {
    let d = DigModel::build(&transformers(), None, &bars(4, 1), 0, None);
    assert!(d.rungs.iter().all(|r| r.state != RungState::Struck));
    assert_eq!(d.rungs[1].state, RungState::Ran);
}

#[test]
fn a_skipped_report_makes_a_skipped_rung_that_is_no_query() {
    let mut reports = vec![report("1", Some("a"), 0, 0)];
    reports.push(StepReport {
        skipped: Some("llm unreachable".to_owned()),
        ..report("2b", None, 0, 0)
    });
    let d = DigModel::build(&reports, None, &bars(0, 0), 0, None);
    assert_eq!(ids(&d), ["1", "2a", "2b", "3"]);
    assert_eq!(
        d.rungs[2].state,
        RungState::Skipped("llm unreachable".to_owned())
    );
    assert_eq!(d.rungs[1].state, RungState::NotNeeded);
    assert_eq!(d.queries, 1);
}

#[test]
fn only_step_one_leaves_the_other_rungs_not_needed() {
    let reports = [report("1", Some("dune part two"), 5, 2)];
    let d = DigModel::build(&reports, None, &bars(5, 2), 1, None);
    assert_eq!(ids(&d), ["1", "2a", "2b", "3"]);
    assert_eq!(d.rungs[0].state, RungState::Ran);
    assert!(d.rungs[1..].iter().all(|r| r.state == RungState::NotNeeded));
    assert_eq!((d.queries, d.ranked, d.met, d.dropped), (1, 5, 2, 1));
}

#[test]
fn no_reports_build_no_rungs_and_the_screen_says_the_ladder_did_not_run() {
    let d = DigModel::build(&[], None, &bars(7, 2), 3, None);
    assert!(d.rungs.is_empty());
    assert_eq!((d.queries, d.ranked, d.met, d.dropped), (0, 7, 2, 3));
    let text = all(&draw(d, W, H));
    assert!(
        text.contains("the title ladder did not run for this search"),
        "{text}"
    );
}

#[test]
fn the_telemetry_counts_come_from_the_bar_report() {
    let report = BarReport {
        bar: Bar::P2160,
        met: 2,
        of: 9,
        good_4k: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
    };
    let d = DigModel::build(&transformers(), None, &report, 11, None);
    assert_eq!((d.ranked, d.met, d.dropped, d.good_4k), (9, 2, 11, 3));
    assert_eq!(d.bar, "2160p");
    assert_eq!(d.surfaced, None);
}

// ---- the numbers of the layout, pinned on both sides ----

#[test]
fn the_columns_and_the_panels_have_the_sizes_of_the_sketch() {
    let t = screen();
    let (nx, _) = at(&t, "◯", 0, RAIL);
    assert_eq!(nx, 8, "the node sits after a 7-cell depth and a space");
    let (x1, _, _) = card(&t, "STEP 1", RAIL, SIDE);
    assert_eq!(x1, RAIL, "the cards start where the 16-column rail ends");
    let (_, y0, y1) = card(&t, "TELEMETRY", SIDE, W);
    assert_eq!(y1 - y0, 6, "TELEMETRY holds five lines");
    let (_, y0, y1) = card(&t, "SURFACED", SIDE, W);
    assert_eq!(y1 - y0, 4, "SURFACED has three inner lines, two used");
    assert_eq!(row(&t, 1)[usize::from(SIDE)], "╭");
    assert_eq!(
        row(&t, 1)[usize::from(SIDE) - 1],
        "╮",
        "the cards end at the telemetry"
    );
}

#[test]
fn a_card_has_two_inner_lines_at_least_and_grows_by_a_line_per_query() {
    let height = |n: usize| {
        let mut d = climb();
        d.rungs[0].queries = (0..n).map(|i| q(&format!("query {i}"), 1, 0)).collect();
        let t = draw(d, W, H);
        let (_, y0, y1) = card(&t, "STEP 1", RAIL, SIDE);
        y1 - y0 - 1
    };
    assert_eq!([height(0), height(1), height(2)], [2, 2, 2]);
    assert_eq!([height(3), height(4)], [3, 4]);
}

#[test]
fn a_query_that_fills_its_room_is_whole_and_one_more_cell_is_cut_with_an_ellipsis() {
    // The card is 88 cells wide: 86 inside its border, 20 of them kept for the count.
    let room = 86 - 20;
    let quoted = |n: usize| "a".repeat(n - 2);
    let draw_with = |n: usize| {
        let mut d = climb();
        d.rungs[1].queries[0].0 = quoted(n);
        let t = draw(d, W, H);
        let (x0, y0, y1) = card(&t, "STEP 2a", RAIL, SIDE);
        region(&t, y0 + 1..y1, x0, SIDE)
    };
    let fits = draw_with(room);
    assert!(fits.contains(&format!("\"{}\"", quoted(room))), "{fits}");
    assert!(
        !fits.contains('…') && fits.contains("4 new · 1 meets ✔"),
        "{fits}"
    );
    let cut = draw_with(room + 1);
    assert!(
        cut.contains('…') && !cut.contains(&"a".repeat(room - 1)),
        "{cut}"
    );
    assert!(cut.contains("4 new · 1 meets ✔"), "{cut}");
}

#[test]
fn the_not_run_panel_is_three_lines_tall() {
    let mut d = climb();
    d.rungs.clear();
    let t = draw(d, W, H);
    let (x0, y0, y1) = card(&t, "DIG", 0, SIDE);
    assert_eq!((x0, y1 - y0), (0, 2));
}

#[test]
fn the_nodes_are_green_down_to_the_struck_rung_and_dim_below_it() {
    let t = screen();
    let colours: Vec<Color> = (0..H)
        .filter(|&y| region(&t, y..y + 1, 0, RAIL).contains(['◯', '◉']))
        .map(|y| cell(&t, 8, y).fg)
        .collect();
    assert_eq!(
        colours,
        [Color::Green, Color::Green, Color::DarkGray, Color::DarkGray]
    );
}

#[test]
fn one_new_row_with_no_meets_reads_one_new_and_is_not_dimmed_like_zero() {
    let mut d = climb();
    d.rungs[0].queries = vec![q("one row", 1, 0), q("no rows", 0, 0)];
    let t = draw(d, W, H);
    let (x, y) = at(&t, "1 new", RAIL, SIDE);
    assert_ne!(cell(&t, x, y).fg, Color::DarkGray);
    let (qx, qy) = at(&t, "\"one row\"", RAIL, SIDE);
    assert_eq!(qy, y);
    assert_ne!(cell(&t, qx, qy).fg, Color::DarkGray);
    let (nx, ny) = at(&t, "\"no rows\"", RAIL, SIDE);
    assert_eq!(cell(&t, nx, ny).fg, Color::DarkGray);
}
