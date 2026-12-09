//! Usenaut: a preference-aware Easynews client.
//!
//! Entry point only. The CLI, the MCP server, the Easynews client, the preference store
//! and the LLM selector arrive through planned tasks; see `tasks/` and `docs/specs/`.

fn main() {
    println!("usenaut {}", env!("CARGO_PKG_VERSION"));
}
