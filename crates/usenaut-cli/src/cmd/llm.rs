//! What `get` and `search` share about the LLM: which client to build from `[llm]`, and the
//! one line shown on stderr while it is asked. The LLM itself is the core's.

use std::future::Future;
use std::io::Write;
use std::sync::Arc;

use tokio::sync::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use usenaut_core::config::LlmConfig;
use usenaut_core::llm::{LlmClient, OnCall, OpenAiCompatible, Unreachable};

/// The line shown while the LLM is asked.
const ASKING: &str = "asking the LLM…";

/// Says `asking the LLM…` on stderr for each call the LLM's client makes.
pub(super) struct Ask {
    calls: Option<Mutex<UnboundedReceiver<()>>>,
}

impl Ask {
    /// Nothing is ever asked: no line is ever shown.
    fn silent() -> Ask {
        Ask { calls: None }
    }

    /// Run `work`, which may call the LLM, showing a line on `err` as each call starts.
    pub(super) async fn during<T>(&self, err: &mut dyn Write, work: impl Future<Output = T>) -> T {
        let Some(calls) = &self.calls else {
            return work.await;
        };
        let mut calls = calls.lock().await;
        let mut work = std::pin::pin!(work);
        loop {
            tokio::select! {
                done = &mut work => {
                    while calls.try_recv().is_ok() {
                        say(err);
                    }
                    return done;
                }
                Some(()) = calls.recv() => say(err),
            }
        }
    }
}

fn say(err: &mut dyn Write) {
    // Ignored on purpose: a broken stderr leaves nowhere to say so.
    let _ = writeln!(err, "{ASKING}");
}

/// The client for `config`, wrapped to announce its calls, and the `Ask` that shows them. With
/// `off` there is no client (`--no-llm`, which says nothing). A configuration the client
/// cannot be built from is a client that is always down, so the run reports it and carries
/// on with the rules.
pub(super) fn client(config: &LlmConfig, off: bool) -> (Option<Arc<dyn LlmClient>>, Ask) {
    if off {
        return (None, Ask::silent());
    }
    let inner: Arc<dyn LlmClient> = match OpenAiCompatible::new(config) {
        Ok(client) => Arc::new(client),
        Err(_) => Arc::new(Unreachable),
    };
    let (tx, rx) = unbounded_channel();
    let announced = OnCall::new(inner, move || {
        // Ignored on purpose: the receiver only goes away once the run is over.
        let _ = tx.send(());
    });
    (
        Some(Arc::new(announced)),
        Ask {
            calls: Some(Mutex::new(rx)),
        },
    )
}
