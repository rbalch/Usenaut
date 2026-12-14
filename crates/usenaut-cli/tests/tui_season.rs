//! Acceptance tests for TP-08: the season-plan screen and its keys. Moved out of `tui.rs` unchanged.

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
