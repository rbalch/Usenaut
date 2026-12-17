//! The `usenaut` binary itself: `main` hands its arguments to the CLI and exits with its code.

use std::process::Command;

#[test]
fn the_binary_runs_the_cli_and_exits_with_its_code() -> Result<(), Box<dyn std::error::Error>> {
    let empty = tempfile::tempdir()?;
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_usenaut"));
        command
            .env_clear()
            .env("HOME", empty.path())
            .env("XDG_CONFIG_HOME", empty.path())
            .env("XDG_DATA_HOME", empty.path());
        command
    };
    let version = command().arg("--version").output()?;
    assert!(version.status.success());
    assert!(String::from_utf8(version.stdout)?.starts_with("usenaut "));

    // Bare text is a request. No arguments still give clap's missing-text error.
    let bad = command().output()?;
    assert_eq!(bad.status.code(), Some(2));
    let error = String::from_utf8(bad.stderr)?;
    assert!(
        error.contains("required arguments") && error.contains("<TEXT>"),
        "{error}"
    );
    Ok(())
}
