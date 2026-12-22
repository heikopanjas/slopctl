//! CLI argument definitions shared between the binary and build script

use clap::{CommandFactory, Parser, Subcommand, ValueEnum};

/// Supported shells for completion generation
#[derive(Clone, Copy, ValueEnum)]
pub enum ShellType
{
    Bash,
    Fish,
    Powershell,
    Zsh
}

impl From<ShellType> for clap_complete::Shell
{
    fn from(shell: ShellType) -> Self
    {
        match shell
        {
            | ShellType::Bash => clap_complete::Shell::Bash,
            | ShellType::Fish => clap_complete::Shell::Fish,
            | ShellType::Powershell => clap_complete::Shell::PowerShell,
            | ShellType::Zsh => clap_complete::Shell::Zsh
        }
    }
}

#[derive(Parser)]
#[command(name = "slopctl")]
#[command(about = "A manager for coding agent instruction files", long_about = None)]
#[command(version)]
pub struct Cli
{
    #[command(subcommand)]
    pub command: Commands
}

impl Cli
{
    /// Returns the clap `Command` for use in man page and completion generation
    pub fn command() -> clap::Command
    {
        <Self as CommandFactory>::command()
    }
}

#[derive(Subcommand)]
pub enum Commands
{
    /// Initialize agent instructions and skills for a project
    Init
    {
        /// Programming language or framework to install (repeat init to add another)
        #[arg(short, long)]
        lang: Option<String>,

        /// AI coding agent from templates.yml
        #[arg(short, long)]
        agent: Option<String>,

        /// Custom mission statement (use @filename to read from file)
        #[arg(short, long)]
        mission: Option<String>,

        /// Reinstall what is already installed, and replace files you modified, files slopctl did not install, and a customized AGENTS.md
        #[arg(short, long, default_value = "false")]
        force: bool,

        /// Preview changes without applying them
        #[arg(short = 'n', long, default_value = "false")]
        dry_run: bool
    },
    /// Manage global template catalog
    Templates
    {
        /// Download or update global templates from source
        #[arg(short, long, default_value = "false")]
        update: bool,

        /// Show available agents, languages, and skills
        #[arg(short, long, default_value = "false")]
        list: bool,

        /// Verify local templates: YAML validity, file integrity, and source freshness
        #[arg(short = 'V', long, default_value = "false")]
        verify: bool,

        /// With --verify, fail when the source cannot be reached instead of warning
        #[arg(long, default_value = "false", requires = "verify")]
        strict: bool,

        /// Path or URL to use as source (applies to --update and --verify)
        #[arg(short, long)]
        from: Option<String>,

        /// Preview changes without applying them
        #[arg(short = 'n', long, default_value = "false", requires = "update")]
        dry_run: bool
    },
    /// Manage global agent defaults catalog
    Agents
    {
        /// Download or update global agent defaults from source
        #[arg(short, long, default_value = "false")]
        update: bool,

        /// Show known agents and their default locations
        #[arg(short, long, default_value = "false")]
        list: bool,

        /// Verify local agent defaults: YAML validity and source freshness
        #[arg(short = 'V', long, default_value = "false")]
        verify: bool,

        /// With --verify, fail when the source cannot be reached instead of warning
        #[arg(long, default_value = "false", requires = "verify")]
        strict: bool,

        /// Path or URL to use as source (applies to --update and --verify)
        #[arg(short, long)]
        from: Option<String>,

        /// Preview changes without applying them
        #[arg(short = 'n', long, default_value = "false", requires = "update")]
        dry_run: bool
    },
    /// Remove installed files from the current workspace
    Remove
    {
        /// AI coding agent from templates.yml
        #[arg(short, long, conflicts_with = "purge")]
        agent: Option<String>,

        /// Programming language or framework from templates.yml
        #[arg(short, long, conflicts_with = "purge")]
        lang: Option<String>,

        /// Template system id (e.g. a template layer): remove every file it provided
        #[arg(short, long, conflicts_with_all = ["agent", "lang", "all", "purge"])]
        source: Option<String>,

        /// Remove all agent files and skills; AGENTS.md is kept
        #[arg(long, default_value = "false", conflicts_with = "purge")]
        all: bool,

        /// Remove everything slopctl installed, including AGENTS.md.
        /// A customized AGENTS.md is preserved unless --force is also given.
        #[arg(long, default_value = "false")]
        purge: bool,

        /// Also delete installed files you modified; with --purge, also a customized AGENTS.md and
        /// changelog files. Files slopctl did not install and files outside the workspace are never deleted.
        #[arg(short, long, default_value = "false")]
        force: bool,

        /// Answer the confirmation prompt with yes
        #[arg(short, long, default_value = "false")]
        yes: bool,

        /// Preview what would be removed without making changes
        #[arg(short = 'n', long, default_value = "false")]
        dry_run: bool
    },
    /// Generate shell completions
    Completions
    {
        /// Shell to generate completions for
        #[arg(value_enum)]
        shell: ShellType
    },
    /// Check workspace for stale or broken managed files
    Doctor
    {
        /// Automatically fix detected issues where possible
        #[arg(short, long, default_value = "false")]
        fix: bool,

        /// Preview the fixes without applying them (requires --fix)
        #[arg(short = 'n', long, default_value = "false", requires = "fix")]
        dry_run: bool,

        /// Print every checked file and its result
        #[arg(short, long, default_value = "false")]
        verbose: bool,

        /// Retired in v27.0.0; kept hidden for one version to say so
        #[arg(long, default_value = "false", hide = true)]
        smart: bool
    },
    /// Show the template changes waiting for review, as plain unified diffs to hand to a person or a coding agent
    Diff
    {
        /// Workspace files to show; all of them when none is given
        paths: Vec<String>,

        /// Print only the files and AGENTS.md sections that differ
        #[arg(long, default_value = "false")]
        name_only: bool,

        /// Show everything 'update --force' would change, your own edits whose template did not change included
        #[arg(short, long, default_value = "false")]
        all: bool
    },
    /// Mark the template changes 'diff' shows for your edited files and sections as reviewed, keeping your text
    Resolve
    {
        /// Workspace files to resolve; all of them when none is given
        paths: Vec<String>,

        /// List what would be resolved without recording it
        #[arg(short = 'n', long, default_value = "false")]
        dry_run: bool
    },
    /// Show workspace status
    Status
    {
        /// Show managed file list
        #[arg(short, long, default_value = "false")]
        verbose: bool
    },
    /// Retired in v27.0.0 (`update` and `diff` replace it); kept hidden for one version to say so
    #[command(hide = true, disable_help_flag = true)]
    Merge
    {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, hide = true)]
        args: Vec<String>
    },
    /// Refresh installed templates from the global catalog (whole workspace, or --file/--skill selections)
    Update
    {
        /// Workspace file path to refresh (repeatable)
        #[arg(long)]
        file: Vec<String>,

        /// Skill name to refresh (repeatable)
        #[arg(short, long)]
        skill: Vec<String>,

        /// Programming language or framework scope (defaults to the installed language)
        #[arg(short, long)]
        lang: Option<String>,

        /// AI coding agent scope (defaults to the installed agents; must be installed)
        #[arg(short, long)]
        agent: Option<String>,

        /// Overwrite locally customized or untracked files
        #[arg(short, long, default_value = "false")]
        force: bool,

        /// Preview changes without applying them
        #[arg(short = 'n', long, default_value = "false")]
        dry_run: bool
    },
    /// Retired in v27.0.0 together with the model catalog; kept hidden for one version to say so
    #[command(hide = true, disable_help_flag = true)]
    Models
    {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, hide = true)]
        args: Vec<String>
    },
    /// Manage configuration
    Config
    {
        /// Configuration key to get (e.g., templates.uri)
        #[arg(conflicts_with_all = ["set", "list", "delete"])]
        key: Option<String>,

        /// Set a configuration value: --set <key> <value>
        #[arg(short, long, num_args = 2, value_names = ["KEY", "VALUE"], action = clap::ArgAction::Set, conflicts_with_all = ["list", "delete"])]
        set: Vec<String>,

        /// List all configuration values
        #[arg(short, long, default_value = "false", conflicts_with = "delete")]
        list: bool,

        /// With --list, also list every key that is not set
        #[arg(short, long, default_value = "false", requires = "list")]
        all: bool,

        /// Delete a configuration key
        #[arg(short, long)]
        delete: Option<String>,

        /// Operate on the global config (~/.config/slopctl/config.yml) instead of the workspace config
        #[arg(short = 'g', long, default_value = "false")]
        global: bool
    }
}

// `build.rs` also includes this file through `#[path]`, where a plain `mod tests;` would resolve to
// `src/tests.rs`; the explicit path points to the same file from both places.
#[cfg(test)]
#[path = "cli/tests.rs"]
mod tests;
