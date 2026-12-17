//! Usenaut: a preference-aware Easynews client.
//!
//! Entry point only: it hands off to the CLI adapter. The process's streams, environment and
//! signals are read here and nowhere else. The MCP server (`usenaut_mcp::serve`) is wired in
//! by T-14.

use std::io::IsTerminal;
use std::time::Duration;

use usenaut_cli::{Console, Terminals};
use usenaut_core::download::CancelHandle;

/// Exit code of a process ended by Ctrl-C: 128 + SIGINT.
const SIGINT_EXIT: i32 = 130;

fn stderr_columns() -> Option<u16> {
    rustix::termios::tcgetwinsize(std::io::stderr())
        .ok()
        .map(|size| size.ws_col)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cancel = CancelHandle::new();
    watch_ctrl_c(cancel.clone());
    let stdin = std::io::stdin();
    let input_is_tty = stdin.is_terminal();
    let output_is_tty = std::io::stdout().is_terminal();
    let code = usenaut_cli::run_with_cancel(
        &args,
        &usenaut_core::paths::process_env,
        Console {
            input: &mut stdin.lock(),
            terminals: Terminals {
                input: input_is_tty,
                output: output_is_tty,
                error: std::io::stderr().is_terminal(),
                error_columns: stderr_columns,
                // Only here may Usenaut take over the screen.
                screen: input_is_tty && output_is_tty,
            },
            out: &mut std::io::stdout(),
            err: &mut std::io::stderr(),
        },
        cancel,
    );
    std::process::exit(code);
}

/// What one Ctrl-C does.
#[derive(Debug, PartialEq, Eq)]
enum Reaction {
    /// Stop the running download, so it can save its state.
    Cancel,
    /// End the process, as Ctrl-C always did.
    Exit,
}

/// While a download runs (the handle is armed) the first Ctrl-C cancels it. Any other Ctrl-C,
/// outside a download or a second one on the way out, ends the process at once.
fn react(armed: bool, already_cancelled: bool) -> Reaction {
    if armed && !already_cancelled {
        Reaction::Cancel
    } else {
        Reaction::Exit
    }
}

/// Handle Ctrl-C on a thread of its own, and return once the handler is in place.
fn watch_ctrl_c(cancel: CancelHandle) {
    let (ready, installed) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("ctrl-c".to_owned())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async {
                let Ok(mut sigint) =
                    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
                else {
                    return;
                };
                // Ignored on purpose: the receiver only stops waiting once it has given up.
                let _ = ready.send(());
                while sigint.recv().await.is_some() {
                    match react(cancel.is_armed(), cancel.is_cancelled()) {
                        Reaction::Cancel => cancel.cancel(),
                        Reaction::Exit => std::process::exit(SIGINT_EXIT),
                    }
                }
            });
        });
    // Without the thread, or without the handler, Ctrl-C keeps its default effect.
    if spawned.is_ok() {
        // Ignored on purpose: an error means no handler was installed, which is the default.
        let _ = installed.recv_timeout(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn ctrl_c_cancels_only_a_running_download_and_only_once() {
        assert_eq!(react(true, false), Reaction::Cancel);
        assert_eq!(react(true, true), Reaction::Exit);
        assert_eq!(react(false, false), Reaction::Exit);
        assert_eq!(react(false, true), Reaction::Exit);
    }

    #[test]
    fn a_real_sigint_while_armed_cancels_the_handle_and_leaves_the_process_alive()
    -> Result<(), Box<dyn std::error::Error>> {
        let cancel = CancelHandle::new();
        let _armed = cancel.armed();
        watch_ctrl_c(cancel.clone());
        let sent = std::process::Command::new("kill")
            .args(["-INT", &std::process::id().to_string()])
            .status()?;
        assert!(sent.success());
        let began = Instant::now();
        while !cancel.is_cancelled() {
            assert!(
                began.elapsed() < Duration::from_secs(5),
                "the signal never reached the handle"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}

#[cfg(test)]
mod fd09 {
    use super::stderr_columns;

    #[test]
    fn reports_the_stderr_pane_width() -> Result<(), Box<dyn std::error::Error>> {
        const CHILD: &str = "USENAUT_FD09_WIDTH_CHILD";
        if std::env::var_os(CHILD).is_some() {
            assert_eq!(stderr_columns(), Some(80));
            return Ok(());
        }
        let output = std::process::Command::new("timeout")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("SHELL", "/bin/sh")
            .args([
                "--kill-after=1s", "5s", "script",
                "-qec",
                "stty cols 80 && exec \"$USENAUT_FD09_WIDTH_CHILD\" --exact fd09::reports_the_stderr_pane_width",
                "/dev/null",
            ])
            .env(CHILD, std::env::current_exe()?)
            .stdin(std::process::Stdio::null())
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        Ok(())
    }
}
