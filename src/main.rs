//! Usenaut: a preference-aware Easynews client.
//!
//! Entry point only: it hands off to the CLI adapter. The MCP server (`usenaut_mcp::serve`)
//! is wired in by T-14.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = usenaut_cli::run(
        &args,
        &usenaut_core::paths::process_env,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    std::process::exit(code);
}
