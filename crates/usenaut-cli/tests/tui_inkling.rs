use ratatui::{Terminal, backend::TestBackend};
use std::time::Instant;
use usenaut_cli::tui::{
    inkling::{InklingModel, render_inkling},
    thinking::Thinking,
};
use usenaut_core::agent::{Move, StepRecord};

#[test]
fn displays_the_rules_move_reason_and_sonar() -> Result<(), Box<dyn std::error::Error>> {
    let mut terminal = Terminal::new(TestBackend::new(140, 38))?;
    let now = Instant::now();
    let model = InklingModel {
        header: "rick and morty s01".into(),
        rules: vec!["0 kept (129 sample)".into()],
        steps: vec![StepRecord {
            n: 1,
            mv: Some(Move::Search {
                query: "rick and morty season 1".into(),
            }),
            query: Some("rick and morty season 1".into()),
            reason: "canned: step 1".into(),
            ..StepRecord::default()
        }],
        cap: 8,
        thinking: Some(Thinking {
            label: "picking the next search".into(),
            started: now,
            facts: vec![],
        }),
    };
    terminal.draw(|frame| render_inkling(frame, &model, now))?;
    let buffer = terminal.backend().buffer();
    let lines: Vec<String> = (0..38)
        .map(|y| (0..140).map(|x| buffer[(x, y)].symbol()).collect())
        .collect();
    for text in [
        "RULES · first pass",
        "INKLING",
        "step 2 of at most 8",
        "0 kept (129 sample)",
        "why: canned: step 1",
        "◖",
    ] {
        assert!(
            lines.iter().any(|line| line.contains(text)),
            "missing {text}"
        );
    }
    Ok(())
}
