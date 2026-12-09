//! Usenaut CLI adapter. Argument parsing and the terminal UI arrive with T-13; today it
//! only proves the binary links.

/// Run the CLI with the given arguments (without the program name) and return the
/// process exit code.
pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("usenaut {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    eprintln!("usenaut: no commands are available yet (try --version)");
    2
}
