//! Acceptance tests for the season-plan screen and its keys: TP-08's, redrawn as cards and an
//! episode map by TL-04.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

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

mod season_screen {
    //! Acceptance tests for TP-08: the season-plan screen and its keys.

    use super::{key, lines};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::style::{Color, Modifier};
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
            inkling: None,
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

    /// A tile found in the map: its label (`E05`), the word under it, and where the label sits.
    #[derive(Debug, Clone, PartialEq)]
    struct Tile {
        label: String,
        word: String,
        x: usize,
        y: usize,
    }

    #[test]
    fn inkling_reasons_fit_the_second_card_line() -> Result<(), Box<dyn std::error::Error>> {
        for (reason, shown) in [
            ("a".repeat(33), format!("inkling: {}", "a".repeat(33))),
            ("b".repeat(120), format!("inkling: {}…", "b".repeat(32))),
            ("界".repeat(33), format!("inkling: {}…", "界 ".repeat(16))),
        ] {
            let mut m = model();
            m.plans[0].inkling = Some(reason);
            let lines = draw(&m, 0, 0, 140, 38);
            let summary = lines
                .iter()
                .position(|l| l.contains("22/22 from mmi"))
                .ok_or("no card")?;
            assert!(lines[summary + 1].contains(&shown), "{lines:?}");
        }
        Ok(())
    }

    fn grid(ls: &[String]) -> Vec<Vec<char>> {
        ls.iter().map(|l| l.chars().collect()).collect()
    }

    /// The cells inside the map (or WHY) panel's border and above the legend:
    /// `(x_from, x_to, y_from, y_to)`, ends exclusive. The title is on the border row.
    fn tile_area(ls: &[String]) -> Option<(usize, usize, usize, usize)> {
        let g = grid(ls);
        let top = ls
            .iter()
            .position(|l| l.contains("EPISODE MAP") || l.contains("WHY PLAN"))?;
        let left = g[top].iter().rposition(|&c| c == '╭')?;
        let right = g[top].iter().rposition(|&c| c == '╮')?;
        let legend = ls.iter().position(|l| l.contains("one release"))?;
        Some((left + 1, right, top + 1, legend))
    }

    /// Every tile in the tile area, top to bottom, left to right.
    fn tiles(ls: &[String]) -> Vec<Tile> {
        let Some((x0, x1, y0, y1)) = tile_area(ls) else {
            return Vec::new();
        };
        let g = grid(ls);
        let mut out = Vec::new();
        for y in y0..y1.saturating_sub(1) {
            for x in x0..x1.saturating_sub(2) {
                let is_label = g[y][x] == 'E'
                    && g[y][x + 1].is_ascii_digit()
                    && g[y][x + 2].is_ascii_digit()
                    && (x == x0 || g[y][x - 1] == '│');
                if is_label {
                    let word: String = g[y + 1][x..(x + 8).min(x1)].iter().collect();
                    out.push(Tile {
                        label: g[y][x..x + 3].iter().collect(),
                        word: word.trim().to_owned(),
                        x,
                        y,
                    });
                }
            }
        }
        out
    }

    fn labels(ls: &[String]) -> Vec<String> {
        tiles(ls).into_iter().map(|t| t.label).collect()
    }

    fn word_of(ls: &[String], label: &str) -> Option<String> {
        tiles(ls)
            .into_iter()
            .find(|t| t.label == label)
            .map(|t| t.word)
    }

    /// The rows of cards drawn in the left column: the selected one starts on `┏`.
    fn selected_card_rows(ls: &[String]) -> Vec<&String> {
        ls.iter().filter(|l| l.starts_with('┏')).collect()
    }

    fn buf(m: &SeasonModel, selected: usize, scroll: u16, w: u16, h: u16) -> Buffer {
        let mut terminal = match Terminal::new(TestBackend::new(w, h)) {
            Ok(t) => t,
            Err(e) => panic!("no terminal: {e}"),
        };
        if let Err(e) = terminal.draw(|f| render_season(f, m, selected, scroll)) {
            panic!("draw failed: {e}");
        }
        terminal.backend().buffer().clone()
    }

    fn rows_of(b: &Buffer) -> Vec<String> {
        let w = usize::from(b.area.width);
        b.content()
            .chunks(w)
            .map(|r| r.iter().map(|c| c.symbol()).collect::<String>())
            .collect()
    }

    fn at(b: &Buffer, x: usize, y: usize) -> &ratatui::buffer::Cell {
        &b[(u16::try_from(x).unwrap_or(0), u16::try_from(y).unwrap_or(0))]
    }

    /// TL-04's model of three plans: 22 from one release; 18 and E19-E22 filled; and a plan with
    /// E05, E21 and E22 missing, E05 already had.
    fn season_model() -> SeasonModel {
        let all = |range: std::ops::RangeInclusive<u32>, primary: bool| -> Vec<EpisodeView> {
            range.map(|n| ep(n, "f.mkv", primary, false)).collect()
        };
        let mut p3 = all(1..=4, true);
        p3.push(ep(5, "", true, true));
        p3.extend(all(6..=20, false));
        SeasonModel {
            banners: Vec::new(),
            plans: vec![
                plan(1, "22/22 from mmi DVD h264", all(1..=22, true), Vec::new()),
                plan(
                    2,
                    "18/22 from jbinup + 4 filled",
                    [all(1..=18, true), all(19..=22, false)].concat(),
                    Vec::new(),
                ),
                plan(3, "4/22 from grpo + 15 filled", p3, vec![5, 21, 22]),
            ],
            explanation: None,
        }
    }

    #[test]
    fn the_selected_card_is_thick_and_green_and_the_others_rounded() {
        let b = buf(&season_model(), 1, 0, 140, 38);
        // Cards are 4 lines: plan 1 at row 1, plan 2 at row 5 (below the header).
        assert_eq!(at(&b, 0, 5).symbol(), "┏");
        assert_eq!(at(&b, 1, 5).symbol(), "━");
        assert_eq!(at(&b, 0, 5).fg, Color::Green);
        assert_eq!(at(&b, 1, 5).fg, Color::Green);
        assert_eq!(at(&b, 0, 1).symbol(), "╭");
        assert_eq!(at(&b, 1, 1).symbol(), "─");
        assert_eq!(at(&b, 0, 1).fg, Color::DarkGray);
        assert_eq!(at(&b, 0, 9).symbol(), "╭");
        let ls = rows_of(&b);
        assert_eq!(selected_card_rows(&ls).len(), 1, "{ls:?}");
    }

    #[test]
    fn a_cards_summary_takes_its_colour_and_its_bar_the_statuses() {
        let b = buf(&season_model(), 1, 0, 140, 38);
        let ls = rows_of(&b);
        // Plan 2: summary on its first inner line (row 6), bar on its second (row 7).
        let sum = grid(&ls)[6]
            .iter()
            .collect::<String>()
            .find("18/22")
            .map(|byte| {
                grid(&ls)[6].iter().collect::<String>()[..byte]
                    .chars()
                    .count()
            });
        let Some(sx) = sum else {
            panic!("no summary on row 6: {ls:?}")
        };
        assert_eq!(at(&b, sx, 6).fg, Color::Yellow);
        // Plan 1's summary is green, plan 3's (filled episodes too) yellow.
        assert_eq!(at(&b, 3, 2).fg, Color::Green, "{ls:?}");
        // The bar: 18 of 22 from the release, then the filled, over 42 cells.
        assert_eq!(at(&b, 1, 7).symbol(), "━");
        assert_eq!(at(&b, 1, 7).fg, Color::Green);
        assert_eq!(at(&b, 42, 7).symbol(), "━");
        assert_eq!(at(&b, 42, 7).fg, Color::Yellow);
        // Plan 1's bar is all green.
        assert_eq!(at(&b, 42, 3).fg, Color::Green);
    }

    #[test]
    fn a_bar_shows_every_status_in_order() {
        let b = buf(&season_model(), 2, 0, 140, 38);
        // Plan 3 (rows 9..13): 4 release, 15 filled, 1 have, 2 missing, over 42 cells.
        let colours: Vec<Color> = (1..=42).map(|x| at(&b, x, 11).fg).collect();
        let order = [Color::Green, Color::Yellow, Color::DarkGray, Color::Red];
        let mut seen: Vec<Color> = Vec::new();
        for c in colours {
            if seen.last() != Some(&c) {
                seen.push(c);
            }
        }
        assert_eq!(seen, order);
    }

    #[test]
    fn the_map_title_the_header_and_the_summary_follow_the_selected_plan() {
        let ls = draw(&season_model(), 1, 0, 140, 38);
        let all = ls.join("\n");
        assert!(all.contains("PLAN 2 · EPISODE MAP"), "{all}");
        assert!(ls[0].contains("season plan"), "{all}");
        assert!(ls[0].trim_end().ends_with("3 plans · 22 episodes"), "{all}");
        assert!(all.contains("18 matched"), "{all}");
        assert!(all.contains("4 diverged"), "{all}");
        assert!(all.contains("0 missing"), "{all}");
        let summary = ls.iter().find(|l| l.contains("matched"));
        assert!(
            summary.is_some_and(|l| !l.contains("have")),
            "no have when 0: {all}"
        );
    }

    #[test]
    fn tiles_are_coloured_by_status_and_the_first_row_holds_six() {
        let b = buf(&season_model(), 1, 0, 140, 38);
        let ls = rows_of(&b);
        let first_row: Vec<String> = tiles(&ls)
            .into_iter()
            .take_while(|t| t.y == tiles(&ls)[0].y)
            .map(|t| t.label)
            .collect();
        assert_eq!(
            first_row,
            ["E01", "E02", "E03", "E04", "E05", "E06"],
            "{ls:?}"
        );
        let all = tiles(&ls);
        let find = |l: &str| all.iter().find(|t| t.label == l).cloned();
        let (Some(e1), Some(e19)) = (find("E01"), find("E19")) else {
            panic!("missing tiles: {ls:?}")
        };
        assert_eq!(at(&b, e1.x, e1.y).fg, Color::Green);
        assert_eq!(at(&b, e19.x, e19.y).fg, Color::Yellow);
        // The border takes the colour too, and the words read as one word under the label.
        assert_eq!(at(&b, e19.x - 1, e19.y).symbol(), "│");
        assert_eq!(at(&b, e19.x - 1, e19.y).fg, Color::Yellow);
        assert_eq!(e1.word, "release");
        assert_eq!(e19.word, "filled");
        assert_eq!(all.len(), 22, "{ls:?}");
        let order: Vec<String> = all.iter().map(|t| t.label.clone()).collect();
        let sorted = {
            let mut o = order.clone();
            o.sort();
            o
        };
        assert_eq!(order, sorted);
    }

    #[test]
    fn a_tile_line_reads_without_padding_and_the_label_is_bold() {
        let b = buf(&season_model(), 1, 0, 140, 38);
        let ls = rows_of(&b);
        let all = ls.join("\n");
        assert_eq!(all.matches("│filled").count(), 4, "{all}");
        let Some(t) = tiles(&ls).into_iter().find(|t| t.label == "E19") else {
            panic!("no E19: {all}")
        };
        assert!(at(&b, t.x, t.y).modifier.contains(Modifier::BOLD));
        assert_eq!(at(&b, t.x, t.y + 1).fg, Color::DarkGray);
    }

    #[test]
    fn a_narrower_screen_holds_fewer_tiles_in_a_row_and_keeps_the_selected_card() {
        let ls = draw(&season_model(), 1, 0, 80, 24);
        let all = tiles(&ls);
        let first = all.first().map(|t| t.y);
        let in_first = all.iter().filter(|t| Some(t.y) == first).count();
        assert!((1..6).contains(&in_first), "{in_first}: {ls:?}");
        assert_eq!(selected_card_rows(&ls).len(), 1, "{ls:?}");
        let card_line = ls
            .iter()
            .find(|l| l.contains("18/22 from"))
            .map(String::as_str);
        assert!(card_line.is_some(), "{ls:?}");
    }

    #[test]
    fn a_taller_grid_scrolls_a_tile_row_at_a_time() {
        let mut m = season_model();
        m.plans[0].episodes = (1..=60).map(|n| ep(n, "f.mkv", true, false)).collect();
        let top = draw(&m, 0, 0, 140, 38);
        let first_top = labels(&top);
        assert_eq!(first_top.first().map(String::as_str), Some("E01"));
        assert_eq!(
            press(&m, 0, 0, KeyCode::PageDown),
            SeasonOutcome::Scroll(SEASON_PAGE)
        );
        // 60 episodes make 10 rows and 7 fit, so the loop's clamp allows 3.
        assert_eq!(season_scroll_limit(&m, 0, 140, 38), 3);
        let down = draw(&m, 0, 3, 140, 38);
        assert_eq!(
            labels(&down).first().map(String::as_str),
            Some("E19"),
            "{down:?}"
        );
        assert!(labels(&down).iter().any(|l| l == "E60"), "{down:?}");
        // A scroll past the end draws the furthest, not an empty map.
        let far = draw(&m, 0, 500, 140, 38);
        assert_eq!(labels(&far).first().map(String::as_str), Some("E19"));
    }

    #[test]
    fn at_80_by_24_the_furthest_scroll_shows_the_last_episode() {
        let m = season_model();
        let limit = season_scroll_limit(&m, 0, 80, 24);
        let ls = draw(&m, 0, limit, 80, 24);
        assert!(labels(&ls).iter().any(|l| l == "E22"), "{ls:?}");
        // One short of it does not reach E22, so the limit is no further than it needs.
        let before = draw(&m, 0, limit.saturating_sub(1), 80, 24);
        assert!(
            limit == 0 || !labels(&before).iter().any(|l| l == "E22"),
            "{before:?}"
        );
    }

    /// The text inside the map (or WHY) panel, one string per row.
    fn inside(ls: &[String]) -> Vec<String> {
        let Some((x0, x1, y0, y1)) = tile_area(ls) else {
            return Vec::new();
        };
        ls[y0..y1]
            .iter()
            .map(|l| l.chars().skip(x0).take(x1 - x0).collect())
            .collect()
    }

    /// The column of the first `needle` on row `y`, in cells.
    fn col_of(ls: &[String], y: usize, needle: &str) -> usize {
        let Some(row) = ls.get(y) else {
            panic!("no row {y}: {ls:?}")
        };
        let Some(byte) = row.find(needle) else {
            panic!("no {needle:?} on row {y}: {row}")
        };
        row[..byte].chars().count()
    }

    fn sixty_lines() -> SeasonModel {
        let mut m = season_model();
        m.explanation = Some((1..=60).map(|n| format!("why-line-{n:02}")).collect());
        m
    }

    #[test]
    fn the_explanation_scrolls_by_lines_to_exactly_its_end() {
        for (w, h) in [(80u16, 24u16), (140, 38)] {
            let m = sixty_lines();
            let pane = season_pane_height(&m, w, h);
            let limit = season_scroll_limit(&m, 0, w, h);
            assert_eq!(usize::from(limit), 60 - usize::from(pane), "{w}x{h}");
            let at = draw(&m, 0, limit, w, h);
            let region = inside(&at).join("\n");
            assert!(region.contains("why-line-60"), "{w}x{h}: {region}");
            let before = draw(&m, 0, limit - 1, w, h);
            let region = inside(&before).join("\n");
            assert!(!region.contains("why-line-60"), "{w}x{h}: {region}");
            assert!(region.contains("why-line-59"), "{w}x{h}: {region}");
            assert!(draw(&m, 0, limit, w, h).join("\n").contains("WHY PLAN 1"));
        }
    }

    #[test]
    fn the_map_keeps_50_columns_and_the_cards_keep_44_when_that_leaves_them() {
        // 80 columns: the cards give way, so the map holds 4 tiles in a row (48 inner columns).
        let ls = draw(&season_model(), 0, 0, 80, 24);
        let all = tiles(&ls);
        let first = all.first().map(|t| t.y);
        assert_eq!(
            all.iter().filter(|t| Some(t.y) == first).count(),
            4,
            "{ls:?}"
        );
        // 94 columns: the map's 50 are left, so the cards are 44 wide; at 93 they are 43.
        let wide = draw(&season_model(), 0, 0, 94, 24);
        assert_eq!(wide[1].chars().nth(43), Some('┓'), "{wide:?}");
        let narrow = draw(&season_model(), 0, 0, 93, 24);
        assert_eq!(narrow[1].chars().nth(42), Some('┓'), "{narrow:?}");
    }

    #[test]
    fn the_legend_and_the_summary_numbers_are_coloured_by_status() {
        let b = buf(&season_model(), 2, 0, 140, 38);
        let ls = rows_of(&b);
        let legend = ls.iter().position(|l| l.contains("one release"));
        let Some(y) = legend else {
            panic!("no legend: {ls:?}")
        };
        let squares: Vec<usize> = ls[y]
            .chars()
            .enumerate()
            .filter(|(_, c)| *c == '■')
            .map(|(x, _)| x)
            .collect();
        let colours: Vec<Color> = squares.iter().map(|&x| at(&b, x, y).fg).collect();
        assert_eq!(
            colours,
            [Color::Green, Color::Yellow, Color::Red, Color::DarkGray],
            "{}",
            ls[y]
        );
        // Plan 3: 4 matched, 15 diverged, 2 missing, 1 have.
        let Some(sy) = ls.iter().position(|l| l.contains("matched")) else {
            panic!("no summary: {ls:?}")
        };
        for (needle, colour) in [
            ("4 matched", Color::Green),
            ("15 diverged", Color::Yellow),
            ("2 missing", Color::Red),
            ("1 have", Color::DarkGray),
        ] {
            let x = col_of(&ls, sy, needle);
            assert_eq!(at(&b, x, sy).fg, colour, "{needle}");
            assert!(at(&b, x, sy).modifier.contains(Modifier::BOLD), "{needle}");
        }
    }

    #[test]
    fn a_screen_too_short_for_a_tile_row_allows_no_scroll() {
        let mut m = season_model();
        m.banners = vec!["one".to_owned(), "two".to_owned()];
        m.plans[0].episodes = (1..=60).map(|n| ep(n, "f.mkv", true, false)).collect();
        for height in [10u16, 11] {
            assert_eq!(season_pane_height(&m, 140, height), 0, "{height}");
            assert_eq!(season_scroll_limit(&m, 0, 140, height), 0, "{height}");
            let ls = draw(&m, 0, 0, 140, height);
            assert!(tiles(&ls).is_empty(), "{height}: {ls:?}");
        }
        assert!(season_scroll_limit(&m, 0, 140, 24) > 0);
    }

    #[test]
    fn a_map_two_lines_tall_draws_the_labels_and_still_scrolls() {
        let m = season_model();
        // 140x10, no banners: the map's inside is 2 lines, a tile's edge and its label.
        let b = buf(&m, 0, 0, 140, 10);
        let ls = rows_of(&b);
        let all = tiles(&ls);
        assert!(all.iter().any(|t| t.label == "E01"), "{ls:?}");
        assert!(season_scroll_limit(&m, 0, 140, 10) > 0);
        if let Some(t) = all.iter().find(|t| t.label == "E01") {
            assert_eq!(at(&b, t.x, t.y).fg, Color::Green);
        }
    }

    #[test]
    fn an_empty_plans_summary_is_dim() {
        let mut m = season_model();
        m.plans[0].episodes = Vec::new();
        let b = buf(&m, 1, 0, 140, 38);
        // Plan 1's card: its summary on row 2, after "1 ".
        assert_eq!(at(&b, 3, 2).fg, Color::DarkGray, "{:?}", rows_of(&b));
        assert_eq!(at(&b, 3, 2).symbol(), "2");
    }

    #[test]
    fn the_last_row_is_the_key_bar() {
        let ls = draw(&season_model(), 0, 0, 140, 38);
        let Some(last) = ls.last() else {
            panic!("no rows")
        };
        assert!(
            last.contains("↑↓ plan · enter get it · D desperate · 1-9 pick · w why · q quit"),
            "{last}"
        );
    }

    #[test]
    fn missing_tiles_are_red_and_an_already_had_one_counts_once_as_have() {
        let b = buf(&season_model(), 2, 0, 140, 38);
        let ls = rows_of(&b);
        let all = tiles(&ls);
        let missing: Vec<&Tile> = all.iter().filter(|t| t.word == "missing").collect();
        let names: Vec<&str> = missing.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(names, ["E21", "E22"], "{ls:?}");
        for t in &missing {
            assert_eq!(at(&b, t.x - 1, t.y).fg, Color::Red);
        }
        let e05: Vec<&Tile> = all.iter().filter(|t| t.label == "E05").collect();
        assert_eq!(e05.len(), 1, "{ls:?}");
        assert_eq!(e05[0].word, "have");
        assert_eq!(at(&b, e05[0].x - 1, e05[0].y).fg, Color::DarkGray);
        assert_eq!(all.len(), 22);
        let text = ls.join("\n");
        assert!(ls[0].contains("22 episodes"), "{text}");
        assert!(text.contains("2 missing"), "{text}");
        assert!(text.contains("1 have"), "{text}");
        assert!(text.contains("4 matched"), "{text}");
        assert!(text.contains("15 diverged"), "{text}");
    }

    #[test]
    fn no_cell_uses_an_rgb_or_indexed_colour() {
        // Guard, not a red test: the screen has used named colours throughout.
        for selected in 0..3 {
            let b = buf(&season_model(), selected, 0, 140, 38);
            for cell in b.content() {
                for c in [cell.fg, cell.bg] {
                    assert!(
                        !matches!(c, Color::Rgb(..) | Color::Indexed(_)),
                        "{c:?} on {:?}",
                        cell.symbol()
                    );
                }
            }
        }
    }

    #[test]
    fn x_and_w_each_open_a_why_panel_in_place_of_the_map() {
        let mut m = season_model();
        assert_eq!(
            press(&m, 1, 0, KeyCode::Char('x')),
            SeasonOutcome::Explain(1)
        );
        assert_eq!(
            press(&m, 1, 0, KeyCode::Char('w')),
            SeasonOutcome::Explain(1)
        );
        m.explanation = Some(vec!["because".to_owned()]);
        let ls = draw(&m, 1, 0, 140, 38);
        let all = ls.join("\n");
        assert!(all.contains("WHY PLAN 2"), "{all}");
        assert!(!all.contains("EPISODE MAP"), "{all}");
        assert!(all.contains("because"), "{all}");
        assert!(tiles(&ls).is_empty(), "{all}");
        // The legend and SUMMARY stay.
        assert!(all.contains("one release"), "{all}");
        assert!(all.contains("SUMMARY"), "{all}");
    }

    #[test]
    fn a_banner_sits_on_the_row_right_under_the_header_in_yellow() {
        let mut m = season_model();
        m.banners = vec!["BANNER-ONE".to_owned(), "BANNER-TWO".to_owned()];
        let b = buf(&m, 0, 0, 140, 38);
        let ls = rows_of(&b);
        assert!(ls[0].contains("USENAUT"), "{ls:?}");
        assert!(ls[1].contains("BANNER-ONE"), "{ls:?}");
        assert!(ls[2].contains("BANNER-TWO"), "{ls:?}");
        let x = ls[1]
            .find("BANNER-ONE")
            .map_or(0, |i| ls[1][..i].chars().count());
        assert_eq!(at(&b, x, 1).fg, Color::Yellow);
    }

    #[test]
    fn drawn_text_is_cleaned_where_it_is_drawn() {
        let mut m = season_model();
        m.banners = vec!["ban\u{202e}ner".to_owned()];
        m.plans[0].summary = "sum\u{202e}mary".to_owned();
        let ls = draw(&m, 0, 0, 140, 38);
        assert!(!ls.join("").contains('\u{202e}'), "{ls:?}");
        assert!(ls[1].contains("ban?ner"), "banner row: {ls:?}");
        let card = ls.iter().find(|l| l.contains("sum?mary"));
        assert!(
            card.is_some_and(|l| l.chars().take(44).collect::<String>().contains("sum?mary")),
            "card: {ls:?}"
        );
        m.explanation = Some(vec!["ex\u{202e}plain".to_owned()]);
        let ls = draw(&m, 0, 0, 140, 38);
        assert!(!ls.join("").contains('\u{202e}'), "{ls:?}");
        let (x0, x1, y0, y1) = tile_area(&ls).unwrap_or((0, 0, 0, 0));
        let inside = ls[y0..y1]
            .iter()
            .map(|l| l.chars().skip(x0).take(x1 - x0).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(inside.contains("ex?plain"), "{inside}");
    }

    #[test]
    fn the_cards_scroll_to_keep_the_selected_one_in_view() {
        let m = many(9, 4);
        let ls = draw(&m, 8, 0, 140, 14);
        let rows = selected_card_rows(&ls);
        assert_eq!(rows.len(), 1, "{ls:?}");
        assert!(ls.join("\n").contains("plan 9 summary"), "{ls:?}");
    }

    #[test]
    fn three_plans_render_with_the_marker_on_plan_1_and_the_pane_lists_its_episodes() {
        let ls = draw(&model(), 0, 0, 140, 38);
        let all = ls.join("\n");
        assert!(all.contains("SEASON-BANNER"), "{all}");
        for s in [
            "22/22 from mmi DVD h264",
            "18/22 from jbinup + 4 filled",
            "5/22 from unknown uploader hevc",
        ] {
            assert!(all.contains(s), "{s}: {all}");
        }
        // The selection (a thick card) is plan 1's.
        let marked = selected_card_rows(&ls);
        assert_eq!(marked.len(), 1, "{all}");
        let at_row = ls.iter().position(|l| l.starts_with('┏'));
        let line = at_row.and_then(|r| ls.get(r + 1));
        assert!(line.is_some_and(|l| l.contains("22/22 from mmi")), "{all}");
        assert_eq!(labels(&ls), ["E01", "E02", "E03"], "{all}");
        assert!(tiles(&ls).iter().all(|t| t.word == "release"), "{all}");
    }

    #[test]
    fn the_marker_follows_the_selected_plan() {
        let ls = draw(&model(), 1, 0, 140, 38);
        let marked = selected_card_rows(&ls);
        assert_eq!(marked.len(), 1, "{ls:?}");
        let at_row = ls.iter().position(|l| l.starts_with('┏'));
        let line = at_row.and_then(|r| ls.get(r + 1));
        assert!(
            line.is_some_and(|l| l.contains("18/22 from jbinup")),
            "{ls:?}"
        );
    }

    #[test]
    fn a_filled_episode_shows_filled_and_an_already_have_one_shows_have() {
        let ls = draw(&model(), 1, 0, 140, 38);
        assert_eq!(word_of(&ls, "E01").as_deref(), Some("release"), "{ls:?}");
        assert_eq!(word_of(&ls, "E02").as_deref(), Some("filled"), "{ls:?}");
        assert_eq!(word_of(&ls, "E03").as_deref(), Some("have"), "{ls:?}");
    }

    #[test]
    fn missing_episodes_render_as_a_last_line() {
        let ls = draw(&model(), 1, 0, 140, 38);
        assert_eq!(labels(&ls), ["E01", "E02", "E03", "E07", "E12"], "{ls:?}");
        assert_eq!(word_of(&ls, "E07").as_deref(), Some("missing"));
        assert_eq!(word_of(&ls, "E12").as_deref(), Some("missing"));
        let none = draw(&model(), 0, 0, 140, 38);
        assert!(
            !tiles(&none).iter().any(|t| t.word == "missing"),
            "{none:?}"
        );
    }

    #[test]
    fn an_already_have_episode_with_no_planned_row_renders_in_episode_order() {
        let mut m = model();
        m.plans[0].episodes = vec![
            ep(4, "B5.s05e04.mkv", true, false),
            ep(5, "", true, true),
            ep(6, "B5.s05e06.mkv", true, false),
        ];
        let ls = draw(&m, 0, 0, 140, 38);
        assert_eq!(labels(&ls), ["E04", "E05", "E06"], "{ls:?}");
        assert_eq!(word_of(&ls, "E05").as_deref(), Some("have"), "{ls:?}");
    }

    #[test]
    fn an_explanation_replaces_the_episode_list_in_the_pane() {
        let mut m = model();
        m.explanation = Some(vec!["why-line-one".to_owned(), "why-line-two".to_owned()]);
        let ls = draw(&m, 0, 0, 140, 38);
        let all = ls.join("\n");
        assert!(
            all.contains("why-line-one") && all.contains("why-line-two"),
            "{all}"
        );
        assert!(all.contains("WHY PLAN 1"), "{all}");
        assert!(tiles(&ls).is_empty(), "{all}");
        assert!(all.contains("22/22 from mmi"), "the cards stay: {all}");
    }

    #[test]
    fn the_pane_scrolls_by_lines_and_clamps_at_the_end() {
        let mut m = model();
        m.plans[0].episodes = (1..=22).map(|n| ep(n, "f.mkv", true, false)).collect();
        // 140 columns: 6 tiles a row, so 4 rows; at 24 lines 3 rows fit.
        let ls = draw(&m, 0, 0, 140, 24);
        assert!(labels(&ls).iter().any(|l| l == "E01"), "{ls:?}");
        let ls = draw(&m, 0, 1, 140, 24);
        assert!(!labels(&ls).iter().any(|l| l == "E01"), "{ls:?}");
        assert_eq!(
            labels(&ls).first().map(String::as_str),
            Some("E07"),
            "{ls:?}"
        );
        let ls = draw(&m, 0, 500, 140, 24);
        assert!(labels(&ls).iter().any(|l| l == "E22"), "{ls:?}");
        assert!(!labels(&ls).iter().any(|l| l == "E01"), "{ls:?}");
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
        assert!(tiles(&ls).len() >= 3, "{all}");
        assert!(labels(&ls).iter().any(|l| l == "E01"), "{all}");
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
        assert_eq!(
            press(&m, 0, 0, KeyCode::Char('D')),
            SeasonOutcome::Desperate
        );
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

    #[test]
    fn page_up_from_the_furthest_scroll_moves_the_view_at_a_short_height() {
        let m = many(3, 22);
        for height in [12u16, 16, 24] {
            let pane_h = season_pane_height(&m, 140, height);
            let furthest = season_scroll_limit(&m, 0, 140, height);
            let at_end = draw(&m, 0, furthest, 140, height);
            // PgDn reaches the last episode at every height.
            assert!(
                labels(&at_end).iter().any(|l| l == "E22"),
                "{height}: {at_end:?}"
            );
            // One PgUp from the furthest scroll shows something else.
            let back = draw(&m, 0, furthest.saturating_sub(1), 140, height);
            assert_ne!(labels(&at_end).first(), labels(&back).first(), "{height}");
            // The map drawn is as many tile rows as the shared height says.
            let top = draw(&m, 0, 0, 140, height);
            let mut ys: Vec<usize> = tiles(&top).iter().map(|t| t.y).collect();
            ys.dedup();
            assert_eq!(ys.len(), usize::from(pane_h), "{height}: {top:?}");
        }
    }

    #[test]
    fn the_pane_keeps_three_lines_and_the_selected_plan_stays_visible_at_60_by_12() {
        let m = many(9, 22);
        // The map keeps a tile row, whatever the cards ask for.
        assert_eq!(season_pane_height(&m, 60, 12), 1);
        let ls = draw(&m, 8, 0, 60, 12);
        let all = ls.join("\n");
        assert_eq!(selected_card_rows(&ls).len(), 1, "{all}");
        assert!(all.contains("plan 9 summary"), "{all}");
        assert!(!tiles(&ls).is_empty(), "{all}");
    }

    #[test]
    fn a_cut_explanation_line_ends_in_an_ellipsis() {
        let mut m = model();
        m.explanation = Some(vec![format!("E01 from mmi: {}", "x".repeat(200))]);
        let ls = draw(&m, 0, 0, 40, 24);
        // The cards take 20 columns, the panel the rest; the line sits inside its border.
        let line = ls
            .iter()
            .find(|l| l.contains("E01 from mmi"))
            .map(|l| l.trim_end());
        assert!(line.is_some_and(|l| l.ends_with("…│")), "{ls:?}");
        assert!(ls.join("\n").contains("WHY PLAN 1"), "{ls:?}");
    }

    #[test]
    fn a_cut_summary_shows_its_ellipsis_at_30_columns() {
        let ls = draw(&model(), 1, 0, 30, 24);
        let row = ls
            .iter()
            .find(|l| l.contains("18/22 from"))
            .map(|l| l.chars().take(20).collect::<String>());
        assert!(row.is_some_and(|l| l.ends_with("…┃")), "{ls:?}");
    }

    #[test]
    fn the_furthest_scroll_ends_on_the_missing_line() {
        let mut m = many(3, 22);
        m.plans[0].missing = vec![30, 31];
        for height in [12u16, 16, 24] {
            let furthest = season_scroll_limit(&m, 0, 140, height);
            let ls = draw(&m, 0, furthest, 140, height);
            let last: Vec<String> = labels(&ls).into_iter().rev().take(2).collect();
            assert_eq!(last, ["E31", "E30"], "{height}: {ls:?}");
            assert_eq!(word_of(&ls, "E31").as_deref(), Some("missing"), "{height}");
        }
    }
}
