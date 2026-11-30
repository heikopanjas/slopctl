//! End-to-end smoke test of the compiled binary
//!
//! The only top-level test file: `main()` runs only inside the real binary, and Cargo builds
//! the binary for tests in this directory alone. All other tests live in `src/<module>/tests.rs`.

#![allow(clippy::bool_comparison)]

use std::process::Command;

#[test]
fn test_binary_reports_version_and_usage_errors() -> std::io::Result<()>
{
    let binary = env!("CARGO_BIN_EXE_slopctl");

    let version = Command::new(binary).arg("--version").output()?;
    assert!(version.status.success() == true);
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")) == true);

    let usage_error = Command::new(binary).arg("nonsense").output()?;
    assert_eq!(usage_error.status.code(), Some(2), "clap usage errors exit with code 2");
    Ok(())
}
