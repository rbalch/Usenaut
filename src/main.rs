//! Usenaut: a preference-aware Easynews client.
//!
//! Entry point only: it hands off to the CLI adapter. The MCP server (`usenaut_mcp::serve`)
//! is wired in by T-14.

use std::io::IsTerminal;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stdin = std::io::stdin();
    let is_tty = stdin.is_terminal();
    let code = usenaut_cli::run_with_terminals(
        &args,
        &usenaut_core::paths::process_env,
        &mut stdin.lock(),
        is_tty,
        std::io::stdout().is_terminal(),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    std::process::exit(code);
}
