//! Acceptance tests for TP-10, the progress view, and for TL-05, the dock screen it became.

mod progress_view {
    use std::time::Duration;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use ratatui::style::{Color, Modifier};
    use usenaut_cli::tui::progress::{CtrlC, ProgressModel, eta, is_ctrl_c, on_ctrl_c, render};
    use usenaut_core::download::{FileProgress, ProgressEvent};

    const KEY_BAR: &str = "ctrl-c stop, resume later";
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const BIDI: char = '\u{202e}';
    const STATS: &str = "4 segments · cap 40MB/s · resumable";
    const LANDING: &str = "~/Downloads/movies/Dune Part Two (2024)";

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

    /// 14.6 of 23.0 GiB at 38.4 MB/s, in one file.
    fn dune_event() -> ProgressEvent {
        let (done, total) = ((14.6 * GIB) as u64, (23.0 * GIB) as u64);
        event(
            done,
            total,
            38_400_000.0,
            vec![file("Dune.Part.Two.2160p.mkv", done, total)],
        )
    }

    fn model(event: Option<ProgressEvent>) -> ProgressModel {
        ProgressModel {
            title: "Dune Part Two (2024)".to_owned(),
            event,
            stopping: false,
            command: "get \"dune part two\"".to_owned(),
            facts: Some("★ 51 · 2160p · hevc · web-dl · 23.0 GiB".to_owned()),
            segments: 4,
            rate_cap: Some("40MB/s".to_owned()),
            landing: Some(LANDING.to_owned()),
        }
    }

    fn draw(model: &ProgressModel, width: u16, height: u16) -> Buffer {
        let mut terminal = match Terminal::new(TestBackend::new(width, height)) {
            Ok(t) => t,
            Err(e) => panic!("no terminal: {e}"),
        };
        if let Err(e) = terminal.draw(|f| render(f, model)) {
            panic!("draw failed: {e}");
        }
        terminal.backend().buffer().clone()
    }

    fn rows(buffer: &Buffer) -> Vec<String> {
        let width = usize::from(buffer.area.width);
        buffer
            .content()
            .chunks(width)
            .map(|r| r.iter().map(|c| c.symbol()).collect::<String>())
            .collect()
    }

    fn text(buffer: &Buffer) -> String {
        rows(buffer).join("\n")
    }

    /// The row and column of the first `needle`; every glyph here is one cell wide.
    fn find(buffer: &Buffer, needle: &str) -> Option<(u16, u16)> {
        rows(buffer).iter().enumerate().find_map(|(y, row)| {
            let at = row.find(needle)?;
            Some((y as u16, row[..at].chars().count() as u16))
        })
    }

    /// The cells under `needle`, which must be drawn.
    fn cells_of<'a>(buffer: &'a Buffer, needle: &str) -> Vec<&'a ratatui::buffer::Cell> {
        let Some((y, x)) = find(buffer, needle) else {
            panic!("{needle:?} is not drawn:\n{}", text(buffer));
        };
        (0..needle.chars().count() as u16)
            .map(|i| &buffer[(x + i, y)])
            .collect()
    }

    /// The cells under `needle` on the row `down` rows below the first `title`.
    fn cells_below<'a>(
        buffer: &'a Buffer,
        title: &str,
        down: u16,
        needle: &str,
    ) -> Vec<&'a ratatui::buffer::Cell> {
        let Some((y, _)) = find(buffer, title) else {
            panic!("{title:?} is not drawn:\n{}", text(buffer));
        };
        let row = &rows(buffer)[usize::from(y + down)];
        let Some(at) = row.find(needle) else {
            panic!(
                "{needle:?} is not {down} rows below {title:?}:\n{}",
                text(buffer)
            );
        };
        let x = row[..at].chars().count() as u16;
        (0..needle.chars().count() as u16)
            .map(|i| &buffer[(x + i, y + down)])
            .collect()
    }

    fn row_of(buffer: &Buffer, needle: &str) -> String {
        let Some((y, _)) = find(buffer, needle) else {
            panic!("{needle:?} is not drawn:\n{}", text(buffer));
        };
        rows(buffer).swap_remove(usize::from(y))
    }

    /// The three lines inside the tile titled `title`, from its left border to its right.
    fn tile(buffer: &Buffer, title: &str) -> String {
        let Some((y, x)) = find(buffer, &format!(" {title} ")) else {
            panic!("no {title} tile:\n{}", text(buffer));
        };
        let all = rows(buffer);
        let chars = |row: usize| all[row].chars().collect::<Vec<_>>();
        let top = chars(usize::from(y));
        let left = (0..usize::from(x))
            .rev()
            .find(|&i| top[i] == '╭')
            .unwrap_or(0);
        let right = (usize::from(x)..top.len())
            .find(|&i| top[i] == '╮')
            .unwrap_or(top.len() - 1);
        (1..=3)
            .map(|d| {
                chars(usize::from(y) + d)[left..=right]
                    .iter()
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn ctrl(code: KeyCode, kind: KeyEventKind) -> KeyEvent {
        let mut key = KeyEvent::new(code, KeyModifiers::CONTROL);
        key.kind = kind;
        key
    }

    // --- what TL-01 moved, with the changes TL-05 makes on purpose ----------------------------

    #[test]
    fn two_files_draw_their_names_percentages_and_the_overall_gauge() {
        let files = vec![
            file("E01 Show.S01E01.mkv", 250, 1000),
            file("E02 Show.S01E02.mkv", 500, 1000),
        ];
        let buffer = draw(&model(Some(event(750, 2000, 1500.0, files))), 140, 38);
        let text = text(&buffer);
        assert!(text.contains("Dune Part Two (2024)"), "{text}");
        assert!(
            row_of(&buffer, "E01 Show.S01E01.mkv").contains("25%"),
            "{text}"
        );
        assert!(
            row_of(&buffer, "E02 Show.S01E02.mkv").contains("50%"),
            "{text}"
        );
        assert!(text.contains("750 B / 2.0 KiB · 37%"), "overall: {text}");
        assert!(tile(&buffer, "FETCHED").contains("750 B"), "{text}");
        assert!(
            tile(&buffer, "FETCHED").contains("of 2.0 KiB · 37%"),
            "{text}"
        );
        assert!(tile(&buffer, "RATE").contains("1.5 KiB/s"), "rate: {text}");
        assert!(text.contains(KEY_BAR), "{text}");
    }

    #[test]
    fn the_eta_is_the_bytes_left_over_the_rate_and_none_at_rate_zero() {
        let fast = event(0, 10_000_000, 1_000_000.0, Vec::new());
        assert_eq!(eta(&fast), Some(Duration::from_secs(10)));
        let stalled = event(0, 10_000_000, 0.0, Vec::new());
        assert_eq!(eta(&stalled), None);
    }

    #[test]
    fn the_eta_tile_shows_minutes_and_seconds_and_an_ellipsis_stands_in_for_it_at_rate_zero() {
        let moving = draw(
            &model(Some(event(
                0,
                400_000_000,
                1_000_000.0,
                vec![file("f.mkv", 0, 400_000_000)],
            ))),
            140,
            38,
        );
        assert!(
            tile(&moving, "ETA").contains("6 m 40 s"),
            "{}",
            text(&moving)
        );
        assert!(tile(&moving, "ETA").contains("ctrl-c keeps the .part"));
        let stalled = draw(
            &model(Some(event(
                0,
                10_000_000,
                0.0,
                vec![file("f.mkv", 0, 10_000_000)],
            ))),
            140,
            38,
        );
        let tile = tile(&stalled, "ETA");
        assert!(tile.contains('…'), "{tile}");
        assert!(!tile.contains("--"), "{tile}");
        assert!(tile.contains("ctrl-c keeps the .part"), "{tile}");
    }

    #[test]
    fn before_the_first_event_only_the_header_the_release_and_the_key_bar_are_drawn() {
        let buffer = draw(&model(None), 140, 38);
        let text = text(&buffer);
        assert!(text.contains("Dune Part Two (2024)"), "{text}");
        assert!(text.contains("★ 51 · 2160p"), "{text}");
        assert!(text.contains("get \"dune part two\" · docking"), "{text}");
        assert!(text.contains(KEY_BAR), "{text}");
        for absent in ["%", "FETCHED", "LANDING ZONE", "PROGRESS", "RATE", "ETA"] {
            assert!(
                !text.contains(absent),
                "{absent} before the first event: {text}"
            );
        }
    }

    #[test]
    fn stopping_is_a_yellow_line_above_the_key_bar_once_the_first_ctrl_c_is_heard() {
        let mut m = model(None);
        assert!(!text(&draw(&m, 140, 38)).contains("stopping…"));
        m.stopping = true;
        let buffer = draw(&m, 140, 38);
        let all = rows(&buffer);
        assert!(all[36].contains("stopping…"), "{all:#?}");
        assert!(all[37].contains(KEY_BAR), "{all:#?}");
        assert!(
            cells_of(&buffer, "stopping…")
                .iter()
                .all(|c| c.fg == Color::Yellow)
        );
    }

    #[test]
    fn stopping_is_drawn_with_a_download_running_too() {
        let mut m = model(Some(dune_event()));
        m.stopping = true;
        let buffer = draw(&m, 140, 38);
        assert!(rows(&buffer)[36].contains("stopping…"), "{}", text(&buffer));
        assert!(
            cells_of(&buffer, "stopping…")
                .iter()
                .all(|c| c.fg == Color::Yellow)
        );
        assert!(rows(&buffer)[37].contains(KEY_BAR));
    }

    #[test]
    fn the_one_file_line_shows_the_cleaned_name_under_the_release_name() {
        let files = vec![file("evil\x1b[2J\u{202e}name.mkv", 1, 2)];
        let buffer = draw(&model(Some(event(1, 2, 1.0, files))), 140, 38);
        let text = text(&buffer);
        assert!(!text.contains('\x1b'), "{text:?}");
        assert!(!text.contains(BIDI), "{text:?}");
        // The terminal's buffer drops a raw escape by itself; the model's cleaning is what turns
        // it into a visible `?`, so that is what proves the name was cleaned.
        let line = row_of(&buffer, "name.mkv");
        assert!(line.contains("evil?[2J?name.mkv"), "{line:?}");
        let release = find(&buffer, "Dune Part Two (2024)").map(|(y, _)| y);
        let facts = find(&buffer, "★ 51").map(|(y, _)| y);
        let named = find(&buffer, "name.mkv").map(|(y, _)| y);
        assert_eq!(named, facts.map(|y| y + 1), "release {release:?}");
        assert_eq!(facts, release.map(|y| y + 1));
        assert!(
            !line.contains('%'),
            "the one file has no gauge of its own: {line}"
        );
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

    // --- the dock at 140x38 -------------------------------------------------------------------

    #[test]
    fn the_four_tile_titles_sit_on_one_row() {
        let buffer = draw(&model(Some(dune_event())), 140, 38);
        let y = find(&buffer, " FETCHED ").map(|(y, _)| y);
        for title in [" RATE ", " ETA ", " FILES "] {
            assert_eq!(find(&buffer, title).map(|(y, _)| y), y, "{title}");
        }
        assert!(y.is_some());
        // Each tile is five lines tall: a border, three lines, a border.
        let all = rows(&buffer);
        assert!(
            all[usize::from(y.unwrap_or(0)) + 4].contains('╰'),
            "{all:#?}"
        );
    }

    #[test]
    fn the_tiles_say_what_was_fetched_the_rate_the_eta_and_the_files_in_flight() {
        let buffer = draw(&model(Some(dune_event())), 140, 38);
        let text = text(&buffer);
        let fetched = tile(&buffer, "FETCHED");
        assert!(fetched.contains("14.6 GiB"), "{text}");
        assert!(fetched.contains("of 23.0 GiB · 63%"), "{text}");
        let rate = tile(&buffer, "RATE");
        assert!(rate.contains("36.6 MiB/s"), "{text}");
        assert!(rate.contains("under the 40MB/s cap"), "{text}");
        let eta = tile(&buffer, "ETA");
        assert!(eta.contains("3 m 54 s"), "{text}");
        assert!(eta.contains("ctrl-c keeps the .part"), "{text}");
        assert!(tile(&buffer, "FILES").contains("1 in flight"), "{text}");
    }

    #[test]
    fn the_fetched_value_is_green_and_bold() {
        let buffer = draw(&model(Some(dune_event())), 140, 38);
        let cells = cells_below(&buffer, " FETCHED ", 1, "14.6 GiB");
        assert!(cells.iter().all(|c| c.fg == Color::Green), "{cells:?}");
        assert!(cells.iter().all(|c| c.modifier.contains(Modifier::BOLD)));
        // The value in the RATE tile is bold but not green.
        let rate = cells_below(&buffer, " RATE ", 1, "36.6 MiB/s");
        assert!(rate.iter().all(|c| c.fg != Color::Green), "{rate:?}");
        assert!(rate.iter().all(|c| c.modifier.contains(Modifier::BOLD)));
        // The dim line is dim.
        let dim = cells_below(&buffer, " FETCHED ", 2, "of 23.0 GiB");
        assert!(dim.iter().all(|c| c.fg == Color::DarkGray), "{dim:?}");
    }

    #[test]
    fn the_gauge_is_green_on_black_and_its_label_holds_the_percentage() {
        let buffer = draw(&model(Some(dune_event())), 140, 38);
        let text = text(&buffer);
        assert!(text.contains("14.6 GiB / 23.0 GiB · 63%"), "{text}");
        let (y, _) = find(&buffer, "PROGRESS").unwrap_or((0, 0));
        assert!(rows(&buffer)[usize::from(y) + 1].contains("63%"), "{text}");
        let inside = &buffer[(1, y + 1)];
        assert_eq!(inside.fg, Color::Green, "{inside:?}");
        assert_eq!(inside.bg, Color::Black, "{inside:?}");
        // A gauge cell past the 63%.
        let beyond = &buffer[(130, y + 1)];
        assert_eq!(beyond.bg, Color::Black, "{beyond:?}");
    }

    #[test]
    fn the_landing_zone_holds_the_folder_with_its_last_component_in_green() {
        let buffer = draw(&model(Some(dune_event())), 140, 38);
        let text = text(&buffer);
        assert!(text.contains("LANDING ZONE"), "{text}");
        assert!(
            text.contains("~/Downloads/movies/Dune Part Two (2024)/"),
            "{text}"
        );
        let last = cells_below(&buffer, "LANDING ZONE", 1, "Dune Part Two (2024)");
        assert!(last.iter().all(|c| c.fg == Color::Green), "{text}");
        let first = cells_below(&buffer, "LANDING ZONE", 1, "~/Downloads/movies/");
        assert!(first.iter().all(|c| c.fg == Color::DarkGray), "{text}");
        let mut m = model(Some(dune_event()));
        m.landing = None;
        assert!(!text_of(&m).contains("LANDING ZONE"));
    }

    fn text_of(m: &ProgressModel) -> String {
        text(&draw(m, 140, 38))
    }

    #[test]
    fn the_header_holds_the_command_and_the_stats() {
        let buffer = draw(&model(Some(dune_event())), 140, 38);
        let header = rows(&buffer).remove(0);
        assert!(
            header.contains("get \"dune part two\" · docking"),
            "{header}"
        );
        assert!(header.contains(STATS), "{header}");
        assert!(
            header.trim_end().ends_with("resumable"),
            "right-aligned: {header:?}"
        );
        // The header comes from the command, never the title.
        assert!(!header.contains("Dune Part Two (2024)"), "{header}");
    }

    #[test]
    fn no_limit_reads_no_cap_in_the_header_and_on_the_rate_tile() {
        let mut m = model(Some(dune_event()));
        m.rate_cap = None;
        let buffer = draw(&m, 140, 38);
        let header = rows(&buffer).remove(0);
        assert!(
            header.contains("4 segments · no cap · resumable"),
            "{header}"
        );
        assert!(!header.contains("cap 40"), "{header}");
        let rate = tile(&buffer, "RATE");
        assert!(rate.contains("no cap"), "{rate}");
        assert!(!rate.contains("under the"), "{rate}");
    }

    #[test]
    fn the_release_name_is_the_bold_line_under_the_header_and_the_facts_follow_dim() {
        let buffer = draw(&model(Some(dune_event())), 140, 38);
        let (y, _) = find(&buffer, "Dune Part Two (2024)").unwrap_or((0, 0));
        assert_eq!(y, 2, "a blank line under the header, then the name");
        assert!(rows(&buffer)[1].trim().is_empty());
        assert!(
            cells_of(&buffer, "Dune Part Two (2024)")
                .iter()
                .all(|c| c.modifier.contains(Modifier::BOLD))
        );
        assert_eq!(find(&buffer, "★ 51 · 2160p").map(|(y, _)| y), Some(3));
        assert!(
            cells_of(&buffer, "★ 51 · 2160p · hevc · web-dl · 23.0 GiB")
                .iter()
                .all(|c| c.fg == Color::DarkGray)
        );
    }

    #[test]
    fn a_missing_facts_line_leaves_the_title_alone() {
        let mut m = model(Some(dune_event()));
        m.facts = None;
        let buffer = draw(&m, 140, 38);
        assert!(!text(&buffer).contains('★'));
        assert_eq!(
            find(&buffer, "Dune.Part.Two.2160p.mkv").map(|(y, _)| y),
            Some(3)
        );
    }

    #[test]
    fn one_file_in_flight_has_no_gauge_of_its_own_and_two_have_one_each() {
        let one = draw(&model(Some(dune_event())), 140, 38);
        let named = rows(&one)
            .into_iter()
            .filter(|r| r.contains("Dune.Part.Two.2160p.mkv"))
            .collect::<Vec<_>>();
        assert_eq!(named.len(), 1, "{}", text(&one));
        assert!(!named[0].contains('%'), "{named:?}");

        let files = vec![file("one.mkv", 10, 100), file("two.mkv", 20, 100)];
        let two = draw(&model(Some(event(30, 200, 1.0, files))), 140, 38);
        for (name, pct) in [("one.mkv", "10%"), ("two.mkv", "20%")] {
            let lines = rows(&two)
                .into_iter()
                .filter(|r| r.contains(name))
                .collect::<Vec<_>>();
            assert_eq!(lines.len(), 1, "{name}: {}", text(&two));
            assert!(lines[0].contains(pct), "{lines:?}");
        }
        // No one-file line under the release name: the facts line is followed by the panel.
        assert!(rows(&two)[4].contains("PROGRESS"), "{}", text(&two));
    }

    #[test]
    fn a_file_name_too_long_for_its_gauge_ends_in_an_ellipsis() {
        let long = "x".repeat(300);
        let files = vec![file(&long, 10, 100), file("two.mkv", 20, 100)];
        let buffer = draw(&model(Some(event(30, 200, 1.0, files))), 140, 38);
        let line = row_of(&buffer, "xxxx");
        assert!(line.contains("…"), "{line}");
        assert!(line.contains("10%"), "{line}");
    }

    // --- narrow and short -----------------------------------------------------------------------

    #[test]
    fn at_80_by_24_the_header_the_gauge_and_the_key_bar_stay_and_the_files_tile_goes() {
        let buffer = draw(&model(Some(dune_event())), 80, 24);
        let text = text(&buffer);
        assert!(rows(&buffer)[0].contains("docking"), "{text}");
        assert!(rows(&buffer)[0].contains(STATS), "{text}");
        assert!(text.contains("63%"), "{text}");
        assert!(text.contains(KEY_BAR), "{text}");
        for title in ["FETCHED", "RATE", "ETA"] {
            assert!(text.contains(title), "{title}: {text}");
        }
        assert!(!text.contains("FILES"), "{text}");
        assert!(text.contains("LANDING ZONE"), "{text}");
    }

    #[test]
    fn at_80_by_24_a_release_name_of_120_characters_ends_in_an_ellipsis_inside_the_buffer() {
        let mut m = model(Some(dune_event()));
        m.title = format!("R{}", "a".repeat(119));
        let buffer = draw(&m, 80, 24);
        let line = row_of(&buffer, "Raaaa");
        assert!(line.trim_end().ends_with('…'), "{line:?}");
        assert!(
            !line.contains(&"a".repeat(100)),
            "cut to the width: {line:?}"
        );
        assert!(line.chars().count() <= 80);
        assert!(
            cells_of(&buffer, "Raaaa")
                .iter()
                .all(|c| c.modifier.contains(Modifier::BOLD))
        );
    }

    #[test]
    fn at_80_by_24_a_command_of_70_characters_is_cut_and_the_stats_stay_whole() {
        let mut m = model(Some(dune_event()));
        m.command = format!("get \"{}\"", "c".repeat(64));
        assert_eq!(m.command.chars().count(), 70);
        let buffer = draw(&m, 80, 24);
        let header = rows(&buffer).remove(0);
        assert!(header.contains(STATS), "{header:?}");
        assert!(header.contains("get \"cccc"), "{header:?}");
        assert!(!header.contains(&"c".repeat(64)), "{header:?}");
        let (_, at) = find(&buffer, STATS).unwrap_or((0, 0));
        let before: String = header.chars().take(usize::from(at)).collect();
        assert!(before.trim_end().ends_with('…'), "{before:?}");
        assert!(
            !before.contains("docking"),
            "the cut takes the whole `· docking` end: {before:?}"
        );
    }

    #[test]
    fn a_tile_needs_24_cells_and_the_last_ones_drop_first() {
        let drawn = |width: u16| {
            let text = text(&draw(&model(Some(dune_event())), width, 38));
            ["FETCHED", "RATE", "ETA", "FILES"]
                .into_iter()
                .filter(|t| text.contains(&format!(" {t} ")))
                .collect::<Vec<_>>()
        };
        assert_eq!(drawn(96), ["FETCHED", "RATE", "ETA", "FILES"]);
        assert_eq!(drawn(95), ["FETCHED", "RATE", "ETA"]);
        assert_eq!(drawn(72), ["FETCHED", "RATE", "ETA"]);
        assert_eq!(drawn(71), ["FETCHED", "RATE"]);
        assert_eq!(drawn(48), ["FETCHED", "RATE"]);
        assert_eq!(drawn(47), ["FETCHED"]);
        assert_eq!(drawn(24), ["FETCHED"]);
    }

    #[test]
    fn a_24_cell_tile_holds_the_longest_line_whole() {
        let buffer = draw(&model(Some(dune_event())), 96, 38);
        let eta = tile(&buffer, "ETA");
        assert!(eta.contains("ctrl-c keeps the .part"), "{eta}");
        assert!(!eta.contains("ctrl-c keeps the .par…"), "{eta}");
        let narrow = draw(&model(Some(dune_event())), 40, 38);
        assert!(
            tile(&narrow, "FETCHED").contains("of 23.0 GiB · 63%"),
            "{}",
            text(&narrow)
        );
    }

    #[test]
    fn a_line_that_does_not_fit_a_tile_ends_in_an_ellipsis() {
        let mut m = model(Some(dune_event()));
        m.rate_cap = Some("a-limit-that-is-far-too-long-to-fit".to_owned());
        let buffer = draw(&m, 96, 38);
        let rate = tile(&buffer, "RATE");
        assert!(rate.contains('…'), "{rate}");
        assert!(!rate.contains("fit cap"), "{rate}");
    }

    #[test]
    fn as_rows_run_out_the_file_gauges_go_first_then_the_landing_zone_then_the_tiles() {
        let files = vec![file("one.mkv", 10, 100), file("two.mkv", 20, 100)];
        let m = model(Some(event(30, 200, 1.0, files)));
        let seen = |height: u16| {
            let text = text(&draw(&m, 140, height));
            (
                ["one.mkv", "two.mkv"]
                    .iter()
                    .filter(|n| text.contains(**n))
                    .count(),
                text.contains("LANDING ZONE"),
                text.contains("FETCHED"),
                text.contains("63%") || text.contains("15%"),
                text.contains(KEY_BAR),
                rows(&draw(&m, 140, height))[0].contains("docking"),
            )
        };
        assert_eq!(seen(18), (2, true, true, true, true, true));
        assert_eq!(seen(17), (1, true, true, true, true, true));
        assert_eq!(seen(16), (0, true, true, true, true, true));
        assert_eq!(seen(15), (0, false, true, true, true, true));
        assert_eq!(seen(13), (0, false, true, true, true, true));
        assert_eq!(seen(12), (0, false, false, true, true, true));
        assert_eq!(seen(6), (0, false, false, true, true, true));
    }

    #[test]
    fn the_stopping_line_still_sits_above_the_key_bar_on_a_short_screen() {
        let mut m = model(Some(dune_event()));
        m.stopping = true;
        let buffer = draw(&m, 140, 15);
        let all = rows(&buffer);
        assert!(all[13].contains("stopping…"), "{all:#?}");
        assert!(all[14].contains(KEY_BAR), "{all:#?}");
        assert!(all[0].contains("docking"));
    }

    // --- what comes from outside is drawn clean, in the region it belongs to ----------------------

    fn hostile(field: &str) -> ProgressModel {
        let bad = |s: &str| format!("{s}\u{202e}tail");
        let mut m = model(Some(dune_event()));
        match field {
            "command" => m.command = bad("get \"head"),
            "title" => m.title = bad("head"),
            "facts" => m.facts = Some(bad("★ head")),
            "landing" => m.landing = Some(bad("~/head")),
            "cap" => m.rate_cap = Some(bad("head")),
            _ => unreachable!(),
        }
        m
    }

    #[test]
    fn a_format_character_in_the_command_is_drawn_as_a_question_mark_in_the_header() {
        let buffer = draw(&hostile("command"), 140, 38);
        let header = rows(&buffer).remove(0);
        assert!(header.contains("get \"head?tail"), "{header:?}");
        assert!(!text(&buffer).contains(BIDI));
    }

    #[test]
    fn a_format_character_in_the_title_is_drawn_as_a_question_mark_on_the_title_line() {
        let buffer = draw(&hostile("title"), 140, 38);
        assert!(rows(&buffer)[2].contains("head?tail"), "{}", text(&buffer));
        assert!(!text(&buffer).contains(BIDI));
    }

    #[test]
    fn a_format_character_in_the_facts_is_drawn_as_a_question_mark_on_the_facts_line() {
        let buffer = draw(&hostile("facts"), 140, 38);
        assert!(
            rows(&buffer)[3].contains("★ head?tail"),
            "{}",
            text(&buffer)
        );
        assert!(!text(&buffer).contains(BIDI));
    }

    #[test]
    fn a_format_character_in_the_landing_folder_is_drawn_as_a_question_mark_in_its_panel() {
        let buffer = draw(&hostile("landing"), 140, 38);
        let (y, _) = find(&buffer, "LANDING ZONE").unwrap_or((0, 0));
        assert!(
            rows(&buffer)[usize::from(y) + 1].contains("~/head?tail/"),
            "{}",
            text(&buffer)
        );
        assert!(!text(&buffer).contains(BIDI));
    }

    #[test]
    fn a_format_character_in_the_cap_is_drawn_as_a_question_mark_in_the_header_and_the_tile() {
        let buffer = draw(&hostile("cap"), 140, 38);
        assert!(
            rows(&buffer)[0].contains("cap head?tail"),
            "{}",
            text(&buffer)
        );
        assert!(
            tile(&buffer, "RATE").contains("under the head?tail cap"),
            "{}",
            text(&buffer)
        );
        assert!(!text(&buffer).contains(BIDI));
    }

    #[test]
    fn a_format_character_in_a_file_name_is_drawn_as_a_question_mark_in_its_gauge() {
        let files = vec![file("a\u{202e}b.mkv", 10, 100), file("c.mkv", 20, 100)];
        let buffer = draw(&model(Some(event(30, 200, 1.0, files))), 140, 38);
        let gauge = row_of(&buffer, "b.mkv");
        assert!(gauge.contains("a?b.mkv"), "{}", text(&buffer));
        assert!(gauge.contains("10%"), "{gauge}");
        let panel = find(&buffer, " PROGRESS ").map(|(y, _)| y);
        assert!(panel.is_some(), "{}", text(&buffer));
        assert!(
            find(&buffer, "b.mkv").map(|(y, _)| y) > panel,
            "inside the panel"
        );
        assert!(!text(&buffer).contains(BIDI));
    }

    // --- the eta's format --------------------------------------------------------------------------

    fn eta_of(secs: u64) -> String {
        // One byte a second, so the bytes left are the seconds left.
        let ev = event(0, secs, 1.0, vec![file("f.mkv", 0, secs)]);
        let buffer = draw(&model(Some(ev)), 140, 38);
        let tile = tile(&buffer, "ETA");
        tile.lines()
            .next()
            .unwrap_or("")
            .trim_matches(|c| c == '│')
            .trim()
            .to_owned()
    }

    #[test]
    fn the_eta_is_seconds_under_a_minute_minutes_and_seconds_under_an_hour_then_hours_and_minutes()
    {
        assert_eq!(eta_of(0), "0 s");
        assert_eq!(eta_of(59), "59 s");
        assert_eq!(eta_of(60), "1 m 0 s");
        assert_eq!(eta_of(61), "1 m 1 s");
        assert_eq!(eta_of(3599), "59 m 59 s");
        assert_eq!(eta_of(3600), "1 h 0 m");
        assert_eq!(eta_of(3661), "1 h 1 m");
        assert_eq!(eta_of(86_400), "24 h 0 m");
    }

    // --- colours -----------------------------------------------------------------------------------

    #[test]
    fn no_cell_uses_an_rgb_or_indexed_colour() {
        let mut stopping = model(Some(dune_event()));
        stopping.stopping = true;
        let two = vec![file("one.mkv", 10, 100), file("two.mkv", 20, 100)];
        for m in [
            model(None),
            model(Some(dune_event())),
            stopping,
            model(Some(event(30, 200, 1.0, two))),
        ] {
            for (w, h) in [(140, 38), (80, 24)] {
                let buffer = draw(&m, w, h);
                for cell in buffer.content() {
                    for colour in [cell.fg, cell.bg, cell.underline_color] {
                        assert!(
                            !matches!(colour, Color::Rgb(..) | Color::Indexed(_)),
                            "{cell:?}"
                        );
                    }
                }
            }
        }
    }
}
