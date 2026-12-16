#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    pub options: Vec<QuestionOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionOption {
    pub id: String,
    pub text: String,
    pub backed_by: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Chose(usize),
    Stop,
}

#[async_trait::async_trait]
pub trait Questions: Send + Sync {
    fn can_answer(&self) -> bool;
    async fn ask(&self, question: &Question) -> Answer;
    async fn ask_step(&self, question: &Question, _step: &super::StepRecord) -> Answer {
        self.ask(question).await
    }
}

pub struct Nobody;

#[async_trait::async_trait]
impl Questions for Nobody {
    fn can_answer(&self) -> bool {
        false
    }

    async fn ask(&self, _: &Question) -> Answer {
        Answer::Stop
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Season(u32),
    Series,
    Film(u32),
    Show(u32),
}

/// Matches Unicode 15.1 general category Cf, listed explicitly to avoid a dependency.
pub fn is_format(c: char) -> bool {
    matches!(u32::from(c),
        0x00AD
        | 0x0600..=0x0605
        | 0x061C
        | 0x06DD
        | 0x070F
        | 0x0890..=0x0891
        | 0x08E2
        | 0x180E
        | 0x200B..=0x200F
        | 0x202A..=0x202E
        | 0x2060..=0x2064
        | 0x2066..=0x206F
        | 0xFEFF
        | 0xFFF9..=0xFFFB
        | 0x110BD
        | 0x110CD
        | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3
        | 0x1D173..=0x1D17A
        | 0xE0001
        | 0xE0020..=0xE007F)
}

use super::{Dug, Facts, MenuOption, Move};

#[derive(Clone)]
pub(super) enum Choice {
    Move(Move),
    Open(Outcome),
    Stop,
}

pub(super) struct OptionEntry {
    pub option: QuestionOption,
    pub choice: Choice,
}

impl QuestionOption {
    pub(crate) fn stop() -> Self {
        Self {
            id: "stop".into(),
            text: "Stop".into(),
            backed_by: String::new(),
        }
    }
}

pub(super) fn outcomes(facts: &Facts, dug: &Dug) -> Vec<OptionEntry> {
    let mut options = Vec::new();
    let mut season_rows = dug
        .other_seasons
        .iter()
        .map(|(&n, rows)| (n, rows.as_slice()))
        .collect::<std::collections::BTreeMap<_, _>>();
    if let Some(n) = facts.show.as_ref().and_then(|show| show.season) {
        if !dug.own_season_rows.is_empty() {
            season_rows.insert(n, dug.own_season_rows.as_slice());
        } else if facts
            .request
            .as_ref()
            .is_some_and(|r| r.kind == crate::request::RequestKind::Season)
            && !dug.rows.is_empty()
        {
            season_rows.insert(n, dug.rows.as_slice());
        }
    }
    for (season, rows) in season_rows {
        let step = rows
            .iter()
            .filter_map(|row| match dug.provenance.get(&row.candidate.row.hash) {
                Some(crate::ladder::Provenance::Inkling { step, .. }) => Some(*step),
                _ => None,
            })
            .min();
        if let Some(step) = step {
            options.push(OptionEntry {
                option: QuestionOption {
                    id: format!("open_season:{season}"),
                    text: format!("Open season {season}"),
                    backed_by: format!("from step {step}"),
                },
                choice: Choice::Open(Outcome::Season(season)),
            });
        }
    }
    if let Some(show) = &facts.show {
        options.push(OptionEntry {
            option: QuestionOption {
                id: "open_series".into(),
                text: format!("Open series: {}", show.show.name),
                backed_by: format!("TVmaze · {} seasons", show.seasons.len()),
            },
            choice: Choice::Open(Outcome::Series),
        });
    }
    options
}

pub(super) fn offer(
    text: &str,
    ids: &[serde_json::Value],
    menu: &[MenuOption],
    outcomes: &[OptionEntry],
) -> Option<(Question, Vec<Choice>)> {
    let text: String = text.trim().chars().take(200).collect();
    if !text
        .chars()
        .any(|c| !c.is_whitespace() && !c.is_control() && !is_format(c))
    {
        return None;
    }
    let mut options = Vec::new();
    let mut choices = Vec::new();
    for id in ids.iter().filter_map(serde_json::Value::as_str) {
        if options.iter().any(|o: &QuestionOption| o.id == id) {
            continue;
        }
        if let Some(entry) = menu
            .iter()
            .find(|m| m.id == id && !matches!(m.mv, Move::Ask | Move::Stop))
        {
            let mut text = entry.describes.clone();
            if text.starts_with("search ") {
                text.replace_range(..1, "S");
            }
            options.push(QuestionOption {
                id: id.into(),
                text,
                backed_by: "not tried yet".into(),
            });
            choices.push(Choice::Move(entry.mv.clone()));
        } else if let Some(entry) = outcomes.iter().find(|entry| entry.option.id == id) {
            options.push(entry.option.clone());
            choices.push(entry.choice.clone());
        }
        if options.len() == 4 {
            break;
        }
    }
    if options.is_empty() {
        return None;
    }
    options.push(QuestionOption::stop());
    choices.push(Choice::Stop);
    Some((Question { text, options }, choices))
}
