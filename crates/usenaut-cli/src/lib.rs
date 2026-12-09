//! Usenaut CLI adapter. Argument parsing and the terminal UI arrive with T-13; today it
//! only proves the binary links.

/// The version string: the `USENAUT_VERSION` stamped in by the Nix build, or
/// `<CARGO_PKG_VERSION>-dev` for a plain cargo build.
pub const fn version() -> &'static str {
    match option_env!("USENAUT_VERSION") {
        Some(v) => v,
        None => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
    }
}

/// Run the CLI with the given arguments (without the program name) and return the
/// process exit code.
pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("usenaut {}", version());
        return 0;
    }
    eprintln!("usenaut: no commands are available yet (try --version)");
    2
}
