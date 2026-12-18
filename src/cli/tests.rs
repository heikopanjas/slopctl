use super::*;

#[test]
fn test_shell_type_converts_to_every_clap_complete_shell()
{
    assert_eq!(clap_complete::Shell::from(ShellType::Bash), clap_complete::Shell::Bash);
    assert_eq!(clap_complete::Shell::from(ShellType::Fish), clap_complete::Shell::Fish);
    assert_eq!(clap_complete::Shell::from(ShellType::Powershell), clap_complete::Shell::PowerShell);
    assert_eq!(clap_complete::Shell::from(ShellType::Zsh), clap_complete::Shell::Zsh);
}

#[test]
fn test_cli_definition_is_consistent()
{
    Cli::command().debug_assert();
}

#[test]
fn test_config_modes_are_mutually_exclusive()
{
    // Regression (SPEC-03): the modes were evaluated in a fixed order and the rest was ignored.
    let parse = |args: &[&str]| Cli::try_parse_from(std::iter::once("slopctl").chain(args.iter().copied()));
    assert!(parse(&["config", "templates.uri", "--list"]).is_err() == true);
    assert!(parse(&["config", "--set", "a", "b", "--set", "c", "d"]).is_err() == true, "--set is allowed once");
    assert!(parse(&["config", "--list", "--delete", "x"]).is_err() == true);
    assert!(parse(&["config", "--set", "a", "b", "--delete", "x"]).is_err() == true);
    assert!(parse(&["config", "--set", "a", "b", "--global"]).is_ok() == true);
    assert!(parse(&["config", "--all"]).is_err() == true, "--all needs --list");
    assert!(parse(&["config", "--list", "--all"]).is_ok() == true);
}

#[test]
fn test_doctor_dry_run_requires_fix_and_merge_partial_flags_conflict()
{
    let parse = |args: &[&str]| Cli::try_parse_from(std::iter::once("slopctl").chain(args.iter().copied()));
    // Regression (SPEC-44): 'doctor --dry-run' without '--fix' was silently ignored.
    assert!(parse(&["doctor", "--dry-run"]).is_err() == true);
    assert!(parse(&["doctor", "--fix", "--dry-run"]).is_ok() == true);
    assert!(parse(&["merge", "--resume", "--discard-partial"]).is_err() == true);
    assert!(parse(&["merge", "--resume"]).is_ok() == true);
}
