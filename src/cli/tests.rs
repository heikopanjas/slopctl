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
