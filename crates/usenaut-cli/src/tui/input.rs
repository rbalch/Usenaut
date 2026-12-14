//! A one-line text input: the refine line at the bottom of the shortlist.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The text typed so far and where the cursor is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LineInput {
    pub text: String,
    /// A char index into `text`, not a byte offset.
    pub cursor: usize,
}

/// What a key did to the input.
#[derive(Debug, Clone, PartialEq)]
pub enum InputOutcome {
    /// Still open: the new state.
    Editing(LineInput),
    /// Enter on text that is not empty after trimming.
    Submit(String),
    /// Esc.
    Cancel,
}

/// Apply one key to the open input.
pub fn on_input_key(input: &LineInput, key: KeyEvent) -> InputOutcome {
    let mut next = input.clone();
    // The cursor is a char index; the text's byte offset of it is found on demand.
    let chars = next.text.chars().count();
    next.cursor = next.cursor.min(chars);
    let byte_at = |text: &str, chars: usize| {
        text.char_indices()
            .nth(chars)
            .map_or(text.len(), |(offset, _)| offset)
    };
    match key.code {
        KeyCode::Enter => {
            let text = next.text.trim();
            if text.is_empty() {
                return InputOutcome::Editing(next);
            }
            return InputOutcome::Submit(text.to_owned());
        }
        KeyCode::Esc => return InputOutcome::Cancel,
        KeyCode::Backspace if next.cursor > 0 => {
            next.cursor -= 1;
            let at = byte_at(&next.text, next.cursor);
            next.text.remove(at);
        }
        KeyCode::Left => next.cursor = next.cursor.saturating_sub(1),
        KeyCode::Right => next.cursor = (next.cursor + 1).min(chars),
        KeyCode::Char(c)
            if !c.is_control()
                && !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            let at = byte_at(&next.text, next.cursor);
            next.text.insert(at, c);
            next.cursor += 1;
        }
        _ => {}
    }
    InputOutcome::Editing(next)
}
