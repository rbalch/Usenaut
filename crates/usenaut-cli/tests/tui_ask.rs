use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    style::Color,
};
use usenaut_cli::tui::ask::{AskOutcome, on_ask_key, render_ask};
use usenaut_core::agent::{Question, QuestionOption};

fn question() -> Question {
    Question {
        text: "What next?".into(),
        options: ["First", "Second", "Third", "Stop"]
            .into_iter()
            .map(|text| QuestionOption {
                id: text.to_lowercase(),
                text: text.into(),
                backed_by: String::new(),
            })
            .collect(),
    }
}

#[test]
fn panel_draws_numbered_choices_and_yellow_title() -> Result<(), Box<dyn std::error::Error>> {
    let mut tui = Terminal::new(TestBackend::new(140, 38))?;
    tui.draw(|frame| render_ask(frame, &question(), 0))?;
    let buffer = tui.backend().buffer();
    let lines: Vec<_> = buffer
        .content
        .chunks(140)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect();
    assert!(lines.iter().any(|line| line.contains("INKLING ASKS")));
    assert!(buffer.content.iter().any(|cell| cell.fg == Color::Yellow));
    for (digit, text) in [(1, "First"), (2, "Second"), (3, "Third"), (4, "Stop")] {
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&format!("{digit}  {text}")))
        );
    }
    Ok(())
}

#[test]
fn keys_answer_only_visible_choices_or_stop() {
    for (selected, code, outcome) in [
        (0, KeyCode::Char('3'), AskOutcome::Answer(2)),
        (0, KeyCode::Char('4'), AskOutcome::Stop),
        (1, KeyCode::Enter, AskOutcome::Answer(1)),
        (3, KeyCode::Enter, AskOutcome::Stop),
        (0, KeyCode::Char('j'), AskOutcome::Move(1)),
        (0, KeyCode::Esc, AskOutcome::Stop),
        (0, KeyCode::Char('x'), AskOutcome::Ignored),
    ] {
        assert_eq!(
            on_ask_key(
                &question(),
                selected,
                KeyEvent::new(code, KeyModifiers::NONE)
            ),
            outcome
        );
    }
}

#[test]
fn compact_questions_keep_selected_label_and_stop_in_view() -> Result<(), Box<dyn std::error::Error>>
{
    let mut tui = Terminal::new(TestBackend::new(72, 6))?;
    tui.draw(|frame| render_ask(frame, &question(), 3))?;
    let screen = tui
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(
        screen.contains("What next?") && screen.contains("4  Stop"),
        "{screen:?}"
    );
    Ok(())
}

#[test]
fn unreadable_questions_request_resize() -> Result<(), Box<dyn std::error::Error>> {
    let question = Question {
        text: "Choose the show or a film with a very long title that requires space?".into(),
        options: vec![QuestionOption {
            id: "show".into(),
            text: "漢字漢字漢字".into(),
            backed_by: "TVmaze".into(),
        }],
    };
    for (w, h) in [(4, 12), (9, 9), (20, 3)] {
        let mut tui = Terminal::new(TestBackend::new(w, h))?;
        tui.draw(|frame| render_ask(frame, &question, 0))?;
        let screen = tui
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        assert!(screen.to_lowercase().contains("resi"), "{screen:?}");
        assert!(!screen.contains("1  "));
    }
    Ok(())
}

#[test]
fn widening_panel_makes_a_long_word_and_choices_readable() -> Result<(), Box<dyn std::error::Error>>
{
    let mut question = question();
    let word = "漢".repeat(57);
    question.text = format!("Try {word}?");
    let mut tui = Terminal::new(TestBackend::new(80, 12))?;
    tui.draw(|frame| render_ask(frame, &question, 0))?;
    let narrow = tui
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(narrow.contains("Resize to read the question"));
    assert!(!narrow.contains("1  First"));
    tui.backend_mut().resize(160, 12);
    tui.draw(|frame| render_ask(frame, &question, 0))?;
    let wide = tui
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(
        wide.contains("1  First") && wide.contains("4  Stop"),
        "{wide:?}"
    );
    assert_eq!(wide.matches('漢').count(), 57);
    Ok(())
}
