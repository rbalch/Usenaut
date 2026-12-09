//! Usenaut MCP server adapter. Translates MCP calls to core calls and nothing else.
//! The real server arrives with T-14.

/// MCP server errors.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The server is not implemented yet.
    #[error("the MCP server is not yet available")]
    NotYetAvailable,
}

/// Run the MCP server over stdio. Stubbed until T-14.
pub async fn serve() -> Result<(), Error> {
    Err(Error::NotYetAvailable)
}
