#![allow(clippy::bool_comparison)]

use std::process::ExitCode;

fn main() -> ExitCode
{
    slopctl::app::run_from_args(std::env::args_os())
}
