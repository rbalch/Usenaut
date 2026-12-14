//! Acceptance tests for TP-10: the progress view. Moved out of `tui.rs` unchanged.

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
