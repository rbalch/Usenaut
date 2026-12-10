//! Acceptance tests for RL-01: the CLI's version string.
//!
//! The binary lives in the root package, so these tests run it through `cargo run`
//! with `USENAUT_VERSION` removed, which selects the `-dev` fallback.

use std::error::Error;
use std::path::Path;
use std::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

const DEV_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "-dev");

fn run_flag(flag: &str) -> Result<(String, Option<i32>), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .ok_or("workspace root not found")?;
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let out = Command::new(cargo)
        .current_dir(root)
        .env_remove("USENAUT_VERSION")
        .args(["run", "-q", "-p", "usenaut", "--", flag])
        .output()?;
    Ok((String::from_utf8(out.stdout)?, out.status.code()))
}

#[test]
fn version_fn_falls_back_to_dev_version() -> TestResult {
    assert_eq!(usenaut_cli::version(), DEV_VERSION);
    Ok(())
}

#[test]
fn long_flag_prints_dev_version() -> TestResult {
    let (stdout, code) = run_flag("--version")?;
    assert_eq!(stdout, format!("usenaut {DEV_VERSION}\n"));
    assert_eq!(code, Some(0));
    Ok(())
}

#[test]
fn short_flag_prints_dev_version() -> TestResult {
    let (stdout, code) = run_flag("-V")?;
    assert_eq!(stdout, format!("usenaut {DEV_VERSION}\n"));
    assert_eq!(code, Some(0));
    Ok(())
}
