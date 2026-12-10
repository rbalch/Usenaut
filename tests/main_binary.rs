//! The `usenaut` binary itself: `main` hands its arguments to the CLI and exits with its code.

use std::process::Command;

#[test]
fn the_binary_runs_the_cli_and_exits_with_its_code() -> Result<(), Box<dyn std::error::Error>> {
    let version = Command::new(env!("CARGO_BIN_EXE_usenaut"))
        .arg("--version")
        .output()?;
    assert!(version.status.success());
    assert!(String::from_utf8(version.stdout)?.starts_with("usenaut "));

    // A usage error exits 2, so the exit code is the CLI's, not a constant.
    let bad = Command::new(env!("CARGO_BIN_EXE_usenaut"))
        .arg("no-such-command")
        .output()?;
    assert_eq!(bad.status.code(), Some(2));
    Ok(())
}
