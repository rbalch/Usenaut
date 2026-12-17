//! Builds the CLI's LLM client and shows its activity while a command waits.

use std::future::Future;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;
use usenaut_core::config::LlmConfig;
use usenaut_core::llm::{Activity, Announcing, LlmClient, OpenAiCompatible, Unreachable};

use crate::tui::shortlist::truncate;
use crate::tui::thinking::{Thinking, thinking_line};

const TICK: Duration = Duration::from_millis(100);
const CLEAR_LINE: &str = "\r\x1b[K";

/// Reads activity from the LLM client and displays it through the caller's output.
pub(super) struct Ask {
    calls: Option<Mutex<UnboundedReceiver<Activity>>>,
    terminal_columns: Option<fn() -> Option<u16>>,
}

fn first_tick(now: tokio::time::Instant) -> tokio::time::Instant {
    now + TICK
}

enum Update {
    Activity(Activity),
    Line(String),
    Tick,
}

impl Ask {
    /// Run `work`, showing LLM activity on `err`.
    pub(super) async fn during<T>(&self, err: &mut dyn Write, work: impl Future<Output = T>) -> T {
        self.during_with(err, None, work).await
    }

    /// As [`Ask::during`], also writing the lines from `lines` to `err` as they arrive.
    pub(super) async fn during_with<T>(
        &self,
        err: &mut dyn Write,
        lines: Option<&Mutex<UnboundedReceiver<String>>>,
        work: impl Future<Output = T>,
    ) -> T {
        self.during_search(err, lines, work, |_| false).await
    }

    /// Let a screen consume activity while it is open. Other work keeps the normal stderr display.
    pub(super) async fn during_search<T>(
        &self,
        err: &mut dyn Write,
        lines: Option<&Mutex<UnboundedReceiver<String>>>,
        work: impl Future<Output = T>,
        mut draw: impl FnMut(Option<&Activity>) -> bool,
    ) -> T {
        let width = || {
            // Keep the last column free so a redraw starts on the same row.
            let terminal_columns = self.terminal_columns?;
            let columns = terminal_columns()?;
            (columns > 1).then(|| usize::from(columns - 1))
        };
        let mut thinking = None;
        let on_update = |update| {
            let screen_handles = match &update {
                Update::Activity(activity) => draw(Some(activity)),
                Update::Tick => draw(None),
                Update::Line(_) => draw(None),
            };
            if screen_handles {
                thinking = None;
                return;
            }
            // A broken stderr leaves nowhere to report the write error.
            match update {
                Update::Activity(Activity::Started(label)) if width().is_some() => {
                    thinking = Some(Thinking {
                        label,
                        started: Instant::now(),
                        facts: Vec::new(),
                    });
                }
                Update::Activity(Activity::Started(label)) => {
                    let _ = writeln!(err, "inkling · {label}…");
                }
                Update::Activity(Activity::Finished) => {
                    if thinking.take().is_some() {
                        let _ = write!(err, "{CLEAR_LINE}");
                        let _ = err.flush();
                    }
                }
                Update::Line(line) => {
                    if thinking.is_some() {
                        let _ = write!(err, "{CLEAR_LINE}");
                    }
                    let _ = writeln!(err, "{line}");
                }
                Update::Tick => {}
            }
            if let Some(thinking) = &thinking {
                let line = thinking_line(thinking, Instant::now());
                let _ = write!(err, "{CLEAR_LINE}");
                if let Some(width) = width() {
                    let _ = write!(err, "{}", truncate(&line.to_string(), width));
                }
                let _ = err.flush();
            }
        };
        let result = self.watch(lines, work, on_update).await;
        // Search events can arrive without an activity change, even in the last poll.
        draw(None);
        result
    }

    /// Await `work`, sharing each activity change and calling with `None` every 100 ms.
    pub(super) async fn during_live<T>(
        &self,
        work: impl Future<Output = T>,
        mut on_activity: impl FnMut(Option<&Activity>),
    ) -> T {
        self.watch(None, work, |update| match update {
            Update::Activity(activity) => on_activity(Some(&activity)),
            Update::Tick => on_activity(None),
            Update::Line(_) => {}
        })
        .await
    }

    async fn watch<T>(
        &self,
        lines: Option<&Mutex<UnboundedReceiver<String>>>,
        work: impl Future<Output = T>,
        mut on_update: impl FnMut(Update),
    ) -> T {
        let mut calls = match &self.calls {
            Some(calls) => Some(calls.lock().await),
            None => None,
        };
        let mut lines = match lines {
            Some(lines) => Some(lines.lock().await),
            None => None,
        };
        let mut work = std::pin::pin!(work);
        let mut tick = tokio::time::interval_at(first_tick(tokio::time::Instant::now()), TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                done = &mut work => {
                    // A fast call can send both events before the work gives up control.
                    while let Some(Ok(activity)) = calls.as_mut().map(|c| c.try_recv()) {
                        on_update(Update::Activity(activity));
                    }
                    while let Some(Ok(line)) = lines.as_mut().map(|l| l.try_recv()) {
                        on_update(Update::Line(line));
                    }
                    return done;
                }
                Some(activity) = next(calls.as_deref_mut()) => on_update(Update::Activity(activity)),
                Some(line) = next(lines.as_deref_mut()) => on_update(Update::Line(line)),
                _ = tick.tick() => on_update(Update::Tick),
            }
        }
    }
}

/// The next message of `rx`, or never when there is no receiver.
async fn next<T>(rx: Option<&mut UnboundedReceiver<T>>) -> Option<T> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// A configuration the client cannot use still reports the call and falls back to the rules.
pub(super) fn client(
    config: &LlmConfig,
    off: bool,
    terminal_columns: Option<fn() -> Option<u16>>,
) -> (Option<Arc<dyn LlmClient>>, Ask) {
    if off {
        return (
            None,
            Ask {
                calls: None,
                terminal_columns,
            },
        );
    }
    let inner: Arc<dyn LlmClient> = match OpenAiCompatible::new(config) {
        Ok(client) => Arc::new(client),
        Err(_) => Arc::new(Unreachable),
    };
    let (announced, calls) = Announcing::new(inner);
    (
        Some(Arc::new(announced)),
        Ask {
            calls: Some(Mutex::new(calls)),
            terminal_columns,
        },
    )
}

#[cfg(test)]
mod fd09 {
    use super::*;

    async fn started_at_width(width: fn() -> Option<u16>) -> String {
        let (send, receive) = tokio::sync::mpsc::unbounded_channel();
        let ask = Ask {
            calls: Some(Mutex::new(receive)),
            terminal_columns: Some(width),
        };
        let mut err = Vec::new();
        ask.during(&mut err, async {
            assert!(
                send.send(Activity::Started("fixture work".to_owned()))
                    .is_ok()
            );
        })
        .await;
        String::from_utf8(err).unwrap_or_else(|error| panic!("{error}"))
    }

    #[test]
    fn redraw_starts_after_one_interval() {
        let now = tokio::time::Instant::now();
        assert_eq!(first_tick(now), now + Duration::from_millis(100));
    }

    #[tokio::test]
    async fn draws_at_most_one_less_than_the_width() {
        let printed = started_at_width(|| Some(10)).await;
        let Some(drawn) = printed.strip_prefix(CLEAR_LINE) else {
            panic!("missing animated line: {printed:?}");
        };
        assert_eq!(drawn.chars().count(), 9);
    }

    #[tokio::test]
    async fn a_one_column_terminal_uses_plain_output() {
        let printed = started_at_width(|| Some(1)).await;
        assert_eq!(printed, "inkling · fixture work…\n");
    }
}
