//! Integration tests exercising init→remove sequences across all three
//! canonical test agent archetypes (bogus, fake, foobar) and both synthetic
//! languages (Rust++, CppScript).

use std::{collections::BTreeMap, fs, path::Path};

use crate::{
    MergeOptions, TemplateManager, UpdateOptions,
    agent_defaults::AGENT_DEFAULTS_FILE,
    file_tracker::FileTracker,
    model_defaults::MODEL_DEFAULTS_FILE,
    template_engine::{TEMPLATE_MARKER, markers::CHANGELOG_MARKER},
    test_support::RecordInstallation
};

// ── Fixture ──────────────────────────────────────────────────────────────────

/// Self-contained config directory for integration tests.
///
/// Holds a populated `config_dir` TempDir with templates.yml,
/// agent-defaults.yml, AGENTS.md, and every source file referenced by the
/// template config.  Each test creates its own fixture to avoid cross-test
/// contamination.
struct IntegrationFixture
{
    config_dir:     tempfile::TempDir,
    workspace:      tempfile::TempDir,
    /// Directory the fixture's commands run in; the fixture's own workspace unless overridden
    workspace_path: std::path::PathBuf
}

impl IntegrationFixture
{
    fn new() -> anyhow::Result<Self>
    {
        let config_dir = tempfile::TempDir::new()?;
        let d = config_dir.path();

        // ── templates.yml ────────────────────────────────────────────────
        fs::write(
            d.join("templates.yml"),
            r#"version: 5

main:
  source: AGENTS.md
  target: '$workspace/AGENTS.md'

agents:
  bogus:
    instructions:
      - source: bogus/instructions.md
        target: '$workspace/.bogus/instructions.md'
  fake:
    prompts:
      - source: fake/commands/init-session.md
        target: '$workspace/.fake/commands/init-session.md'
  foobar: {}

shared:
  cmake:
    files:
      - source: cmake-hint.md
        target: '$instructions'
    skills:
      - source: 'skills/cmake-build-commands'

languages:
  Rust++:
    files:
      - source: rpp-format.toml
        target: '$workspace/.rpp.toml'
      - source: shared-gitignore
        target: '$workspace/.gitignore'
      - source: rpp-hint.md
        target: '$instructions'
    skills:
      - source: 'skills/rpp-coding-conventions'
  CppScript:
    includes: [cmake]
    files:
      - source: cppscript-format.json
        target: '$workspace/.cppscript-format'
      - source: shared-gitignore
        target: '$workspace/.gitignore'

skills:
  - source: 'skills/git-workflow'
  - source: 'skills/semantic-versioning'

integration:
  git:
    files:
      - source: git-workflow-summary.md
        target: '$instructions'
  updates:
    files:
      - source: UPDATES.md
        target: '$workspace/UPDATES.md'
      - source: recent-updates-summary.md
        target: '$instructions'

principles:
  - source: core-principles.md
    target: '$instructions'

mission:
  - source: mission-statement.md
    target: '$instructions'
"#
        )?;

        // ── AGENTS.md source with marker + insertion points ──────────────
        fs::write(
            d.join("AGENTS.md"),
            format!(
                "{}\n# Project\n\n<!-- {{preamble}} -->\n\n<!-- {{mission}} -->\n\n<!-- {{principles}} -->\n\n<!-- {{languages}} -->\n\n<!-- {{integration}} -->\n",
                TEMPLATE_MARKER
            )
        )?;

        // ── agent-defaults.yml ───────────────────────────────────────────
        fs::write(
            d.join(AGENT_DEFAULTS_FILE),
            r#"version: 2
agents:
  - name: bogus
    markers:
      - .bogus
    prompt_dir: '$workspace/.bogus/prompts'
    skill_dir: '$workspace/.bogus/skills'
    reads_cross_client_skills: false
  - name: fake
    markers:
      - .fake
    prompt_dir: '$workspace/.fake/commands'
    skill_dir: '$workspace/.fake/skills'
    reads_cross_client_skills: true
  - name: foobar
    markers:
      - .foobar
    prompt_dir: '$workspace/.foobar/commands'
    skill_dir: '$workspace/.agents/skills'
    reads_cross_client_skills: true
"#
        )?;

        // ── model-defaults.yml ───────────────────────────────────────────
        fs::write(
            d.join(MODEL_DEFAULTS_FILE),
            r#"version: 1
providers:
  - name: ollama
    endpoint: http://localhost:11434/api/chat
    models_endpoint: http://localhost:11434/api/tags
    default_model: test-ollama-model
    api: ollama
    max_tokens: 1024
"#
        )?;

        // ── Agent source files ───────────────────────────────────────────
        fs::create_dir_all(d.join("bogus"))?;
        fs::write(d.join("bogus/instructions.md"), "# Bogus instructions\n")?;

        fs::create_dir_all(d.join("fake/commands"))?;
        fs::write(d.join("fake/commands/init-session.md"), "# Fake init-session\n")?;

        // ── Language source files ────────────────────────────────────────
        fs::write(d.join("rpp-format.toml"), "max_width = 167\n")?;
        fs::write(d.join("rpp-hint.md"), "## Rust++ Conventions\n")?;
        fs::write(d.join("cppscript-format.json"), "{}\n")?;
        fs::write(d.join("shared-gitignore"), "target/\n")?;
        fs::write(d.join("cmake-hint.md"), "## CMake Conventions\n")?;

        // ── Fragment source files ────────────────────────────────────────
        fs::write(d.join("git-workflow-summary.md"), "## Git Workflow\n")?;
        fs::write(d.join("recent-updates-summary.md"), "## Recent Updates\n")?;
        fs::write(d.join("core-principles.md"), "## Principles\n")?;
        fs::write(d.join("mission-statement.md"), "## Mission\n")?;

        // ── Changelog-marker file (user-owned log tail below the marker) ─
        fs::write(d.join("UPDATES.md"), format!("# Recent Updates & Decisions\n\n{}\n\n### 2025-01-01 (v0.1.0, seed)\n\n- seed entry\n", CHANGELOG_MARKER))?;

        // ── Skill directories ────────────────────────────────────────────
        for skill in &["git-workflow", "semantic-versioning", "rpp-coding-conventions", "cmake-build-commands"]
        {
            let skill_dir = d.join("skills").join(skill);
            fs::create_dir_all(&skill_dir)?;
            fs::write(skill_dir.join("SKILL.md"), format!("---\nname: {skill}\n---\n# {skill}\n"))?;
        }

        let workspace = tempfile::TempDir::new()?;
        let workspace_path = workspace.path().to_path_buf();
        Ok(Self { config_dir, workspace, workspace_path })
    }

    /// The fixture's own empty workspace directory
    fn workspace(&self) -> &tempfile::TempDir
    {
        &self.workspace
    }

    /// Runs the fixture's commands in `path` instead of its own workspace
    fn with_workspace(mut self, path: std::path::PathBuf) -> Self
    {
        self.workspace_path = path;
        self
    }

    fn manager(&self) -> TemplateManager
    {
        crate::test_support::manager_in(self.config_dir.path(), &self.workspace_path)
    }

    fn init(&self, agent: Option<&str>, lang: Option<&str>) -> anyhow::Result<()>
    {
        let options = UpdateOptions { lang, agent, ..Default::default() };
        self.manager().init(&options)
    }

    fn init_force(&self, agent: Option<&str>, lang: Option<&str>) -> anyhow::Result<()>
    {
        let options = UpdateOptions { lang, agent, force: true, ..Default::default() };
        self.manager().init(&options)
    }

    fn remove_all(&self) -> anyhow::Result<()>
    {
        self.manager().remove(None, None, true, false, &mut crate::utils::AssumeYes)
    }

    fn remove_agent(&self, agent: &str) -> anyhow::Result<()>
    {
        self.manager().remove(Some(agent), None, true, false, &mut crate::utils::AssumeYes)
    }

    fn remove_lang(&self, lang: &str) -> anyhow::Result<()>
    {
        self.manager().remove(None, Some(lang), true, false, &mut crate::utils::AssumeYes)
    }

    fn doctor(&self, fix: bool, dry_run: bool) -> anyhow::Result<()>
    {
        self.manager().doctor(fix, dry_run, false, false)
    }

    fn merge_dry_run(&self, agent: Option<&str>, lang: Option<&str>) -> anyhow::Result<()>
    {
        let options = MergeOptions { lang, agent, mission: None, ..Default::default() };
        self.manager().merge(&options, true, false, false)
    }

    fn verify(&self) -> anyhow::Result<()>
    {
        let source = record_cache_as_fetched(self.config_dir.path())?;
        let source = source.path().to_string_lossy().into_owned();
        self.manager().verify_from(Some(&crate::CatalogSource::uri(&source)), &crate::CatalogSource::uri(&source), false)
    }

    fn status(&self) -> anyhow::Result<()>
    {
        self.manager().status(false)
    }
}

// ── Single-operation sanity ──────────────────────────────────────────────────

#[test]
fn test_init_bogus_with_rpp() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    // Filesystem assertions
    assert!(workspace.path().join("AGENTS.md").exists() == true, "AGENTS.md must be created");
    assert!(workspace.path().join(".bogus/instructions.md").exists() == true, "agent instruction file must exist");
    assert!(workspace.path().join(".rpp.toml").exists() == true, "language config file must exist");

    // Native-only agent: skills go to .bogus/skills/, NOT .agents/skills/
    let bogus_skills = workspace.path().join(".bogus/skills");
    assert!(bogus_skills.exists() == true, "native skill dir must exist for bogus");
    assert!(has_skill_md_under(&bogus_skills) == true, "skills must be installed in .bogus/skills/");

    // Tracker assertions use the fixture workspace, the same path the commands ran in
    let cwd = workspace.path().to_path_buf();
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    assert_eq!(tracker.get_installed_languages().into_iter().next(), Some("Rust++".to_string()));

    Ok(())
}

#[test]
fn test_init_fake_with_rpp() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    // Filesystem assertions
    assert!(workspace.path().join("AGENTS.md").exists() == true);
    assert!(workspace.path().join(".fake/commands/init-session.md").exists() == true, "agent prompt must exist");
    assert!(workspace.path().join(".rpp.toml").exists() == true);

    // Cross-client agent: skills go to .agents/skills/, NOT .fake/skills/
    let cross_client_skills = workspace.path().join(".agents/skills");
    assert!(cross_client_skills.exists() == true, "cross-client skill dir must exist");
    assert!(has_skill_md_under(&cross_client_skills) == true, "skills must be installed in .agents/skills/");

    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert_eq!(tracker.get_installed_languages().into_iter().next(), Some("Rust++".to_string()));

    Ok(())
}

#[test]
fn test_init_foobar_with_cppscript() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("foobar"), Some("CppScript"))?;

    assert!(workspace.path().join("AGENTS.md").exists() == true);
    assert!(workspace.path().join(".cppscript-format").exists() == true, "CppScript config must exist");

    // foobar's skill_dir IS .agents/skills (cross-client-only archetype)
    let cross_client_skills = workspace.path().join(".agents/skills");
    assert!(cross_client_skills.exists() == true);
    assert!(has_skill_md_under(&cross_client_skills) == true);

    // CppScript includes cmake shared group — cmake-build-commands skill must be present
    assert!(cross_client_skills.join("cmake-build-commands/SKILL.md").exists() == true, "cmake skill inherited via shared include must exist");

    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert_eq!(tracker.get_installed_languages().into_iter().next(), Some("CppScript".to_string()));

    Ok(())
}

// ── Remove preserves sibling scope ───────────────────────────────────────────

#[test]
fn test_init_then_remove_agent_preserves_lang() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    // Verify init succeeded
    assert!(workspace.path().join(".fake/commands/init-session.md").exists() == true);
    assert!(workspace.path().join(".rpp.toml").exists() == true);

    // Remove agent only
    fixture.remove_agent("fake")?;

    // Agent artifacts must be gone
    assert!(workspace.path().join(".fake/commands/init-session.md").exists() == false, "agent prompt must be deleted");

    // Language artifacts must survive
    assert!(workspace.path().join(".rpp.toml").exists() == true, "language config must survive agent removal");
    assert!(workspace.path().join("AGENTS.md").exists() == true, "AGENTS.md must survive agent removal");

    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert_eq!(tracker.get_installed_languages().into_iter().next(), Some("Rust++".to_string()), "tracker must still report language");

    Ok(())
}

#[test]
fn test_init_then_remove_lang_preserves_agent() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("CppScript"))?;

    assert!(workspace.path().join(".bogus/instructions.md").exists() == true);
    assert!(workspace.path().join(".cppscript-format").exists() == true);

    fixture.remove_lang("CppScript")?;

    // Language artifacts must be gone
    assert!(workspace.path().join(".cppscript-format").exists() == false, "language file must be deleted");

    // Agent artifacts must survive
    assert!(workspace.path().join(".bogus/instructions.md").exists() == true, "agent file must survive lang removal");
    assert!(workspace.path().join("AGENTS.md").exists() == true, "AGENTS.md must survive lang removal");

    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker.get_installed_languages().into_iter().next().is_none() == true, "tracker must report no language after removal");

    Ok(())
}

#[test]
fn test_init_then_remove_agent_then_remove_lang_leaves_clean() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    fixture.remove_agent("fake")?;
    fixture.remove_lang("Rust++")?;

    // Only AGENTS.md should remain (it is never deleted by remove --agent or --lang)
    assert!(workspace.path().join("AGENTS.md").exists() == true, "AGENTS.md must survive both removals");
    assert!(workspace.path().join(".rpp.toml").exists() == false, "language file must be gone");
    assert!(workspace.path().join(".fake").exists() == false, "agent marker dir must be gone");

    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker.get_installed_languages().into_iter().next().is_none() == true);

    let agent_entries = tracker.get_entries_by_category("agent");
    assert!(agent_entries.is_empty() == true, "no agent entries should remain in tracker");

    Ok(())
}

// ── Agent switching ──────────────────────────────────────────────────────────

#[test]
fn test_init_cross_client_then_native_places_skills() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    // First: install cross-client agent → skills go to .agents/skills/
    fixture.init(Some("fake"), Some("Rust++"))?;
    let cross_client_skills = workspace.path().join(".agents/skills");
    assert!(has_skill_md_under(&cross_client_skills) == true, "cross-client skills must exist after first init");

    // Second: install native-only agent → skills must be placed into .bogus/skills/ too
    fixture.init(Some("bogus"), Some("Rust++"))?;
    let native_skills = workspace.path().join(".bogus/skills");
    assert!(has_skill_md_under(&native_skills) == true, "skills must be placed into .bogus/skills/ for a native-only agent");

    Ok(())
}

#[test]
fn test_init_agent_then_different_agent_coexist() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    // First: install native-only agent with a language
    fixture.init(Some("bogus"), Some("Rust++"))?;
    assert!(workspace.path().join(".bogus/instructions.md").exists() == true);

    // Second: install cross-client agent (agent-only, no lang)
    fixture.init(Some("fake"), None)?;
    assert!(workspace.path().join(".fake/commands/init-session.md").exists() == true);

    // Both agent marker dirs must exist
    assert!(workspace.path().join(".bogus").exists() == true, "bogus marker must survive second init");
    assert!(workspace.path().join(".fake").exists() == true, "fake marker must exist after second init");

    // Both agents have tracked files
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    let agent_entries = tracker.get_entries_by_category("agent");
    assert!(agent_entries.len() >= 2, "both agents should have tracked entries");

    Ok(())
}

// ── Multi-language installation ──────────────────────────────────────────────

#[test]
fn test_update_skill_resolves_every_installed_language() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(Some("fake"), Some("CppScript"))?;
    let skill = workspace.path().join(".agents/skills/rpp-coding-conventions/SKILL.md");
    fs::remove_file(&skill)?;

    // CppScript sorts first; the Rust++ skill is still found without --lang (SPEC-32).
    fixture.manager().update_partial(&[], &["rpp-coding-conventions".to_string()], None, None, false, false)?;
    assert!(skill.is_file() == true, "the skill of the second installed language is refreshed");
    Ok(())
}

#[test]
fn test_init_lang_then_different_lang_succeeds_when_targets_do_not_conflict() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;
    assert_eq!(FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_installed_languages().into_iter().next(), Some("Rust++".to_string()));

    fixture.init(Some("fake"), Some("CppScript"))?;

    assert!(workspace.path().join(".rpp.toml").exists() == true, "first language file must remain");
    assert!(workspace.path().join(".cppscript-format").exists() == true, "second language file must be installed");
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    let installed = tracker.get_installed_languages();
    assert_eq!(installed, vec!["CppScript".to_string(), "Rust++".to_string()]);
    let gitignore_meta = tracker.get_metadata(&workspace.path().join(".gitignore")).ok_or_else(|| anyhow::anyhow!("missing shared gitignore metadata"))?;
    assert_eq!(gitignore_meta.lang, vec!["CppScript".to_string(), "Rust++".to_string()]);
    assert_eq!(gitignore_meta.ref_count, 2);

    Ok(())
}

#[test]
fn test_init_second_lang_blocks_conflicting_shared_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    fs::write(fixture.config_dir.path().join("cppscript-gitignore"), "build/\n")?;
    let templates_path = fixture.config_dir.path().join("templates.yml");
    let templates = fs::read_to_string(&templates_path)?;
    let updated = templates.replace(
        "      - source: cppscript-format.json\n        target: '$workspace/.cppscript-format'\n      - source: shared-gitignore\n        target: \
         '$workspace/.gitignore'",
        "      - source: cppscript-format.json\n        target: '$workspace/.cppscript-format'\n      - source: cppscript-gitignore\n        target: \
         '$workspace/.gitignore'"
    );
    fs::write(&templates_path, updated)?;

    let result = fixture.init(Some("fake"), Some("CppScript"));

    assert!(result.is_err() == true, "different shared file content must be rejected");
    let message = result.unwrap_err().to_string();
    assert!(message.contains(".gitignore") == true);
    assert!(message.contains("slopctl merge") == true);
    assert!(workspace.path().join(".cppscript-format").exists() == false, "failed preflight must not write second language files");

    Ok(())
}

#[test]
fn test_remove_lang_then_init_different_lang_succeeds() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;
    assert!(workspace.path().join(".rpp.toml").exists() == true);
    assert!(workspace.path().join(".gitignore").exists() == true);
    assert!(workspace.path().join(".agents/skills/rpp-coding-conventions/SKILL.md").exists() == true);

    fixture.remove_lang("Rust++")?;
    assert!(workspace.path().join(".rpp.toml").exists() == false);
    assert!(workspace.path().join(".gitignore").exists() == false);
    assert!(workspace.path().join(".agents/skills/rpp-coding-conventions/SKILL.md").exists() == false);
    assert!(FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_installed_languages().into_iter().next().is_none() == true);

    // Now a different language must be accepted
    fixture.init(Some("fake"), Some("CppScript"))?;
    assert!(workspace.path().join(".cppscript-format").exists() == true, "new language file must appear");
    assert!(workspace.path().join(".gitignore").exists() == true, "new language's shared file must appear");
    assert!(workspace.path().join(".agents/skills/cmake-build-commands/SKILL.md").exists() == true, "included language skill must appear");
    assert!(workspace.path().join(".agents/skills/rpp-coding-conventions/SKILL.md").exists() == false, "removed language skill must stay absent");
    assert_eq!(FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_installed_languages().into_iter().next(), Some("CppScript".to_string()));

    Ok(())
}

// ── Cross-client cleanup edge cases ──────────────────────────────────────────

#[test]
fn test_remove_last_cross_client_cleans_agents_skills() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    let cross_client_dir = workspace.path().join(".agents/skills");
    assert!(cross_client_dir.exists() == true, "cross-client skills must exist after init");

    // Track a language skill manually so we can verify it survives
    let lang_skill_dir = cross_client_dir.join("rpp-coding-conventions");
    assert!(lang_skill_dir.exists() == true, "language skill must be installed");

    // Remove fake — it is the last (only) cross-client agent
    fixture.remove_agent("fake")?;

    // Top-level skills are still referenced by the language install, so removing
    // the last cross-client agent must not delete them.
    let git_skill = cross_client_dir.join("git-workflow/SKILL.md");
    assert!(git_skill.exists() == true, "top-level skill must survive while still language-owned");

    // Language skills must survive (owned by Rust++, not by the agent)
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert_eq!(tracker.get_installed_languages().into_iter().next(), Some("Rust++".to_string()), "language must still be installed");

    Ok(())
}

#[test]
fn test_remove_one_cross_client_preserves_agents_skills() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    // Install two cross-client agents
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(Some("foobar"), None)?;

    let cross_client_dir = workspace.path().join(".agents/skills");
    assert!(cross_client_dir.exists() == true);

    let git_skill = cross_client_dir.join("git-workflow/SKILL.md");
    assert!(git_skill.exists() == true, "top-level skill must exist before removal");

    // Remove fake — foobar still reads .agents/skills/
    fixture.remove_agent("fake")?;

    assert!(git_skill.exists() == true, "top-level skill must survive when another cross-client agent remains");
    assert!(workspace.path().join(".foobar").exists() == true, "foobar marker must still exist");

    Ok(())
}

// ── Doctor after init ────────────────────────────────────────────────────────

#[test]
fn test_doctor_clean_after_init() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    let entries_before = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_entries().len();

    // Doctor on a clean workspace must succeed and not modify the tracker
    fixture.doctor(false, false)?;

    let entries_after = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_entries().len();
    assert_eq!(entries_before, entries_after, "doctor must not modify tracker on a clean workspace");

    Ok(())
}

#[test]
fn test_doctor_detects_missing_file_after_deletion() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    let cwd = workspace.path().to_path_buf();
    let rpp_file = cwd.join(".rpp.toml");
    assert!(rpp_file.exists() == true);
    fs::remove_file(&rpp_file)?;

    // Doctor without fix: succeeds (prints issues but doesn't return Err)
    fixture.doctor(false, false)?;

    // The tracker still has the entry (fix was not requested)
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&rpp_file).is_some() == true, "tracker must still have the stale entry before fix");

    // A dry run restores nothing.
    fixture.doctor(true, true)?;
    assert!(rpp_file.exists() == false);

    // Regression (SPEC-44): --fix dropped the entry instead of restoring a file the catalog still provides.
    fixture.doctor(true, false)?;
    assert!(rpp_file.exists() == true, "doctor --fix restores the file from the template cache");
    let tracker_after = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    assert_eq!(tracker_after.check_modification(&rpp_file)?, crate::file_tracker::FileStatus::Unmodified);

    Ok(())
}

#[test]
fn test_doctor_fix_prunes_files_the_catalog_dropped_and_leaves_agents_md_to_merge() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let cwd = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;

    let skill = cwd.join(".agents/skills/rpp-coding-conventions/SKILL.md");
    let templates = fixture.config_dir.path().join("templates.yml");
    fs::write(&templates, fs::read_to_string(&templates)?.replace("    skills:\n      - source: 'skills/rpp-coding-conventions'\n", ""))?;
    fs::remove_file(&skill)?;
    fs::remove_file(cwd.join("AGENTS.md"))?;

    fixture.doctor(true, true)?;
    fixture.doctor(true, false)?;
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&skill).is_none() == true, "a file the catalog no longer provides is pruned");
    assert!(skill.exists() == false);
    assert!(tracker.get_metadata(&cwd.join("AGENTS.md")).is_some() == true, "a missing AGENTS.md is left for merge");
    assert!(cwd.join("AGENTS.md").exists() == false);

    // A file in the way of a restore fails the fix; the tracker is still saved.
    let git_workflow = cwd.join(".agents/skills/git-workflow");
    fs::remove_dir_all(&git_workflow)?;
    fs::write(&git_workflow, "in the way\n")?;
    assert!(fixture.doctor(true, false).is_err() == true);
    Ok(())
}

#[test]
fn test_doctor_records_owners_the_tracker_lacks_for_provided_files() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let cwd = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;

    // Entries that lost their owner, as an older slopctl or a hand edit leaves them; Rust++ and
    // fake stay installed through their other files, so the catalog still provides these.
    let language_file = cwd.join(".rpp.toml");
    let agent_file = cwd.join(".fake/commands/init-session.md");
    let skill_copy = cwd.join(".agents/skills/rpp-coding-conventions/SKILL.md");
    let mut tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    for path in [&language_file, &agent_file, &skill_copy]
    {
        assert!(tracker.assign_owners(path, &crate::file_tracker::Provenance::default()) == true);
    }
    tracker.save()?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.doctor(false, false, false, false)?;
    let out = captured.out.take().replace('\\', "/");
    for expected in [
        "Owners: .rpp.toml (its tracker entry does not record language 'Rust++' as an owner, so 'slopctl remove' would skip it)",
        "Owners: .fake/commands/init-session.md (its tracker entry does not record agent 'fake' as an owner", "2 files with unrecorded owners",
        "Run 'slopctl doctor --fix'"
    ]
    {
        assert!(out.contains(expected) == true, "missing '{}' in: {}", expected, out);
    }
    assert!(out.contains("rpp-coding-conventions") == false, "update reconciles the owners of skill copies: {}", out);

    manager.doctor(true, true, false, false)?;
    assert!(captured.out.take().replace('\\', "/").contains("Would record the missing owners of: .rpp.toml") == true);
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&language_file).is_some_and(|metadata| metadata.is_unreferenced() == true), "a dry run records nothing");

    manager.doctor(true, false, false, false)?;
    assert!(captured.out.take().replace('\\', "/").contains("Recorded the missing owners of: .fake/commands/init-session.md") == true);
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&language_file).is_some_and(|metadata| metadata.has_lang("Rust++") == true && metadata.ref_count == 1) == true);
    assert!(tracker.get_metadata(&agent_file).is_some_and(|metadata| metadata.agent == ["fake"]) == true);

    manager.doctor(false, false, false, false)?;
    assert!(captured.out.text().contains("Owners:") == false, "the fix leaves nothing to report");
    Ok(())
}

#[test]
fn test_doctor_detects_modified_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("CppScript"))?;

    let config_file = workspace.path().join(".cppscript-format");
    assert!(config_file.exists() == true);
    fs::write(&config_file, "{ \"modified\": true }\n")?;

    // Doctor reports modified files as informational — does not return error
    fixture.doctor(false, false)?;

    // Doctor must NOT modify or delete the file (modified files have no automatic fix)
    let content = fs::read_to_string(&config_file)?;
    assert!(content.contains("modified") == true, "doctor must not touch modified files");

    Ok(())
}

#[test]
fn test_doctor_fix_strips_unmerged_marker() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    // After init, AGENTS.md has fragments merged and marker stripped.
    // Re-insert the marker to simulate an unmerged template state, then
    // update the tracker SHA so doctor sees it as Unmodified (not Modified).
    let agents_md = workspace.path().join("AGENTS.md");
    let content = fs::read_to_string(&agents_md)?;
    fs::write(&agents_md, format!("{}\n{}", TEMPLATE_MARKER, content))?;

    let new_sha = FileTracker::calculate_sha256(&agents_md)?;
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.record_installation(&agents_md, new_sha, 5, "Rust++".into(), "all".into(), "main".into());
    tracker.save()?;

    let content_before = fs::read_to_string(&agents_md)?;
    assert!(content_before.contains(TEMPLATE_MARKER) == true, "AGENTS.md must have the marker for this test");

    // Doctor with fix should strip the template marker
    fixture.doctor(true, false)?;

    let content_after = fs::read_to_string(&agents_md)?;
    assert!(content_after.contains(TEMPLATE_MARKER) == false, "marker must be stripped after doctor --fix");
    assert!(content_after.contains("# Project") == true, "content must be preserved after marker stripping");

    Ok(())
}

#[test]
fn test_doctor_reports_workspace_level_findings() -> anyhow::Result<()>
{
    // Regression (SPEC-44): none of these were checked.
    let fixture = IntegrationFixture::new()?;
    let cwd = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;
    let elsewhere = tempfile::TempDir::new()?;
    let outside = elsewhere.path().join("shared.md");
    fs::write(&outside, "# Shared\n")?;
    fs::write(cwd.join("ghost.md"), "# Ghost\n")?;
    fs::create_dir_all(cwd.join(".bogus"))?;

    let mut tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    tracker.remove_entry(&cwd.join(".rpp.toml"));
    let ghost = crate::file_tracker::Provenance { lang: vec!["Gone".into()], agent: vec!["ghost".into()], category: "language".into(), origin: None };
    tracker.record(&cwd.join("ghost.md"), FileTracker::calculate_sha256(&cwd.join("ghost.md"))?, None, 5, &ghost);
    tracker.record(&outside, FileTracker::calculate_sha256(&outside)?, None, 5, &crate::file_tracker::Provenance { lang: vec!["Rust++".into()], ..ghost.clone() });
    tracker.save()?;
    fs::write(FileTracker::backup_path(&cwd), "files: [broken\n")?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.doctor(false, false, true, false)?;
    let out = captured.out.text().replace('\\', "/");
    for expected in [
        "Untracked: .rpp.toml", "Orphaned: ghost.md", "Outside: ", "Backup: .slopctl/tracker.yml.bak",
        "Language 'Gone' is installed, but the catalog no longer has it", "Agent 'ghost' is installed, but the catalog no longer has it",
        "Agent 'bogus' is detected but not installed; 'slopctl init --agent bogus' installs it"
    ]
    {
        assert!(out.contains(expected) == true, "missing '{}' in: {}", expected, out);
    }
    assert!(out.contains("doctor --fix") == false, "nothing here is fixable: {}", out);

    // A layer without a uri makes the layer check, and with it the catalog, unusable.
    let mut config = crate::Config::load_workspace(&cwd)?;
    config.templates.layers = vec![crate::config::LayerSpec { id: "team".into(), ..Default::default() }];
    config.save_workspace(&cwd)?;
    manager.doctor(false, false, false, false)?;
    let out = captured.out.text();
    assert!(out.contains("Template layers cannot be checked") == true, "got: {}", out);
    Ok(())
}

#[test]
fn test_doctor_reports_unfetched_and_stale_layers() -> anyhow::Result<()>
{
    let fixture = LayeredFixture::new()?;
    let cwd = fixture.workspace().path().to_path_buf();
    fixture.enable_layer(&cwd)?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.doctor(false, false, false, false)?;
    assert!(captured.out.take().contains("Template layer") == false, "a cached layer is no finding");

    let mut config = crate::Config::load_workspace(&cwd)?;
    config.templates.layers =
        vec![crate::config::LayerSpec { git_ref: Some("other".into()), ..fixture.spec() }, crate::config::LayerSpec { id: "unfetched".into(), ..fixture.spec() }];
    config.save_workspace(&cwd)?;
    manager.doctor(false, false, false, false)?;
    let out = captured.out.text();
    assert!(out.contains("Template layer 'fake-layer' was fetched from another source; run 'slopctl templates --update'") == true, "got: {}", out);
    assert!(out.contains("Template layer 'unfetched' is not fetched") == true, "got: {}", out);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_no_command_writes_through_a_symlinked_target() -> anyhow::Result<()>
{
    // Regression (SPEC-49): a target linked to AGENTS.md was keyed as AGENTS.md, so update and
    // merge wrote its template over AGENTS.md.
    let fixture = IntegrationFixture::new()?;
    let cwd = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;
    let agents_md = fs::read_to_string(cwd.join("AGENTS.md"))?;
    let linked = cwd.join(".rpp.toml");
    fs::remove_file(&linked)?;
    std::os::unix::fs::symlink("AGENTS.md", &linked)?;
    let unchanged = || -> anyhow::Result<bool> { Ok(fs::read_to_string(cwd.join("AGENTS.md"))? == agents_md && crate::utils::is_symlink(&linked) == true) };

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.update_full(None, None, true, false)?;
    assert!(unchanged()? == true, "update --force");
    manager.update_partial(&[".rpp.toml".to_string()], &[], None, None, true, false)?;
    assert!(unchanged()? == true, "update --file --force");
    manager.merge(&MergeOptions::default(), false, false, false)?;
    assert!(unchanged()? == true, "merge");
    manager.init(&UpdateOptions { lang: Some("Rust++"), agent: Some("fake"), force: true, dry_run: true, ..Default::default() })?;
    manager.init(&UpdateOptions { lang: Some("Rust++"), agent: Some("fake"), force: true, ..Default::default() })?;
    assert!(crate::utils::is_symlink(&linked) == true, "init --force");
    let out = captured.out.text();
    assert!(out.matches("a symbolic link; slopctl never writes through it").count() >= 5, "every command reports the link: {}", out);

    // A dangling link is missing, but doctor --fix does not create its target.
    fs::remove_file(&linked)?;
    std::os::unix::fs::symlink("nowhere.toml", &linked)?;
    manager.doctor(true, true, false, false)?;
    manager.doctor(true, false, false, false)?;
    assert!(cwd.join("nowhere.toml").exists() == false && crate::utils::is_symlink(&linked) == true);
    assert!(captured.out.text().contains("Would leave the symbolic link alone") == true);

    // A symlinked AGENTS.md is left alone by init too.
    fs::rename(cwd.join("AGENTS.md"), cwd.join("REAL.md"))?;
    std::os::unix::fs::symlink("REAL.md", cwd.join("AGENTS.md"))?;
    manager.init(&UpdateOptions { lang: Some("Rust++"), agent: Some("fake"), force: true, ..Default::default() })?;
    assert!(crate::utils::is_symlink(&cwd.join("AGENTS.md")) == true);
    Ok(())
}

#[test]
fn test_doctor_clean_after_remove() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;

    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.remove_agent("fake")?;

    // Doctor after removal must not crash from stale state
    fixture.doctor(false, false)?;

    Ok(())
}

// ── Status after init/remove ─────────────────────────────────────────────────

#[test]
fn test_status_after_init() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    fixture.status()?;
    assert!(TemplateManager::is_workspace_initialized(workspace.path()) == true, "workspace must be initialized after init");

    Ok(())
}

#[test]
fn test_status_after_remove_agent() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.remove_agent("fake")?;

    fixture.status()?;
    assert!(
        TemplateManager::is_workspace_initialized(workspace.path()) == true,
        "workspace must still be initialized after agent removal (AGENTS.md + tracker remain)"
    );

    Ok(())
}

#[test]
fn test_status_not_initialized_on_empty_workspace() -> anyhow::Result<()>
{
    let workspace = tempfile::TempDir::new()?;

    assert!(TemplateManager::is_workspace_initialized(workspace.path()) == false, "empty workspace must not be reported as initialized");

    Ok(())
}

// ── Merge dry-run after init ─────────────────────────────────────────────────

#[test]
fn test_merge_dry_run_all_unchanged() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;

    fixture.init(Some("fake"), Some("Rust++"))?;

    // Immediately after init, all files match the template — merge should find nothing to do
    fixture.merge_dry_run(Some("fake"), Some("Rust++"))?;

    Ok(())
}

#[test]
fn test_merge_dry_run_detects_diverged_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    // Modify AGENTS.md to simulate user customization
    let agents_md = workspace.path().join("AGENTS.md");
    let original = fs::read_to_string(&agents_md)?;
    fs::write(&agents_md, format!("{original}\n## My Custom Section\n"))?;

    // Merge with dry_run=true: detects the divergence but writes nothing
    fixture.merge_dry_run(Some("fake"), Some("Rust++"))?;

    // Verify AGENTS.md is unchanged by the dry run
    let after = fs::read_to_string(&agents_md)?;
    assert!(after.contains("My Custom Section") == true, "dry-run must not modify diverged files");

    Ok(())
}

#[test]
fn test_merge_dry_run_after_remove_lang() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.remove_lang("Rust++")?;

    // merge never installs a language (SPEC-36): an uninstalled --lang is an error, and nothing is written
    let result = fixture.merge_dry_run(Some("fake"), Some("CppScript"));
    assert!(result.is_err_and(|e| e.to_string().starts_with("Language 'CppScript' is not installed")) == true);
    assert!(workspace.path().join(".cppscript-format").exists() == false, "dry-run merge must not write new files to disk");

    Ok(())
}

// ── Verify with local source ─────────────────────────────────────────────────

#[test]
fn test_verify_passes_with_complete_config() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;

    // Verify uses the fixture's config_dir as both the template cache and the source
    fixture.verify()?;

    Ok(())
}

#[test]
fn test_verify_detects_missing_source_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;

    // Delete an entire skill source directory from the config dir
    let skill_dir = fixture.config_dir.path().join("skills/git-workflow");
    assert!(skill_dir.exists() == true);
    fs::remove_dir_all(&skill_dir)?;

    // Verify should detect the missing source and return an error
    let result = fixture.verify();
    assert!(result.is_err() == true, "verify must fail when a source file is missing");

    Ok(())
}

// ── Merge with LLM hook ──────────────────────────────────────────────────────

#[test]
fn test_merge_writes_diverged_file_via_llm_hook() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    // Customize AGENTS.md to create divergence
    let agents_md = workspace.path().join("AGENTS.md");
    fs::write(&agents_md, "# My Customized Project\n\n## Custom Rules\nDo things my way.\n")?;

    // Write workspace config with merge.provider = ollama (no API key needed)
    let slopctl_dir = workspace.path().join(".slopctl");
    fs::write(slopctl_dir.join("config.yml"), "merge:\n  provider: ollama\n")?;

    let merged_content = "# My Customized Project\n\n## Updated Rules\nDo things the merged way.\n";
    let mut server = mockito::Server::new();
    crate::test_support::write_ollama_model_defaults(fixture.config_dir.path(), &server)?;
    let _reply = crate::test_support::mock_ollama_reply(&mut server, merged_content, "stop");

    let options = crate::MergeOptions { lang: Some("Rust++"), agent: Some("fake"), mission: None, ..Default::default() };
    fixture.manager().merge(&options, false, false, false)?;

    let final_content = fs::read_to_string(&agents_md)?;
    assert!(final_content.contains("merged way") == true, "AGENTS.md must contain the LLM-merged content");

    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    let meta = tracker.get_metadata(&agents_md);
    assert!(meta.is_some() == true, "merged file must be tracked");

    Ok(())
}

#[test]
fn test_merge_preview_writes_sidecar() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    let agents_md = workspace.path().join("AGENTS.md");
    let _original = fs::read_to_string(&agents_md)?;
    fs::write(&agents_md, "# Diverged content\n")?;

    let slopctl_dir = workspace.path().join(".slopctl");
    fs::write(slopctl_dir.join("config.yml"), "merge:\n  provider: ollama\n")?;

    let mut server = mockito::Server::new();
    crate::test_support::write_ollama_model_defaults(fixture.config_dir.path(), &server)?;
    let _reply = crate::test_support::mock_ollama_reply(&mut server, "# Preview merged\n", "stop");

    let options = crate::MergeOptions { lang: Some("Rust++"), agent: Some("fake"), mission: None, ..Default::default() };
    fixture.manager().merge(&options, false, true, false)?;

    // Preview mode: original file unchanged, sidecar created
    let after = fs::read_to_string(&agents_md)?;
    assert!(after.contains("Diverged content") == true, "original file must not be overwritten in preview mode");

    let sidecar = workspace.path().join("AGENTS.md.merged");
    assert!(sidecar.exists() == true, "sidecar .merged file must be created in preview mode");

    // Clean up sidecar for test isolation
    let _ = fs::remove_file(&sidecar);
    Ok(())
}

#[test]
fn test_merge_truncated_response_keeps_partial() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    let agents_md = workspace.path().join("AGENTS.md");
    let _original = fs::read_to_string(&agents_md)?;
    fs::write(&agents_md, "# Diverged for truncation test\n")?;

    let slopctl_dir = workspace.path().join(".slopctl");
    fs::write(slopctl_dir.join("config.yml"), "merge:\n  provider: ollama\n")?;

    let mut server = mockito::Server::new();
    crate::test_support::write_ollama_model_defaults(fixture.config_dir.path(), &server)?;
    let _reply = crate::test_support::mock_ollama_reply(&mut server, "# Partial content that got cut off", "length");

    let options = crate::MergeOptions { lang: Some("Rust++"), agent: Some("fake"), mission: None, ..Default::default() };
    // SPEC-37: a truncated merge fails the command.
    let result = fixture.manager().merge(&options, false, false, false);
    assert!(result.is_err_and(|e| e.to_string().contains("could not be merged")) == true);

    // Truncated: original file must not be overwritten
    let after = fs::read_to_string(&agents_md)?;
    assert!(after.contains("truncation test") == true, "truncated merge must not overwrite target");

    // .partial file must be preserved for user inspection
    let partial = workspace.path().join("AGENTS.md.partial");
    assert!(partial.exists() == true, ".partial file must be kept on truncation");

    // Clean up
    let _ = fs::remove_file(&partial);
    Ok(())
}

// ── Changelog-marker file lifecycle (UPDATES.md) ─────────────────────────────

#[test]
fn test_init_installs_updates_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let updates = workspace.path().join("UPDATES.md");
    assert!(updates.exists() == true, "UPDATES.md must be installed by init");
    let content = fs::read_to_string(&updates)?;
    assert!(content.contains(CHANGELOG_MARKER) == true, "installed UPDATES.md must carry the changelog marker");

    let cwd = workspace.path().to_path_buf();
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    let metadata = tracker.get_metadata(&cwd.join("UPDATES.md")).expect("UPDATES.md must be tracked");
    assert!(metadata.is_unreferenced() == true, "integration file must have no language or agent owners");
    assert_eq!(metadata.category, "integration", "UPDATES.md must carry its templates.yml section category");

    Ok(())
}

#[test]
fn test_update_checks_an_unedited_changelog_file_and_agents_md() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("bogus"), None)?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.update_full(None, None, false, false)?;
    let out = captured.out.take();
    assert_eq!(out, "✓ Workspace is up to date (5 files checked)\n", "an unedited, current AGENTS.md and changelog header are up to date (SPEC-52)");
    assert!(out.contains("→") == false, "no separate AGENTS.md note: {}", out);

    fs::remove_file(fixture.workspace().path().join("UPDATES.md"))?;
    manager.update_full(None, None, false, true)?;
    let preview = captured.out.take();
    assert!(preview.contains("UPDATES.md (would be created)") == true && preview.contains("AGENTS.md") == false, "{}", preview);
    Ok(())
}

#[test]
fn test_reinit_after_updates_append_preserves_entries() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let updates = workspace.path().join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;

    // A later init (different agent) must not fail preflight and must leave the log untouched.
    fixture.init(Some("fake"), None)?;

    assert_eq!(fs::read_to_string(&updates)?, appended, "user log entries must survive re-init");

    Ok(())
}

#[test]
fn test_reinit_force_preserves_updates_log() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let updates = workspace.path().join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;

    // Changelog files are blocked like AGENTS.md: --force does not override this.
    // 'slopctl merge' is the only command that may refresh the template half.
    fixture.init_force(Some("bogus"), None)?;

    assert_eq!(fs::read_to_string(&updates)?, appended, "--force must not overwrite the changelog log");

    Ok(())
}

#[test]
fn test_reinit_after_merge_resync_preserves_updates_log() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let updates = workspace.path().join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;
    simulate_merge_resync(workspace.path(), &updates)?;

    // Regression: after a merge re-records the tracker SHA, the file reads as
    // Unmodified while still diverging from the template source. A second init
    // (different agent) must not fall through to an unconditional overwrite.
    fixture.init(Some("fake"), None)?;

    assert_eq!(fs::read_to_string(&updates)?, appended, "post-merge log must survive a later init with no flag involved");

    Ok(())
}

#[test]
fn test_update_full_keeps_merged_file_until_template_changes() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    let target = workspace.path().join(".rpp.toml");
    let merged = "max_width = 167\n# kept by merge\n";
    simulate_merge(workspace.path(), &target, merged, &fixture.config_dir.path().join("rpp-format.toml"))?;

    // Regression (SPEC-10): merge re-recorded the tracker SHA, so the file read as
    // Unmodified and a plain update replaced the merged content with the template.
    fixture.manager().update_full(None, None, false, false)?;
    assert_eq!(fs::read_to_string(&target)?, merged, "update must keep a merge of the current template");

    // A newer template is not applied over the merge; 'merge' is the update path.
    fs::write(fixture.config_dir.path().join("rpp-format.toml"), "max_width = 120\n")?;
    fixture.manager().update_full(None, None, false, false)?;
    assert_eq!(fs::read_to_string(&target)?, merged, "update must not overwrite a merged file when the template changes");

    fixture.manager().update_full(None, None, true, false)?;
    assert_eq!(fs::read_to_string(&target)?, "max_width = 120\n", "update --force replaces the merged file");
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert_eq!(tracker.check_modification(&target)?, crate::file_tracker::FileStatus::Unmodified, "a forced refresh is a plain copy again");

    Ok(())
}

#[test]
fn test_update_full_keeps_previously_registered_user_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    // Reproduce an older tracker that registered the user's own version of a catalog target
    // from disk: current SHA, template version 0, no owners.
    let target = workspace.path().join(".rpp.toml");
    let user_content = "max_width = 100\n# my own settings\n";
    fs::write(&target, user_content)?;
    let mut tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    tracker.remove_entry(&target);
    tracker.record_installation(&target, FileTracker::calculate_sha256(&target)?, 0, "none".into(), "all".into(), "command".into());
    tracker.save()?;

    // Regression (SPEC-11): the registered file read as an unmodified install and update replaced it.
    fixture.manager().update_full(None, None, false, false)?;
    assert_eq!(fs::read_to_string(&target)?, user_content, "update must not overwrite a file slopctl only registered");

    Ok(())
}

#[test]
fn test_init_records_untracked_file_identical_to_template() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;
    let target = workspace.path().join(".rpp.toml");
    forget_tracker_entry(workspace.path(), &target)?;

    // An untracked copy of the template is recorded as installed, so a second init succeeds.
    fixture.init(Some("fake"), Some("Rust++"))?;
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&target).is_some_and(|metadata| metadata.has_lang("Rust++")) == true, "identical file must be recorded with its owner");

    // An untracked file that differs stays the user's: init refuses instead of taking it over.
    forget_tracker_entry(workspace.path(), &target)?;
    fs::write(&target, "max_width = 100\n")?;
    let result = fixture.init(Some("foobar"), Some("Rust++"));
    assert!(result.is_err() == true, "a differing untracked file must block init");
    assert_eq!(fs::read_to_string(&target)?, "max_width = 100\n");

    Ok(())
}

/// Snapshot of every file under `root` with its content, for comparing before and after a command
fn snapshot_tree(root: &Path) -> anyhow::Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>>
{
    let mut files = Vec::new();
    crate::utils::collect_files_recursive(root, &mut files)?;
    files.into_iter().map(|file| Ok((file.clone(), fs::read(&file)?))).collect()
}

#[test]
fn test_dry_runs_and_read_only_commands_write_nothing() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    // A workspace installed by an old slopctl: files on disk, entries only in the legacy global tracker.
    fixture.init(Some("bogus"), Some("Rust++"))?;
    fs::remove_dir_all(workspace.path().join(".slopctl"))?;
    let workspace_canon = fs::canonicalize(workspace.path())?;
    let legacy = crate::file_tracker::legacy_tracker_path(fixture.config_dir.path());
    let legacy_data = serde_json::json!({
        workspace_canon.join(".rpp.toml").to_string_lossy().to_string(): {
            "original_sha": FileTracker::calculate_sha256(&workspace.path().join(".rpp.toml"))?,
            "template_version": 5,
            "installed_date": "2026-01-01T00:00:00+00:00",
            "lang": "Rust++",
            "category": "language",
            "workspace": workspace_canon.to_string_lossy().to_string()
        }
    });
    fs::write(&legacy, serde_json::to_string_pretty(&legacy_data)?)?;
    // A diverged file makes 'merge -n' list a merge instead of returning early as up to date.
    fs::write(workspace.path().join(".gitignore"), "target/\nmine/\n")?;

    let before = snapshot_tree(workspace.path())?;
    let legacy_before = fs::read(&legacy)?;
    let manager = fixture.manager();
    let dry_init = UpdateOptions { agent: Some("fake"), dry_run: true, ..Default::default() };

    // Regression (SPEC-48): the legacy migration saved tracker.yml and pruned the global file
    // before every dry-run branch, and 'merge -n' always saved the tracker.
    manager.init(&dry_init)?;
    manager.update_full(None, None, false, true)?;
    // A partial refresh for an agent that is not installed fails; the failing run must not write either.
    assert!(manager.update_partial(&[], &["git-workflow".to_string()], None, Some("bogus"), false, true).is_err() == true);
    manager.merge(&MergeOptions { lang: None, agent: None, mission: None, ..Default::default() }, true, false, false)?;
    manager.remove(None, Some("Rust++"), false, true, &mut crate::test_support::ScriptedPrompt::default())?;
    manager.remove_purge(false, true, &mut crate::test_support::ScriptedPrompt::default())?;
    manager.status(false)?;
    manager.diff(&[], false)?;
    manager.doctor(false, false, false, false)?;
    manager.doctor(true, true, false, false)?;

    assert_eq!(snapshot_tree(workspace.path())?, before, "dry runs and read-only commands must not change the workspace");
    assert_eq!(fs::read(&legacy)?, legacy_before, "dry runs and read-only commands must not touch the legacy global tracker");

    // The first command that writes files performs the migration.
    manager.update_full(None, None, false, false)?;
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&workspace.path().join(".rpp.toml")).is_some_and(|metadata| metadata.has_lang("Rust++")) == true);
    assert!(legacy.exists() == false, "a migrated legacy tracker with no other workspaces is removed");

    Ok(())
}

#[test]
fn test_reinit_keeps_merged_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    let target = workspace.path().join(".rpp.toml");
    let merged = "max_width = 167\n# kept by merge\n";
    simulate_merge(workspace.path(), &target, merged, &fixture.config_dir.path().join("rpp-format.toml"))?;

    // Regression (SPEC-10): init planned a plain Copy for the Unmodified-looking merged file.
    fixture.init(Some("fake"), Some("Rust++"))?;
    assert_eq!(fs::read_to_string(&target)?, merged, "init must keep a merge of the current template");
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert_eq!(tracker.check_modification(&target)?, crate::file_tracker::FileStatus::Merged, "the tracker refresh must keep the merged state");

    fs::write(fixture.config_dir.path().join("rpp-format.toml"), "max_width = 120\n")?;
    fixture.init(Some("foobar"), Some("Rust++"))?;
    assert_eq!(fs::read_to_string(&target)?, merged, "init must not overwrite a merged file when the template changes");

    Ok(())
}

#[test]
fn test_update_full_after_merge_resync_preserves_updates_log() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let updates = workspace.path().join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;
    simulate_merge_resync(workspace.path(), &updates)?;

    // Same regression via 'slopctl update' (no lang/agent selectors), with and
    // without --force: neither may touch a changelog-marker file's log.
    fixture.manager().update_full(None, Some("bogus"), false, false)?;
    assert_eq!(fs::read_to_string(&updates)?, appended, "plain update must not overwrite the post-merge log");

    fixture.manager().update_full(None, Some("bogus"), true, false)?;
    assert_eq!(fs::read_to_string(&updates)?, appended, "update --force must not overwrite the post-merge log");

    Ok(())
}

#[test]
fn test_update_file_updates_md_refreshes_only_the_part_above_the_marker() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    fixture.init(Some("bogus"), None)?;
    let updates = workspace.path().join("UPDATES.md");
    let template = fixture.config_dir.path().join("UPDATES.md");
    let update_file = |force: bool| fixture.manager().update_partial(&["UPDATES.md".to_string()], &[], None, Some("bogus"), force, false);

    // A log entry makes the file edited; its header still equals the template, so it is recorded.
    let logged = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &logged)?;
    update_file(false)?;
    assert_eq!(fs::read_to_string(&updates)?, logged);

    // An unedited header follows the template; the log stays (SPEC-52).
    fs::write(&template, fs::read_to_string(&template)?.replace("# Recent Updates & Decisions", "# Decisions"))?;
    update_file(false)?;
    assert_eq!(fs::read_to_string(&updates)?, logged.replace("# Recent Updates & Decisions", "# Decisions"));

    // An edited header needs --force, which replaces only the header.
    fs::write(&updates, fs::read_to_string(&updates)?.replace("# Decisions", "# Our decisions"))?;
    fs::write(&template, fs::read_to_string(&template)?.replace("# Decisions", "# Log"))?;
    let blocked = update_file(false);
    assert!(blocked.is_err_and(|e| e.to_string().contains("UPDATES.md (the part above the changelog marker)")) == true);
    assert!(fs::read_to_string(&updates)?.starts_with("# Our decisions") == true);
    update_file(true)?;
    assert_eq!(fs::read_to_string(&updates)?, logged.replace("# Recent Updates & Decisions", "# Log"));

    // The target decides (SPEC-17): a missing changelog file may be created again from its template.
    fs::remove_file(&updates)?;
    update_file(false)?;
    assert!(updates.is_file() == true);

    // A skill copy that holds a user log keeps the log; --force puts the template above it.
    let skill = workspace.path().join(".bogus/skills/git-workflow/SKILL.md");
    fs::write(&skill, format!("# my notes\n{}\n- entry\n", CHANGELOG_MARKER))?;
    fixture.manager().update_partial(&[], &["git-workflow".to_string()], None, None, true, false)?;
    let content = fs::read_to_string(&skill)?;
    assert!(content.contains("# my notes") == false && content.ends_with(&format!("{}\n- entry\n", CHANGELOG_MARKER)) == true, "{content}");
    Ok(())
}

#[test]
fn test_remove_all_preserves_unmodified_per_tracker_updates_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let updates = workspace.path().join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;
    simulate_merge_resync(workspace.path(), &updates)?;

    // Regression: split_changelog_preserved used to key on FileStatus::Modified,
    // which never fires once the tracker SHA matches the on-disk content.
    fixture.remove_all()?;

    assert!(updates.exists() == true, "UPDATES.md must survive remove --all even when Unmodified per tracker");
    assert_eq!(fs::read_to_string(&updates)?, appended, "post-merge log must be untouched");

    Ok(())
}

#[test]
fn test_remove_lang_preserves_updates_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    let updates = workspace.path().join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;

    fixture.remove_lang("Rust++")?;

    assert!(updates.exists() == true, "UPDATES.md must survive remove --lang");
    assert_eq!(fs::read_to_string(&updates)?, appended, "log entries must be untouched by remove --lang");

    Ok(())
}

#[test]
fn test_remove_all_preserves_updates_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    let updates = workspace.path().join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;

    fixture.remove_all()?;

    assert!(updates.exists() == true, "UPDATES.md must survive remove --all");
    assert_eq!(fs::read_to_string(&updates)?, appended, "log entries must be untouched by remove --all");

    Ok(())
}

#[test]
fn test_remove_all_preserves_updates_file_in_agent_named_path() -> anyhow::Result<()>
{
    let parent = tempfile::TempDir::new()?;

    // Tracker categories are authoritative (recorded from the templates.yml section),
    // so a workspace path containing the agent name no longer miscategorizes files;
    // the changelog guard remains as defense in depth for user-owned log entries.
    let workspace = parent.path().join("bogus-nest");
    fs::create_dir_all(&workspace)?;
    let fixture = IntegrationFixture::new()?.with_workspace(workspace.clone());

    fixture.init(Some("bogus"), None)?;

    let updates = workspace.join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;

    fixture.remove_all()?;

    assert!(updates.exists() == true, "UPDATES.md must survive remove --all even when categorized as agent");
    assert_eq!(fs::read_to_string(&updates)?, appended, "log entries must be untouched");

    Ok(())
}

#[test]
fn test_init_in_agent_named_path_records_section_categories() -> anyhow::Result<()>
{
    let parent = tempfile::TempDir::new()?;

    // The workspace path contains the agent name; categories must still come from
    // the templates.yml section each file resolves from, not from path substrings.
    let workspace = parent.path().join("bogus-nest");
    fs::create_dir_all(&workspace)?;
    let fixture = IntegrationFixture::new()?.with_workspace(workspace.clone());

    fixture.init(Some("bogus"), Some("Rust++"))?;

    let cwd = workspace.clone();
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    let category_of = |rel: &str| tracker.get_metadata(&cwd.join(rel)).unwrap_or_else(|| panic!("{} must be tracked", rel)).category.clone();

    assert_eq!(category_of(".bogus/instructions.md"), "agent");
    assert_eq!(category_of(".rpp.toml"), "language");
    assert_eq!(category_of("UPDATES.md"), "integration");
    assert_eq!(category_of(".bogus/skills/git-workflow/SKILL.md"), "skill");

    Ok(())
}

// ── No-op re-init guard ──────────────────────────────────────────────────────

#[test]
fn test_reinit_same_agent_and_lang_errors_with_guidance() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;

    fixture.init(Some("bogus"), Some("Rust++"))?;

    let err = fixture.init(Some("bogus"), Some("Rust++")).expect_err("no-op re-init must be rejected");
    let message = err.to_string();
    assert!(message.contains("already initialized") == true, "message must state the workspace is initialized: {}", message);
    assert!(message.contains("slopctl update") == true, "message must point to the update command: {}", message);
    assert!(message.contains("slopctl diff") == true, "message must point to the diff command: {}", message);

    Ok(())
}

#[test]
fn test_reinit_same_agent_only_errors() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;

    fixture.init(Some("bogus"), None)?;

    let err = fixture.init(Some("bogus"), None).expect_err("agent-only no-op re-init must be rejected");
    assert!(err.to_string().contains("agent 'bogus'") == true);

    Ok(())
}

#[test]
fn test_init_new_agent_on_initialized_workspace_succeeds() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    // Anything new keeps init working: same language, new agent.
    fixture.init(Some("fake"), Some("Rust++"))?;
    assert!(workspace.path().join(".fake/commands/init-session.md").exists() == true);

    Ok(())
}

#[test]
fn test_reinit_force_bypasses_noop_guard() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;

    fixture.init(Some("bogus"), Some("Rust++"))?;
    fixture.init_force(Some("bogus"), Some("Rust++"))?;

    Ok(())
}

// ── Modified tracked files never block re-init ───────────────────────────────

#[test]
fn test_add_second_agent_with_modified_language_file_succeeds() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    // A locally modified tracked file unrelated to the new agent must not block the install.
    let format_file = workspace.path().join(".rpp.toml");
    fs::write(&format_file, "max_width = 99\n")?;

    fixture.init(Some("fake"), Some("Rust++"))?;

    assert!(workspace.path().join(".fake/commands/init-session.md").exists() == true, "second agent files must be installed");
    assert_eq!(fs::read_to_string(&format_file)?, "max_width = 99\n", "local modifications must be preserved");

    Ok(())
}

#[test]
fn test_reinit_force_overwrites_modified_language_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), Some("Rust++"))?;

    let format_file = workspace.path().join(".rpp.toml");
    fs::write(&format_file, "max_width = 99\n")?;

    fixture.init_force(Some("bogus"), Some("Rust++"))?;

    assert_eq!(fs::read_to_string(&format_file)?, "max_width = 167\n", "with --force the template must overwrite the modified file");

    Ok(())
}

#[test]
fn test_merge_dry_run_after_updates_append_succeeds() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let updates = workspace.path().join("UPDATES.md");
    let appended = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &appended)?;

    // Tail-only diff classifies as Unchanged, so the dry run needs no LLM provider.
    fixture.merge_dry_run(Some("bogus"), None)?;

    assert_eq!(fs::read_to_string(&updates)?, appended, "merge dry run must not touch the log");

    Ok(())
}

// ── Native-only agent ownership and path-matching regressions ────────────────

#[test]
fn test_remove_native_agent_then_reinit_succeeds() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    // Mixed workspace: cross-client fake first, then native-only bogus.
    fixture.init(Some("fake"), None)?;
    fixture.init(Some("bogus"), None)?;

    fixture.remove_agent("bogus")?;

    let cwd = workspace.path().to_path_buf();
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    assert!(tracker.get_installed_agents().iter().any(|agent| agent == "bogus") == false, "removed agent must not linger as an owner anywhere in the tracker");

    // Re-adding the agent must not be rejected by the no-op init guard.
    fixture.init(Some("bogus"), None)?;

    Ok(())
}

#[test]
fn test_remove_native_agent_releases_owner_on_cross_client_copies() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), None)?;
    fixture.init(Some("bogus"), None)?;

    fixture.remove_agent("bogus")?;

    let cwd = workspace.path().to_path_buf();
    let tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    let shared = cwd.join(".agents/skills/git-workflow/SKILL.md");
    assert!(shared.exists() == true, "shared cross-client skill must survive native-agent removal");
    let meta = tracker.get_metadata(&shared).expect("shared skill must stay tracked");
    assert!(meta.has_owner(crate::file_tracker::Owner::Agent, "bogus") == false, "cross-client copy must not keep the removed agent as owner");
    assert!(meta.has_owner(crate::file_tracker::Owner::Agent, "fake") == true, "remaining agent ownership must be preserved");

    Ok(())
}

#[test]
fn test_remove_agent_ignores_agent_named_ancestor_dir() -> anyhow::Result<()>
{
    let parent = tempfile::TempDir::new()?;

    // The workspace lives under a directory component equal to the agent name;
    // location-based force-deletion must not treat shared files as agent-owned.
    let workspace = parent.path().join("bogus").join("ws");
    fs::create_dir_all(&workspace)?;
    let fixture = IntegrationFixture::new()?.with_workspace(workspace.clone());

    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(Some("bogus"), None)?;

    fixture.remove_agent("bogus")?;

    let shared_lang_skill = workspace.join(".agents/skills/rpp-coding-conventions/SKILL.md");
    assert!(shared_lang_skill.exists() == true, "shared language skill outside the agent dirs must survive remove --agent");

    Ok(())
}

#[test]
fn test_update_full_skips_never_installed_agent_files() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    // The agent app created its own marker dir; slopctl never installed the agent.
    fs::create_dir_all(workspace.path().join(".fake"))?;
    fixture.init(None, Some("Rust++"))?;

    fixture.manager().update_full(None, None, false, false)?;

    assert!(workspace.path().join(".fake/commands/init-session.md").exists() == false, "update must not create agent files for a marker-only agent");
    assert!(workspace.path().join(".agents/skills/git-workflow/SKILL.md").exists() == true, "skill distribution stays marker-based");

    Ok(())
}

#[test]
fn test_merge_recreates_prompt_files_for_all_detected_agents() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;
    fixture.init(Some("fake"), None)?;

    let bogus_file = workspace.path().join(".bogus/instructions.md");
    let fake_file = workspace.path().join(".fake/commands/init-session.md");
    fs::remove_file(&bogus_file)?;
    fs::remove_file(&fake_file)?;

    // Deleted files classify as New (no LLM needed); the hook guards against any
    // unexpected divergence reaching a real provider.
    let mut server = mockito::Server::new();
    crate::test_support::write_ollama_model_defaults(fixture.config_dir.path(), &server)?;
    let _reply = crate::test_support::mock_ollama_reply(&mut server, "", "stop");

    let options = crate::MergeOptions { lang: None, agent: None, mission: None, ..Default::default() };
    fixture.manager().merge(&options, false, false, false)?;

    assert!(bogus_file.exists() == true, "merge without --agent must recreate the first agent's file");
    assert!(fake_file.exists() == true, "merge without --agent must recreate the second agent's file");

    Ok(())
}

// ── update_full agent-ownership gate ─────────────────────────────────────────

#[test]
fn test_update_full_recreates_untracked_missing_file_for_installed_agent() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    // Reproduces an old init/remove cycle: the file is gone from disk AND from the
    // tracker, while bogus remains genuinely installed through its other entries
    // (e.g. its skills). A per-file tracker lookup alone cannot tell this apart from
    // a marker-only agent; the fix must probe agent ownership instead.
    let instructions_file = workspace.path().join(".bogus/instructions.md");
    fs::remove_file(&instructions_file)?;
    forget_tracker_entry(workspace.path(), &instructions_file)?;

    fixture.manager().update_full(None, None, false, false)?;

    assert!(instructions_file.exists() == true, "update must recreate an installed agent's untracked missing file");

    Ok(())
}

#[test]
fn test_update_full_recreates_untracked_missing_file_for_explicit_agent() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let instructions_file = workspace.path().join(".bogus/instructions.md");
    fs::remove_file(&instructions_file)?;
    forget_tracker_entry(workspace.path(), &instructions_file)?;

    fixture.manager().update_full(None, Some("bogus"), false, false)?;

    assert!(instructions_file.exists() == true, "update --agent bogus must recreate its untracked missing file");

    Ok(())
}

#[test]
fn test_update_full_skips_marker_only_agent_when_other_agent_installed() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    // fake's marker dir exists but slopctl never installed it.
    fs::create_dir_all(workspace.path().join(".fake"))?;

    let instructions_file = workspace.path().join(".bogus/instructions.md");
    fs::remove_file(&instructions_file)?;
    forget_tracker_entry(workspace.path(), &instructions_file)?;

    fixture.manager().update_full(None, None, false, false)?;

    assert!(instructions_file.exists() == true, "the installed agent's file must still be recreated");
    assert!(workspace.path().join(".fake/commands/init-session.md").exists() == false, "a marker-only agent must stay blocked even while another agent is installed");

    Ok(())
}

#[test]
fn test_update_full_creates_newly_catalogued_agent_file_for_installed_agent() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    // Simulate the template catalog gaining a second instruction file for bogus
    // after this workspace was already installed.
    let config_dir = fixture.config_dir.path();
    fs::write(config_dir.join("bogus/extra.md"), "# Bogus extra\n")?;
    let templates_yml = fs::read_to_string(config_dir.join("templates.yml"))?;
    let updated =
        templates_yml.replace(
            "  bogus:\n    instructions:\n      - source: bogus/instructions.md\n        target: '$workspace/.bogus/instructions.md'\n",
            "  bogus:\n    instructions:\n      - source: bogus/instructions.md\n        target: '$workspace/.bogus/instructions.md'\n      - source: \
             bogus/extra.md\n        target: '$workspace/.bogus/extra.md'\n"
        );
    assert_ne!(updated, templates_yml, "test fixture must match the templates.yml bogus section verbatim");
    fs::write(config_dir.join("templates.yml"), updated)?;

    fixture.manager().update_full(None, None, false, false)?;

    assert!(workspace.path().join(".bogus/extra.md").exists() == true, "update must create a newly catalogued file for an installed agent");

    Ok(())
}

#[test]
fn test_update_full_skips_agent_files_after_remove_agent() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;
    fixture.remove_agent("bogus")?;

    // The agent app recreates its own marker dir independently of slopctl.
    fs::create_dir_all(workspace.path().join(".bogus"))?;

    fixture.manager().update_full(None, None, false, false)?;

    assert!(workspace.path().join(".bogus/instructions.md").exists() == false, "removing an agent must revoke creation authority even if its marker dir reappears");

    Ok(())
}

#[test]
fn test_update_full_dry_run_does_not_create_agent_file() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("bogus"), None)?;

    let instructions_file = workspace.path().join(".bogus/instructions.md");
    fs::remove_file(&instructions_file)?;
    forget_tracker_entry(workspace.path(), &instructions_file)?;

    fixture.manager().update_full(None, None, false, true)?;

    assert!(instructions_file.exists() == false, "dry run must not write the recreated file to disk");

    Ok(())
}

#[test]
fn test_update_full_explicit_uninstalled_agent_errors_with_init_hint() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;

    fixture.init(None, Some("Rust++"))?;

    let err = fixture.manager().update_full(None, Some("bogus"), false, false).expect_err("update --agent on a never-installed agent must error");

    let message = err.to_string();
    assert!(message.contains("slopctl init --agent"), "error must hint at the install command, got: {message}");

    Ok(())
}

// ── Helpers ──────────────────────────────────────────────────────────────────

/// Re-records `target`'s tracker entry to match its current on-disk content.
///
/// Mirrors what `slopctl merge` does after splicing a changelog-marker file's
/// template half: the tracker's `original_sha` is updated to the post-merge
/// content, so the file reads as `FileStatus::Unmodified` even though it now
/// diverges from the template source. This is the exact precondition that
/// exposed the changelog data-loss bug (init/update fell through to an
/// unconditional overwrite because `FileStatus::Modified` never fired).
fn simulate_merge_resync(workspace: &Path, target: &Path) -> anyhow::Result<()>
{
    let sha = FileTracker::calculate_sha256(target)?;
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.record(target, sha, None, 5, &crate::file_tracker::Provenance {
        lang:     Vec::new(),
        agent:    Vec::new(),
        category: "integration".to_string(),
        origin:   None
    });
    tracker.save()?;
    Ok(())
}

/// Writes `merged` to `target` and records it the way `merge` does: the merged
/// content as installed, `template` as the template it was based on.
fn simulate_merge(workspace: &Path, target: &Path, merged: &str, template: &Path) -> anyhow::Result<()>
{
    fs::write(target, merged)?;
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    let installed_sha = FileTracker::calculate_sha256(target)?;
    let template_sha = FileTracker::calculate_sha256(template)?;
    let category = tracker.get_metadata(target).map(|metadata| metadata.category.clone()).unwrap_or_default();
    tracker.record(target, installed_sha, Some(template_sha), 5, &crate::file_tracker::Provenance { lang: Vec::new(), agent: Vec::new(), category, origin: None });
    tracker.save()?;
    Ok(())
}

/// Drops `target`'s tracker entry, leaving the file unknown to slopctl.
///
/// Reproduces the state left by an older init/remove cycle: the agent is still
/// tracker-installed through its other files, but this particular target is neither
/// on disk nor in `tracker.yml`, so a per-file `get_metadata` probe cannot authorize
/// recreating it. This is the exact precondition that hid a missing `CLAUDE.md`.
fn forget_tracker_entry(workspace: &Path, target: &Path) -> anyhow::Result<()>
{
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.remove_entry(target);
    tracker.save()?;
    Ok(())
}

/// Returns `true` if any `SKILL.md` exists recursively under `dir`.
fn has_skill_md_under(dir: &Path) -> bool
{
    if dir.exists() == false
    {
        return false;
    }
    walkdir(dir).iter().any(|p| p.file_name().is_some_and(|n| n == "SKILL.md"))
}

/// Collect all file paths recursively under `dir`.
fn walkdir(dir: &Path) -> Vec<std::path::PathBuf>
{
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(dir)
    {
        for entry in entries.flatten()
        {
            let path = entry.path();
            if path.is_dir() == true
            {
                files.extend(walkdir(&path));
            }
            else
            {
                files.push(path);
            }
        }
    }
    files
}

// ── Agent overlays ───────────────────────────────────────────────────────────

/// Writes a workspace overlay agent `overlayfake` with one instruction file and one skill.
fn write_overlay_agent(workspace: &Path, instructions: &str) -> anyhow::Result<()>
{
    let dir = workspace.join(".slopctl/agents/overlayfake");
    fs::create_dir_all(dir.join("skills/helper"))?;
    fs::write(
        dir.join("agent.yml"),
        "markers: [.overlayfake]\nprompt_dir: $workspace/.overlayfake/prompts\nskill_dir: $workspace/.overlayfake/skills\nreads_cross_client_skills: \
         false\ninstructions:\n  - source: instructions.md\n    target: $workspace/.overlayfake/instructions.md\nskills:\n  - source: skills/helper/\n"
    )?;
    fs::write(dir.join("instructions.md"), instructions)?;
    fs::write(dir.join("skills/helper/SKILL.md"), "---\nname: helper\ndescription: Overlay helper skill\n---\n\n# Helper\n")?;
    Ok(())
}

#[test]
fn test_init_overlay_agent_installs_and_tracks_owner() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    write_overlay_agent(workspace.path(), "overlay v1\n")?;

    fixture.init(Some("overlayfake"), None)?;

    assert_eq!(fs::read_to_string(workspace.path().join(".overlayfake/instructions.md"))?, "overlay v1\n");
    assert!(workspace.path().join(".overlayfake/skills/helper/SKILL.md").exists() == true, "overlay skill must land in the overlay skill dir");

    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    assert!(tracker.get_installed_agents().contains(&"overlayfake".to_string()) == true, "overlay agent must own tracker entries");
    Ok(())
}

#[test]
fn test_update_full_overlay_agent_refreshes_changed_source() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    write_overlay_agent(workspace.path(), "overlay v1\n")?;
    fixture.init(Some("overlayfake"), None)?;

    fs::write(workspace.path().join(".slopctl/agents/overlayfake/instructions.md"), "overlay v2\n")?;
    fixture.manager().update_full(None, None, false, false)?;

    assert_eq!(fs::read_to_string(workspace.path().join(".overlayfake/instructions.md"))?, "overlay v2\n");
    Ok(())
}

#[test]
fn test_update_partial_overlay_agent_file_refreshes() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    write_overlay_agent(workspace.path(), "overlay v1\n")?;
    fixture.init(Some("overlayfake"), None)?;

    fs::write(workspace.path().join(".slopctl/agents/overlayfake/instructions.md"), "overlay v2\n")?;
    fixture.manager().update_partial(&[".overlayfake/instructions.md".to_string()], &[], None, Some("overlayfake"), false, false)?;

    assert_eq!(fs::read_to_string(workspace.path().join(".overlayfake/instructions.md"))?, "overlay v2\n");
    Ok(())
}

#[test]
fn test_merge_overlay_agent_included_in_content_map() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    write_overlay_agent(workspace.path(), "overlay v1\n")?;
    fixture.init(Some("overlayfake"), None)?;

    // Changing the overlay source makes the installed file diverge from the fresh content.
    fs::write(workspace.path().join(".slopctl/agents/overlayfake/instructions.md"), "overlay v2\n")?;
    fixture.merge_dry_run(Some("overlayfake"), None)?;
    fixture.merge_dry_run(None, None)?;
    Ok(())
}

#[test]
fn test_remove_overlay_agent_deletes_files_and_markers() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    write_overlay_agent(workspace.path(), "overlay v1\n")?;
    fixture.init(Some("overlayfake"), None)?;

    fixture.remove_agent("overlayfake")?;

    assert!(workspace.path().join(".overlayfake/instructions.md").exists() == false);
    assert!(workspace.path().join(".overlayfake").exists() == false, "empty marker dir must be cleaned up");
    assert!(workspace.path().join(".slopctl/agents/overlayfake/agent.yml").exists() == true, "overlay definition must survive removal");
    Ok(())
}

#[test]
fn test_a_marker_directory_never_installs_an_agent() -> anyhow::Result<()>
{
    // Regression (SPEC-19): the bogus app ran in this workspace, but nobody ran 'slopctl init --agent bogus'.
    // Bare update used to place skills for it and record it as owner, and the next update created its files.
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path();
    fixture.init(None, Some("Rust++"))?;
    fs::create_dir_all(workspace.join(".bogus"))?;
    let manager = fixture.manager();

    manager.update_full(None, None, false, false)?;
    manager.update_full(None, None, false, false)?;
    assert!(workspace.join(".bogus/instructions.md").exists() == false, "no agent files for a marker-only agent");
    assert!(workspace.join(".bogus/skills").exists() == false, "no skill copies for a marker-only agent");
    assert!(FileTracker::new(workspace, crate::test_support::fixed_now)?.get_installed_agents().is_empty() == true);

    let not_installed = "Agent 'bogus' is not installed in this workspace.";
    assert!(fixture.merge_dry_run(Some("bogus"), None).is_err_and(|e| e.to_string().starts_with(not_installed)) == true);
    let partial = manager.update_partial(&[], &["git-workflow".to_string()], None, Some("bogus"), false, false);
    assert!(partial.is_err_and(|e| e.to_string().starts_with(not_installed)) == true, "partial update cannot install it either");

    fixture.init(Some("bogus"), None)?;
    assert!(workspace.join(".bogus/instructions.md").exists() == true, "init is the one command that installs an agent");
    Ok(())
}

#[test]
fn test_status_detects_overlay_agent() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    write_overlay_agent(workspace.path(), "overlay v1\n")?;
    fixture.init(Some("overlayfake"), None)?;

    let installed = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?.get_installed_agents();
    assert!(installed.contains(&"overlayfake".to_string()) == true, "{:?}", installed);
    fixture.status()?;
    Ok(())
}

#[test]
fn test_init_overlay_clashing_with_shipped_agent_errors() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();
    write_overlay_agent(workspace.path(), "x\n")?;
    fs::rename(workspace.path().join(".slopctl/agents/overlayfake"), workspace.path().join(".slopctl/agents/bogus"))?;

    let err = fixture.init(Some("bogus"), None).unwrap_err().to_string();
    assert!(err.contains("add-only") == true, "{}", err);
    Ok(())
}

#[test]
fn test_init_agent_missing_from_defaults_errors() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let templates = fixture.config_dir.path().join("templates.yml");
    let content = fs::read_to_string(&templates)?.replace("  foobar: {}\n", "  foobar: {}\n  orphan: {}\n");
    fs::write(&templates, content)?;

    let err = fixture.init(Some("orphan"), None).unwrap_err().to_string();
    assert!(err.contains("agents --update") == true, "{}", err);
    Ok(())
}

#[test]
fn test_verify_reports_agent_missing_from_defaults() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let templates = fixture.config_dir.path().join("templates.yml");
    let content = fs::read_to_string(&templates)?.replace("  foobar: {}\n", "  foobar: {}\n  orphan: {}\n");
    fs::write(&templates, content)?;

    assert!(fixture.verify().is_err() == true);
    Ok(())
}

// ── Catalog clash resilience ─────────────────────────────────────────────────

#[test]
fn test_init_skill_listed_in_language_and_top_level_installs_once() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let templates = fixture.config_dir.path().join("templates.yml");
    let yaml = fs::read_to_string(&templates)?
        .replace("      - source: 'skills/rpp-coding-conventions'\n", "      - source: 'skills/rpp-coding-conventions'\n      - source: 'skills/git-workflow'\n");
    fs::write(&templates, yaml)?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;

    assert!(workspace.path().join(".agents/skills/git-workflow/SKILL.md").exists() == true);
    let tracker = FileTracker::new(workspace.path(), crate::test_support::fixed_now)?;
    let meta = tracker
        .get_metadata(&workspace.path().to_path_buf().join(".agents/skills/git-workflow/SKILL.md"))
        .ok_or_else(|| anyhow::anyhow!("git-workflow must be tracked"))?;
    assert!(meta.has_lang("Rust++") == true);

    Ok(())
}

#[test]
fn test_update_full_narrowed_agent_keeps_other_agent_skill_copy() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(Some("bogus"), None)?;
    let native_copy = workspace.path().join(".bogus/skills/rpp-coding-conventions/SKILL.md");
    assert!(native_copy.exists() == true, "native-only agent must get its own copy of the language skill");

    fixture.manager().update_full(None, Some("fake"), false, false)?;

    assert!(native_copy.exists() == true, "update --agent fake must not prune bogus's copy as stale");
    assert!(workspace.path().join(".agents/skills/rpp-coding-conventions/SKILL.md").exists() == true);

    Ok(())
}

#[test]
fn test_update_narrowed_agent_keeps_other_agents_same_named_skill() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let d = fixture.config_dir.path();
    let templates = d.join("templates.yml");
    let yaml = fs::read_to_string(&templates)?
        .replace("  bogus:\n    instructions:\n", "  bogus:\n    skills:\n      - source: 'skills/init-session'\n    instructions:\n")
        .replace("  fake:\n    prompts:\n", "  fake:\n    skills:\n      - source: 'skills/init-session'\n    prompts:\n");
    fs::write(&templates, yaml)?;
    let skill_source = d.join("skills/init-session");
    fs::create_dir_all(&skill_source)?;
    fs::write(skill_source.join("SKILL.md"), "---\nname: init-session\n---\n# init-session\n")?;
    fs::write(skill_source.join("notes.md"), "# notes\n")?;

    let workspace = fixture.workspace();
    fixture.init(Some("fake"), None)?;
    fixture.init(Some("bogus"), None)?;
    let fake_copy = workspace.path().join(".fake/skills/init-session");
    let bogus_copy = workspace.path().join(".bogus/skills/init-session");
    assert!(fake_copy.join("SKILL.md").exists() == true && bogus_copy.join("SKILL.md").exists() == true);

    // Regression (SPEC-22): the narrowed run compared only against its own agent's targets
    // and pruned every other agent's copy of a same-named skill as stale.
    fixture.manager().update_full(None, Some("fake"), false, false)?;
    assert!(bogus_copy.join("SKILL.md").exists() == true, "update --agent fake must keep bogus's init-session");
    fixture.manager().update_partial(&[], &["init-session".to_string()], None, Some("fake"), false, false)?;
    assert!(bogus_copy.join("SKILL.md").exists() == true, "update --agent fake --skill init-session must keep bogus's init-session");

    // A file dropped upstream is pruned from every copy: skills are reconciled against the full
    // placement, whatever the narrowing (SPEC 10.2).
    fs::remove_file(skill_source.join("notes.md"))?;
    fixture.manager().update_full(None, Some("fake"), false, false)?;
    assert!(fake_copy.join("notes.md").exists() == false && bogus_copy.join("notes.md").exists() == false, "stale files are pruned in every copy");
    assert!(bogus_copy.join("SKILL.md").exists() == true);

    Ok(())
}

#[test]
fn test_remove_lang_keeps_untracked_file_in_skill_dir() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;
    let skill_dir = workspace.path().join(".agents/skills/rpp-coding-conventions");
    let notes = skill_dir.join("notes.md");
    fs::write(&notes, "my own notes\n")?;

    fixture.remove_lang("Rust++")?;

    assert!(skill_dir.join("SKILL.md").exists() == false, "tracked skill files must be removed");
    assert!(notes.exists() == true, "untracked user file must survive remove --lang");

    Ok(())
}

#[test]
fn test_doctor_orphans_empty_after_multi_agent_init() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(Some("bogus"), None)?;
    fixture.init(None, Some("CppScript"))?;

    let cwd = workspace.path().to_path_buf();
    let orphans = crate::template_manager::doctor::tests::orphans(&fixture.manager(), &cwd)?;
    assert!(orphans.is_empty() == true, "a freshly initialized workspace has no orphans, got: {orphans:?}");

    Ok(())
}

#[test]
fn test_doctor_reports_skill_dropped_from_catalog() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace();

    fixture.init(Some("fake"), Some("Rust++"))?;
    let templates = fixture.config_dir.path().join("templates.yml");
    fs::write(&templates, fs::read_to_string(&templates)?.replace("    skills:\n      - source: 'skills/rpp-coding-conventions'\n", ""))?;

    let cwd = workspace.path().to_path_buf();
    let orphans = crate::template_manager::doctor::tests::orphans(&fixture.manager(), &cwd)?;
    assert_eq!(orphans, vec![(crate::utils::normalize_path(&cwd.join(".agents/skills/rpp-coding-conventions/SKILL.md")), None)]);
    fixture.doctor(false, false)?;

    Ok(())
}

// ── Template layers ──────────────────────────────────────────────────────────

/// Baseline fixture relocated to `<root>/templates` so its layer caches (`<root>/layers/<id>`) stay per test
struct LayeredFixture
{
    base:   IntegrationFixture,
    root:   tempfile::TempDir,
    source: tempfile::TempDir
}

impl LayeredFixture
{
    /// Builds a baseline plus a local layer `fake-layer` that adds skill `fake-review` to `Rust++`
    /// and overrides the baseline skill `rpp-coding-conventions`
    fn new() -> anyhow::Result<Self>
    {
        let base = IntegrationFixture::new()?;
        let root = tempfile::TempDir::new()?;
        crate::utils::copy_dir_all(base.config_dir.path(), &root.path().join("templates"))?;

        let source = tempfile::TempDir::new()?;
        let s = source.path();
        fs::write(
            s.join("templates.yml"),
            "version: 5\nid: fake-layer\nlanguages:\n  Rust++:\n    files:\n      - source: private-hint.md\n        target: '$instructions'\n    skills:\n      - \
             source: skills/fake-review\n      - source: skills/rpp-coding-conventions\n"
        )?;
        fs::write(s.join("private-hint.md"), "## Private Rust++ notes\n")?;
        for (skill, body) in [("fake-review", "# Fake review"), ("rpp-coding-conventions", "# Layer conventions")]
        {
            fs::create_dir_all(s.join("skills").join(skill))?;
            fs::write(s.join("skills").join(skill).join("SKILL.md"), format!("---\nname: {skill}\n---\n{body}\n"))?;
        }
        Ok(Self { base, root, source })
    }

    /// The workspace of the underlying integration fixture
    fn workspace(&self) -> &tempfile::TempDir
    {
        self.base.workspace()
    }

    fn manager(&self) -> TemplateManager
    {
        crate::test_support::manager_in(self.root.path().join("templates"), self.base.workspace().path())
    }

    fn spec(&self) -> crate::config::LayerSpec
    {
        crate::config::LayerSpec { id: "fake-layer".to_string(), uri: self.source.path().to_string_lossy().into_owned(), ..Default::default() }
    }

    /// Configures the layer in the workspace config and fetches it
    fn enable_layer(&self, workspace: &Path) -> anyhow::Result<()>
    {
        let mut config = crate::Config::load_workspace(workspace)?;
        config.templates.layers = vec![self.spec()];
        config.save_workspace(workspace)?;
        crate::TemplateManager { workspace: workspace.to_path_buf(), ..self.manager() }.fetch_layers(true, false)
    }

    fn disable_layer(&self, workspace: &Path) -> anyhow::Result<()>
    {
        let mut config = crate::Config::load_workspace(workspace)?;
        config.templates.layers.clear();
        config.save_workspace(workspace)
    }

    fn init(&self, agent: Option<&str>, lang: Option<&str>) -> anyhow::Result<()>
    {
        let options = UpdateOptions { lang, agent, ..Default::default() };
        self.manager().init(&options)
    }
}

/// Copies the cache in `config_dir` to a separate source and records that source, with its hash, as fetched
///
/// The fixtures build their cache in place; `--verify` needs a source the cache was fetched from.
fn record_cache_as_fetched(config_dir: &Path) -> anyhow::Result<tempfile::TempDir>
{
    let source = tempfile::TempDir::new()?;
    crate::utils::copy_dir_all(config_dir, source.path())?;
    let mut manifest = crate::template_layer::SourceManifest::read(config_dir)?.unwrap_or_default();
    manifest.uri = source.path().to_string_lossy().into_owned();
    manifest.content_hash = Some(crate::utils::hash_tree(source.path())?);
    manifest.write(config_dir)?;
    Ok(source)
}

fn origin_of(workspace: &Path, relative: &str) -> anyhow::Result<Option<String>>
{
    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    Ok(tracker.get_metadata(&workspace.join(relative)).ok_or_else(|| anyhow::anyhow!("{relative} must be tracked"))?.origin.clone())
}

#[test]
fn test_init_with_layer_installs_layer_content_and_records_origins() -> anyhow::Result<()>
{
    let fixture = LayeredFixture::new()?;
    let workspace = fixture.workspace();
    let cwd = workspace.path().to_path_buf();

    fixture.enable_layer(&cwd)?;
    fixture.init(Some("fake"), Some("Rust++"))?;

    assert!(cwd.join(".agents/skills/fake-review/SKILL.md").exists() == true, "layer skill must be installed");
    let overridden = fs::read_to_string(cwd.join(".agents/skills/rpp-coding-conventions/SKILL.md"))?;
    assert!(overridden.contains("Layer conventions") == true, "layer must override the baseline skill");
    let agents_md = fs::read_to_string(cwd.join("AGENTS.md"))?;
    assert!(agents_md.contains("## Rust++ Conventions") == true && agents_md.contains("## Private Rust++ notes") == true, "fragments of both systems");

    assert_eq!(origin_of(&cwd, ".agents/skills/fake-review/SKILL.md")?, Some("fake-layer".to_string()));
    assert_eq!(origin_of(&cwd, ".agents/skills/rpp-coding-conventions/SKILL.md")?, Some("fake-layer".to_string()));
    assert_eq!(origin_of(&cwd, ".agents/skills/git-workflow/SKILL.md")?, Some("baseline".to_string()));
    assert_eq!(origin_of(&cwd, "AGENTS.md")?, None, "AGENTS.md merges every system");

    Ok(())
}

#[test]
fn test_dropping_layer_switches_override_back_and_reports_orphans() -> anyhow::Result<()>
{
    let fixture = LayeredFixture::new()?;
    let workspace = fixture.workspace();
    let cwd = workspace.path().to_path_buf();

    fixture.enable_layer(&cwd)?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.disable_layer(&cwd)?;

    fixture.manager().update_full(None, None, false, false)?;

    let conventions = fs::read_to_string(cwd.join(".agents/skills/rpp-coding-conventions/SKILL.md"))?;
    assert!(conventions.contains("Layer conventions") == false, "the baseline version must come back");
    assert_eq!(origin_of(&cwd, ".agents/skills/rpp-coding-conventions/SKILL.md")?, Some("baseline".to_string()));
    assert!(cwd.join(".agents/skills/fake-review/SKILL.md").exists() == true, "update never deletes orphans");

    let orphans = crate::template_manager::doctor::tests::orphans(&fixture.manager(), &cwd)?;
    assert_eq!(orphans, vec![(crate::utils::normalize_path(&cwd.join(".agents/skills/fake-review/SKILL.md")), Some("fake-layer".to_string()))]);

    fixture.manager().remove_source("fake-layer", true, false, &mut crate::utils::AssumeYes)?;
    assert!(cwd.join(".agents/skills/fake-review").exists() == false, "remove --source deletes the layer's files");
    assert!(cwd.join(".agents/skills/rpp-coding-conventions/SKILL.md").exists() == true, "baseline files stay");
    assert!(crate::template_manager::doctor::tests::orphans(&fixture.manager(), &cwd)?.is_empty() == true);

    Ok(())
}

#[test]
fn test_layer_changed_after_fetch_blocks_update_until_refetch() -> anyhow::Result<()>
{
    let fixture = LayeredFixture::new()?;
    let workspace = fixture.workspace();
    let cwd = workspace.path().to_path_buf();

    fixture.enable_layer(&cwd)?;
    fixture.init(Some("fake"), Some("Rust++"))?;

    let mut config = crate::Config::load_workspace(&cwd)?;
    config.templates.layers[0].path = Some(".".to_string());
    config.save_workspace(&cwd)?;

    let err = fixture.manager().update_full(None, None, false, false).expect_err("a changed layer config must be refetched first");
    assert!(err.to_string().contains("templates --update") == true, "got: {err}");

    crate::TemplateManager { workspace: cwd.clone(), ..fixture.manager() }.fetch_layers(true, false)?;
    fixture.manager().update_full(None, None, false, false)?;

    Ok(())
}

#[test]
fn test_fetch_layer_with_wrong_id_keeps_cache_untouched() -> anyhow::Result<()>
{
    let fixture = LayeredFixture::new()?;
    let mut spec = fixture.spec();
    spec.id = "bogus-layer".to_string();

    let err = fixture.manager().fetch_layer(&spec).unwrap_err().to_string();
    assert!(err.contains("declares id 'fake-layer'") == true, "got: {err}");
    assert!(crate::template_layer::layer_cache_dir(&fixture.root.path().join("templates"), "bogus-layer").exists() == false);

    Ok(())
}

// ── Merge edge cases ─────────────────────────────────────────────────────────

/// Initializes `fake` with `Rust++`, makes AGENTS.md and the `fake` prompt diverge, and points merge at an Ollama mock
fn diverged_merge_fixture() -> anyhow::Result<(IntegrationFixture, mockito::ServerGuard)>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path();
    fs::write(workspace.join("AGENTS.md"), "# My project\n")?;
    fs::write(workspace.join(".fake/commands/init-session.md"), "# My session start\n")?;
    fs::write(workspace.join(".slopctl/config.yml"), "merge:\n  provider: ollama\n")?;
    let server = mockito::Server::new();
    crate::test_support::write_ollama_model_defaults(fixture.config_dir.path(), &server)?;
    Ok((fixture, server))
}

fn merge_options() -> MergeOptions<'static>
{
    MergeOptions { lang: Some("Rust++"), agent: Some("fake"), mission: None, ..Default::default() }
}

#[test]
fn test_merge_verbose_shows_messages_streams_and_token_usage() -> anyhow::Result<()>
{
    let (fixture, mut server) = diverged_merge_fixture()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.manager().merge(&merge_options(), true, false, true)?;
    let cut_off = crate::test_support::mock_ollama_reply(&mut server, "# Cut off", "length");
    let truncated = fixture.manager().merge(&merge_options(), false, false, true);
    assert!(truncated.is_err_and(|e| e.to_string() == "2 files could not be merged; see the messages above") == true);
    assert!(workspace.join("AGENTS.md.partial").is_file() == true);
    assert!(workspace.join(".fake/commands/init-session.md.partial").is_file() == true);

    cut_off.remove();
    fs::remove_file(workspace.join("AGENTS.md.partial"))?;
    fs::remove_file(workspace.join(".fake/commands/init-session.md.partial"))?;
    let _merged = crate::test_support::mock_ollama_reply(&mut server, "# Merged\n", "stop");
    fixture.manager().merge(&merge_options(), false, false, true)?;
    assert_eq!(fs::read_to_string(workspace.join(".fake/commands/init-session.md"))?, "# Merged\n");

    fixture.manager().merge(&merge_options(), false, false, true)?;
    Ok(())
}

#[test]
fn test_merge_skips_leftovers_of_earlier_runs_and_reports_llm_failures() -> anyhow::Result<()>
{
    let (fixture, mut server) = diverged_merge_fixture()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let _failure = server.mock("POST", "/api/chat").with_status(500).create();
    fs::write(workspace.join("AGENTS.md.merged"), "# Earlier preview\n")?;
    fs::write(workspace.join(".fake/commands/init-session.md.partial"), "# Earlier partial\n")?;

    fixture.manager().merge(&merge_options(), false, true, false)?;
    assert_eq!(fs::read_to_string(workspace.join("AGENTS.md.merged"))?, "# Earlier preview\n");
    assert_eq!(fs::read_to_string(workspace.join(".fake/commands/init-session.md.partial"))?, "# Earlier partial\n");

    // SPEC-37: the failed merge fails the command; the file with a leftover partial is only skipped.
    let failed = fixture.manager().merge(&merge_options(), false, false, false);
    assert!(failed.is_err_and(|e| e.to_string() == "1 file could not be merged; see the messages above") == true);
    assert_eq!(fs::read_to_string(workspace.join("AGENTS.md"))?, "# My project\n", "a failed merge leaves the file alone");
    Ok(())
}

#[test]
fn test_merge_reports_unusable_catalogs_trackers_and_files() -> anyhow::Result<()>
{
    let (fixture, _server) = diverged_merge_fixture()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let merge = |options: &MergeOptions| fixture.manager().merge(options, false, false, false).err().map(|e| e.to_string()).unwrap_or_default();

    assert!(merge(&MergeOptions { agent: Some("ghost"), ..merge_options() }).is_empty() == false, "an unknown agent");
    assert!(merge(&MergeOptions { lang: Some("Cobol"), ..merge_options() }).is_empty() == false, "an unknown language");

    fs::write(workspace.join("AGENTS.md"), [0xff, 0xfe])?;
    let unreadable = merge(&merge_options());
    assert!(unreadable.contains("AGENTS.md for merging") == true, "{}", unreadable);
    fs::write(workspace.join("AGENTS.md"), "# My project\n")?;

    fs::remove_file(fixture.config_dir.path().join(crate::model_defaults::MODEL_DEFAULTS_FILE))?;
    assert!(merge(&merge_options()).contains("models --update") == true, "no model catalog for the LLM (SPEC-47)");

    let tracker = workspace.join(".slopctl/tracker.yml");
    fs::remove_file(&tracker)?;
    fs::create_dir_all(&tracker)?;
    // Without --agent: an unreadable tracker installs nothing, which would fail before the tracker error.
    assert!(merge(&MergeOptions { agent: None, lang: None, ..merge_options() }).is_empty() == false, "an unreadable tracker");
    fs::remove_dir(&tracker)?;

    fs::write(fixture.config_dir.path().join("templates.yml"), "version: [broken")?;
    assert!(merge(&merge_options()).is_empty() == false, "a broken catalog");
    Ok(())
}

#[test]
fn test_merge_reports_new_files_it_cannot_create() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path();
    fs::remove_dir_all(workspace.join(".fake/commands"))?;
    fs::write(workspace.join(".fake/commands"), "a file where the prompt directory belongs")?;

    assert!(fixture.manager().merge(&merge_options(), false, false, false).is_err() == true);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_merge_reports_a_tracker_it_cannot_save() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path();
    fs::remove_file(workspace.join(".fake/commands/init-session.md"))?;
    let tracker = workspace.join(".slopctl/tracker.yml");
    fs::set_permissions(&tracker, fs::Permissions::from_mode(0o444))?;

    let result = fixture.manager().merge(&merge_options(), false, false, false);
    fs::set_permissions(&tracker, fs::Permissions::from_mode(0o644))?;
    assert!(result.is_err() == true, "a read-only tracker cannot record the recreated prompt");
    Ok(())
}

// ── Remove edge cases ────────────────────────────────────────────────────────

fn no_answers() -> crate::test_support::ScriptedPrompt
{
    crate::test_support::ScriptedPrompt::default()
}

/// Puts a directory where a tracked file belongs, so the file cannot be checked
fn replace_with_directory(path: &Path) -> anyhow::Result<()>
{
    fs::remove_file(path)?;
    fs::create_dir_all(path)?;
    Ok(())
}

#[test]
fn test_remove_commands_report_unusable_catalogs_trackers_and_files() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    let manager = fixture.manager();

    replace_with_directory(&workspace.join(".rpp.toml"))?;
    assert!(manager.remove(None, Some("Rust++"), true, false, &mut crate::utils::AssumeYes).is_err() == true);
    assert!(manager.remove_source("baseline", true, false, &mut crate::utils::AssumeYes).is_err() == true);
    assert!(manager.remove_purge(true, false, &mut crate::utils::AssumeYes).is_err() == true);

    let tracker = workspace.join(".slopctl/tracker.yml");
    fs::remove_file(&tracker)?;
    fs::create_dir_all(&tracker)?;
    assert!(manager.remove(None, Some("Rust++"), true, false, &mut crate::utils::AssumeYes).is_err() == true);
    assert!(manager.remove_source("baseline", true, false, &mut crate::utils::AssumeYes).is_err() == true);
    assert!(manager.remove_purge(true, false, &mut crate::utils::AssumeYes).is_err() == true);

    fs::write(fixture.config_dir.path().join(AGENT_DEFAULTS_FILE), "agents: [broken")?;
    assert!(manager.remove(Some("fake"), None, true, false, &mut crate::utils::AssumeYes).is_err() == true);
    assert!(manager.remove_purge(true, false, &mut crate::utils::AssumeYes).is_err() == true);
    Ok(())
}

#[test]
fn test_remove_commands_need_an_answer_unless_forced() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let manager = fixture.manager();

    assert!(manager.remove(None, Some("Rust++"), false, false, &mut no_answers()).is_err() == true);
    assert!(manager.remove_source("baseline", false, false, &mut no_answers()).is_err() == true);
    assert!(manager.remove_purge(false, false, &mut no_answers()).is_err() == true);
    assert!(fixture.workspace().path().join(".rpp.toml").is_file() == true);
    Ok(())
}

#[test]
fn test_remove_lang_lists_and_keeps_log_files_and_forgets_deleted_ones() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    let rpp = workspace.join(".rpp.toml");
    fs::write(&rpp, format!("max_width = 120\n{}\n# my notes\n", CHANGELOG_MARKER))?;
    fs::remove_file(workspace.join(".gitignore"))?;

    fixture.manager().remove(None, Some("Rust++"), true, true, &mut crate::utils::AssumeYes)?;
    fixture.manager().remove(None, Some("Rust++"), true, false, &mut crate::utils::AssumeYes)?;
    assert!(rpp.is_file() == true, "a file with a user log is kept");
    Ok(())
}

#[test]
fn test_remove_handles_workspaces_with_only_directories_or_kept_files() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();

    fs::create_dir_all(workspace.join(".bogus"))?;
    fixture.manager().remove(Some("bogus"), None, true, false, &mut crate::utils::AssumeYes)?;
    assert!(workspace.join(".bogus").exists() == false, "an empty marker directory goes with the agent");

    let user_skill = workspace.join(".bogus/skills/mine/SKILL.md");
    fs::create_dir_all(user_skill.with_file_name(""))?;
    fs::write(&user_skill, "# Mine\n")?;
    fixture.manager().remove(Some("bogus"), None, true, false, &mut crate::utils::AssumeYes)?;
    assert!(user_skill.is_file() == true, "an untracked skill is the user's");

    fs::write(workspace.join(".rpp.toml"), format!("{}\n", CHANGELOG_MARKER))?;
    fixture.manager().remove(None, Some("Rust++"), true, false, &mut crate::utils::AssumeYes)?;
    assert!(workspace.join(".rpp.toml").is_file() == true);
    Ok(())
}

#[test]
fn test_remove_agent_never_deletes_agents_md_named_by_an_agent() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let catalog = fs::read_to_string(fixture.config_dir.path().join("templates.yml"))?
        .replace("  foobar: {}\n", "  foobar:\n    instructions:\n      - source: AGENTS.md\n        target: '$workspace/AGENTS.md'\n");
    fs::write(fixture.config_dir.path().join("templates.yml"), catalog)?;
    fixture.init(Some("foobar"), None)?;

    fixture.manager().remove(Some("foobar"), None, true, false, &mut crate::utils::AssumeYes)?;
    assert!(fixture.workspace().path().join("AGENTS.md").is_file() == true);
    Ok(())
}

#[test]
fn test_remove_source_previews_reports_and_forgets_deleted_files() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    let manager = fixture.manager();

    manager.remove_source("unknown-layer", true, false, &mut crate::utils::AssumeYes)?;
    fs::remove_file(workspace.join(".gitignore"))?;
    manager.remove_source("baseline", true, true, &mut crate::utils::AssumeYes)?;
    assert!(workspace.join(".rpp.toml").is_file() == true, "a dry run deletes nothing");

    manager.remove_source("baseline", true, false, &mut crate::utils::AssumeYes)?;
    assert!(workspace.join(".rpp.toml").exists() == false);
    assert!(workspace.join("UPDATES.md").is_file() == true, "a file with a user log is kept");
    assert!(FileTracker::new(&workspace, crate::test_support::fixed_now)?.get_metadata(&workspace.join(".gitignore")).is_none() == true);
    Ok(())
}

#[test]
fn test_remove_purge_previews_and_reports_what_it_keeps() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let manager = fixture.manager();
    manager.remove_purge(true, false, &mut crate::utils::AssumeYes)?;

    fixture.init(Some("fake"), Some("Rust++"))?;
    let agents_md = fixture.workspace().path().join("AGENTS.md");
    fs::write(&agents_md, "# My own project notes\n")?;
    manager.remove_purge(false, true, &mut no_answers())?;
    manager.remove_purge(false, false, &mut crate::test_support::ScriptedPrompt::answering(&[true]))?;
    assert!(agents_md.is_file() == true, "a customized AGENTS.md stays without --force");
    assert!(fixture.workspace().path().join("UPDATES.md").is_file() == true, "a file with a user log stays without --force");

    manager.remove_purge(true, false, &mut crate::utils::AssumeYes)?;
    assert!(agents_md.exists() == false, "--force purges a customized AGENTS.md");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_remove_commands_report_files_and_trackers_they_cannot_write() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    let manager = fixture.manager();
    let set_mode = |path: &Path, mode: u32| fs::set_permissions(path, fs::Permissions::from_mode(mode));

    // A read-only workspace keeps its files; the failure is reported and the entry stays tracked.
    set_mode(&workspace, 0o555)?;
    let result = manager.remove(None, Some("Rust++"), true, false, &mut crate::utils::AssumeYes);
    set_mode(&workspace, 0o755)?;
    result?;
    assert!(workspace.join(".rpp.toml").is_file() == true);

    let tracker = workspace.join(".slopctl/tracker.yml");
    set_mode(&tracker, 0o444)?;
    let results = [
        manager.remove(None, Some("Rust++"), true, false, &mut crate::utils::AssumeYes),
        manager.remove_source("baseline", true, false, &mut crate::utils::AssumeYes),
        manager.remove_purge(true, false, &mut crate::utils::AssumeYes)
    ];
    set_mode(&tracker, 0o644)?;
    assert!(results.iter().all(|result| result.is_err() == true), "a read-only tracker cannot be saved");
    Ok(())
}

#[test]
fn test_remove_source_and_purge_report_workspaces_with_only_kept_files() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    let manager = fixture.manager();
    manager.remove_purge(false, true, &mut no_answers())?;

    // Only a modified file is left from the baseline, and only one deleted file is still tracked.
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    let others: Vec<std::path::PathBuf> = tracker
        .get_entries()
        .into_iter()
        .map(|(rel_path, _)| rel_path)
        .filter(|rel_path| rel_path != Path::new(".rpp.toml") && rel_path != Path::new(".gitignore"))
        .collect();
    for rel_path in others
    {
        tracker.remove_entry(&workspace.join(rel_path));
    }
    tracker.save()?;
    fs::write(workspace.join(".rpp.toml"), "max_width = 99\n")?;
    fs::remove_file(workspace.join(".gitignore"))?;
    manager.remove_source("baseline", false, true, &mut no_answers())?;
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    tracker.remove_entry(&workspace.join(".gitignore"));
    tracker.save()?;
    manager.remove_source("baseline", false, true, &mut no_answers())?;

    // Purge candidates that are each kept for a different reason
    let empty = IntegrationFixture::new()?;
    let workspace = empty.workspace().path().to_path_buf();
    fs::write(workspace.join("AGENTS.md"), format!("{}\n# Untouched template\n", TEMPLATE_MARKER))?;
    empty.manager().remove_purge(false, true, &mut no_answers())?;
    fs::write(workspace.join("AGENTS.md"), "# My own notes\n")?;
    empty.manager().remove_purge(false, true, &mut no_answers())?;
    fs::remove_file(workspace.join("AGENTS.md"))?;
    fs::write(workspace.join("UPDATES.md"), format!("# Log\n{}\n", CHANGELOG_MARKER))?;
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    tracker.record_installation(
        &workspace.join("UPDATES.md"),
        "sha".into(),
        5,
        crate::file_tracker::LANG_NONE.into(),
        crate::file_tracker::AGENT_ALL.into(),
        "integration".into()
    );
    tracker.save()?;
    empty.manager().remove_purge(false, true, &mut no_answers())?;
    fs::remove_file(workspace.join("UPDATES.md"))?;
    fs::create_dir_all(workspace.join(".agents/skills/mine"))?;
    fs::write(workspace.join(".agents/skills/mine/SKILL.md"), "# Mine\n")?;
    empty.manager().remove_purge(false, true, &mut no_answers())?;
    assert!(workspace.join(".agents/skills/mine/SKILL.md").is_file() == true);
    Ok(())
}

// ── Verify edge cases ────────────────────────────────────────────────────────

#[test]
fn test_verify_reports_problems_in_the_baseline_catalog() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let catalog = fixture.config_dir.path().join("templates.yml");
    let original = fs::read_to_string(&catalog)?;
    let problems = original.replace("main:\n  source: AGENTS.md", "main:\n  source: ''").replace(
        "  foobar: {}\n",
        "  foobar:\n    skills:\n      - source: skills/git-workflow\n      - source: alt/semantic-versioning\n      - source: 'https://github.com/bogus/skills'\n    \
         prompts:\n      - source: 'https://github.com/bogus/x/blob/main/p.md'\n        target: '$workspace/.bogus/instructions.md'\n"
    );
    let problems = problems.replace("    skills:\n      - source: 'skills/rpp-coding-conventions'\n", "    skills:\n      - source: 'other/git-workflow'\n");
    fs::write(&catalog, problems)?;
    let manager = fixture.manager();

    let error = manager
        .verify_from(
            Some(&crate::CatalogSource::uri(&fixture.config_dir.path().to_string_lossy())),
            &crate::CatalogSource::uri(&fixture.config_dir.path().to_string_lossy()),
            false
        )
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(error.contains("Verification found") == true, "{}", error);
    assert!(
        manager.verify_from(Some(&crate::CatalogSource::uri("https://github.com/owner")), &crate::CatalogSource::uri("https://github.com/owner"), false).is_err() ==
            true,
        "an unparsable GitHub source is only a warning, the catalog issues remain"
    );
    let url_with_path = crate::CatalogSource { path: Some("catalog"), ..crate::CatalogSource::uri("https://github.com/owner") };
    assert!(manager.verify_from(Some(&url_with_path), &url_with_path, false).is_err() == true, "a URL source names its directory itself");
    assert!(
        manager
            .verify_from(
                Some(&crate::CatalogSource::uri(&fixture.config_dir.path().join("missing").to_string_lossy())),
                &crate::CatalogSource::uri(&fixture.config_dir.path().join("missing").to_string_lossy()),
                false
            )
            .is_err() ==
            true
    );

    fs::write(&catalog, "version: [broken")?;
    assert!(
        manager
            .verify_from(
                Some(&crate::CatalogSource::uri(&fixture.config_dir.path().to_string_lossy())),
                &crate::CatalogSource::uri(&fixture.config_dir.path().to_string_lossy()),
                false
            )
            .is_err() ==
            true
    );
    Ok(())
}

#[test]
fn test_verify_lists_overlay_agents() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let overlay = fixture.workspace().path().join(".slopctl/agents/zed");
    fs::create_dir_all(&overlay)?;
    fs::write(
        overlay.join(crate::agent_overlay::AGENT_OVERLAY_FILE),
        "markers: [.zed]\nprompt_dir: $workspace/.zed/prompts\nskill_dir: $workspace/.zed/skills\nreads_cross_client_skills: false\n"
    )?;

    fixture.verify()?;
    Ok(())
}

#[test]
fn test_verify_checks_template_layers_and_lists_overrides() -> anyhow::Result<()>
{
    let fixture = LayeredFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let baseline_source = record_cache_as_fetched(&fixture.root.path().join("templates"))?;
    let source = baseline_source.path().to_string_lossy().into_owned();
    let verify = || fixture.manager().verify_from(Some(&crate::CatalogSource::uri(&source)), &crate::CatalogSource::uri(&source), false);
    fixture.enable_layer(&workspace)?;
    verify()?;

    // The layer source changes after the fetch: any changed file makes the cache stale (SPEC-08).
    let layer_source_skill = fixture.source.path().join("skills/fake-review/SKILL.md");
    let skill_before = fs::read_to_string(&layer_source_skill)?;
    fs::write(&layer_source_skill, "---\nname: fake-review\n---\n# Changed\n")?;
    assert!(verify().is_err() == true, "the source changed since the fetch");
    fs::write(&layer_source_skill, skill_before)?;
    verify()?;

    // A layer that overrides nothing
    let layer_dir = crate::template_layer::layer_cache_dir(&fixture.root.path().join("templates"), "fake-layer");
    let layer_catalog = layer_dir.join("templates.yml");
    let fetched = fs::read_to_string(&layer_catalog)?;
    fs::write(&layer_catalog, fetched.replace("\n      - source: skills/rpp-coding-conventions", ""))?;
    let mut overrides_nothing = fixture.manager();
    let captured = crate::test_support::capture(&mut overrides_nothing);
    let _ = overrides_nothing.verify_from(Some(&crate::CatalogSource::uri(&source)), &crate::CatalogSource::uri(&source), false);
    assert!(captured.out.text().contains("no baseline items overridden") == true);

    let broken = fetched.replace("id: fake-layer", "id: bogus-layer").replace("version: 5", "version: 4") + "skills:\n  - source: 'https://github.com/bogus/skills'\n";
    fs::write(&layer_catalog, broken)?;
    assert!(verify().is_err() == true, "wrong id, version and an uncached URL skill");
    fs::write(&layer_catalog, "version: [broken")?;
    assert!(verify().is_err() == true);

    let manifest = layer_dir.join(crate::template_layer::SOURCE_MANIFEST_FILE);
    fs::write(&manifest, "uri: [broken")?;
    assert!(verify().is_err() == true);
    fs::remove_dir_all(&layer_dir)?;
    assert!(verify().is_err() == true, "an unfetched layer");

    let mut config = crate::Config::load_workspace(&workspace)?;
    config.templates.layers[0].path = Some(".".to_string());
    config.save_workspace(&workspace)?;
    fixture.manager().fetch_layers(false, false)?;
    verify()?;
    config.templates.layers[0].path = None;
    config.save_workspace(&workspace)?;
    assert!(verify().is_err() == true, "the layer configuration changed since the fetch");

    let baseline = fixture.root.path().join("templates/templates.yml");
    let baseline_content = fs::read_to_string(&baseline)?;
    fixture.manager().fetch_layers(false, false)?;
    fs::write(&baseline, "version: [broken")?;
    assert!(verify().is_err() == true, "layers are still checked without a baseline version");
    fs::write(&baseline, baseline_content)?;

    fs::write(crate::Config::get_workspace_path(&workspace), "templates: [broken")?;
    assert!(verify().is_err() == true);
    Ok(())
}

#[test]
fn test_verify_compares_a_git_baseline_by_commit() -> anyhow::Result<()>
{
    let origin = tempfile::TempDir::new()?;
    let url =
        crate::test_support::make_repo(
            origin.path(),
            &[
                ("templates.yml", "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\n"),
                ("AGENTS.md", "# Project\n"),
                (
                    AGENT_DEFAULTS_FILE,
                    "version: 2\nagents:\n  - name: bogus\n    markers: [.bogus]\n    prompt_dir: $workspace/.bogus/prompts\n    skill_dir: \
                     $workspace/.bogus/skills\n    reads_cross_client_skills: false\n"
                )
            ]
        );
    let cache = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    let manager = crate::test_support::manager_in(cache.path().join("templates"), workspace.path());
    let source = crate::CatalogSource::uri(&url);
    manager.download_or_copy_templates_from(&source)?;

    manager.verify_from(Some(&source), &source, false)?;
    Ok(())
}

// ── Status and template listing ──────────────────────────────────────────────

#[test]
fn test_status_reports_an_empty_workspace_without_templates() -> anyhow::Result<()>
{
    let cache = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    let manager = crate::test_support::manager_in(cache.path().join("templates"), workspace.path());

    manager.status(true)?;
    manager.list_global()?;
    Ok(())
}

#[test]
fn test_status_reports_an_initialized_workspace_in_every_state() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let manager = fixture.manager();
    manager.status(true)?;

    let agents_md = fixture.workspace().path().join("AGENTS.md");
    fs::write(&agents_md, format!("{}\n# From the template\n", TEMPLATE_MARKER))?;
    manager.status(false)?;

    // A missing catalog only hides the template details; a broken one is an error
    let catalog = fixture.config_dir.path().join("templates.yml");
    let original = fs::read_to_string(&catalog)?;
    fs::write(&catalog, "version: [broken")?;
    assert!(manager.status(false).is_err() == true);
    fs::remove_file(&catalog)?;
    manager.status(true)?;
    fs::write(&catalog, "version: 5\nagents: {}\nlanguages: {}\n")?;
    manager.status(false)?;
    fs::write(&catalog, original)?;

    let tracker = fixture.workspace().path().join(".slopctl/tracker.yml");
    fs::remove_file(&tracker)?;
    fs::create_dir_all(&tracker)?;
    assert!(manager.status(false).is_err() == true);
    assert!(manager.list_global().is_err() == true);
    fs::remove_dir(&tracker)?;

    fs::write(fixture.config_dir.path().join(AGENT_DEFAULTS_FILE), "agents: [broken")?;
    assert!(manager.status(false).is_err() == true);
    assert!(manager.list_global().is_err() == true);
    Ok(())
}

#[test]
fn test_list_global_shows_agents_languages_skills_and_installed_extras() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let catalog = fixture.config_dir.path().join("templates.yml");
    let original = fs::read_to_string(&catalog)?;
    let with_agent_skill =
        original.replace("  foobar: {}\n", "  foobar:\n    skills:\n      - source: skills/git-workflow\n      - source: 'https://github.com/bogus/skills'\n");
    fs::write(&catalog, with_agent_skill)?;
    fixture.record_url_skill("https://github.com/bogus/skills", &["bogus-remote"])?;
    fixture.record_url_skill("https://github.com/bogus/skills/tree/main/remote", &["remote"])?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let manager = fixture.manager();

    // A tracked skill the catalog no longer lists
    let workspace = fixture.workspace().path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.record_installation(
        &workspace.join(".agents/skills/retired/SKILL.md"),
        "sha".into(),
        5,
        crate::file_tracker::LANG_NONE.into(),
        crate::file_tracker::AGENT_ALL.into(),
        "skill".into()
    );
    tracker.save()?;
    manager.list_global()?;

    fs::write(&catalog, "version: 5\nagents: {}\nlanguages:\n  Plain: {}\nskills:\n  - source: 'https://github.com/bogus/skills/tree/main/remote'\n")?;
    manager.list_global()?;
    fs::write(&catalog, "version: 5\nagents: {}\nlanguages: {}\n")?;
    manager.list_global()?;
    fs::write(&catalog, "version: [broken")?;
    assert!(manager.list_global().is_err() == true);
    Ok(())
}

#[test]
fn test_list_global_shows_template_systems_origins_and_overrides() -> anyhow::Result<()>
{
    let fixture = LayeredFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.enable_layer(&workspace)?;
    let mut manifest = crate::template_layer::SourceManifest::read(&fixture.root.path().join("templates"))?.unwrap_or_default();
    manifest.uri = "https://example.invalid/baseline.git".into();
    manifest.commit = Some("0123456789abcdef0123".into());
    manifest.write(&fixture.root.path().join("templates"))?;

    fixture.manager().list_global()?;
    Ok(())
}

// ── Template engine edge cases ───────────────────────────────────────────────

impl IntegrationFixture
{
    /// Rewrites the cached templates.yml with `edit`
    fn edit_catalog(&self, edit: impl Fn(String) -> String) -> anyhow::Result<()>
    {
        let path = self.config_dir.path().join("templates.yml");
        let catalog = fs::read_to_string(&path)?;
        fs::write(&path, edit(catalog))?;
        Ok(())
    }

    /// Writes a skill with only a SKILL.md into the template cache
    fn cache_skill(&self, name: &str) -> anyhow::Result<()>
    {
        let dir = self.config_dir.path().join("skills").join(name);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("SKILL.md"), format!("---\nname: {name}\n---\n# {name}\n"))?;
        Ok(())
    }

    /// Records the skills a URL yielded in the baseline manifest and caches them, as `templates --update` does
    fn record_url_skill(&self, url: &str, names: &[&str]) -> anyhow::Result<()>
    {
        let dir = self.config_dir.path();
        let mut manifest = crate::template_layer::SourceManifest::read(dir)?.unwrap_or_default();
        manifest.url_skills.insert(url.to_string(), names.iter().map(|name| name.to_string()).collect());
        manifest.write(dir)?;
        names.iter().try_for_each(|name| self.cache_skill(name))
    }

    fn init_with(&self, options: UpdateOptions) -> anyhow::Result<()>
    {
        self.manager().init(&options)
    }
}

fn init_options<'a>(agent: Option<&'a str>, lang: Option<&'a str>) -> UpdateOptions<'a>
{
    UpdateOptions { lang, agent, ..Default::default() }
}

#[test]
fn test_init_places_skills_with_explicit_targets() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.cache_skill("custom-skill-engine")?;
    fs::write(fixture.config_dir.path().join("single-skill-engine.md"), "# Single file skill\n")?;
    fixture.edit_catalog(|catalog| {
        catalog.replace(
            "skills:\n  - source: 'skills/git-workflow'\n",
            "skills:\n  - source: 'skills/git-workflow'\n  - source: 'skills/custom-skill-engine'\n    target: '$workspace/.custom/skills'\n  - source: \
             single-skill-engine.md\n  - source: skills/ghost-engine\n"
        )
    })?;
    let workspace = fixture.workspace().path();

    fixture.init(Some("fake"), Some("Rust++"))?;
    assert!(workspace.join(".custom/skills/custom-skill-engine/SKILL.md").is_file() == true);
    assert!(workspace.join(".agents/skills/single-skill-engine.md/single-skill-engine.md").is_file() == true, "a file skill is named after the file");

    let other = IntegrationFixture::new()?;
    fs::copy(fixture.config_dir.path().join("templates.yml"), other.config_dir.path().join("templates.yml"))?;
    other.cache_skill("custom-skill-engine")?;
    fs::write(other.config_dir.path().join("single-skill-engine.md"), "# Single file skill\n")?;
    other.init(None, Some("Rust++"))?;
    Ok(())
}

#[test]
fn test_userprofile_targets_and_skill_dirs_are_rejected() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.edit_catalog(|catalog| {
        catalog.replace("skills:\n  - source: 'skills/git-workflow'\n", "skills:\n  - source: 'skills/git-workflow'\n    target: '$userprofile'\n")
    })?;
    let skill_target = fixture.init(Some("fake"), Some("Rust++"));
    assert!(skill_target.is_err_and(|e| e.to_string().contains("templates.yml target '$userprofile' uses $userprofile, which is no longer supported")) == true);
    assert!(fixture.workspace().path().join("AGENTS.md").exists() == false, "nothing is installed");

    let other = IntegrationFixture::new()?;
    let defaults = fs::read_to_string(other.config_dir.path().join(AGENT_DEFAULTS_FILE))?
        .replace("skill_dir: '$workspace/.bogus/skills'", "skill_dir: '$userprofile/.bogus/skills'");
    fs::write(other.config_dir.path().join(AGENT_DEFAULTS_FILE), defaults)?;
    let removal = other.manager().remove(Some("bogus"), None, true, false, &mut crate::utils::AssumeYes);
    assert!(
        removal.is_err_and(|e| e.to_string().contains("no longer supported: slopctl installs only into the workspace")) == true,
        "even remove refuses the catalog"
    );
    Ok(())
}

#[test]
fn test_init_downloads_url_files_but_installs_url_skills_from_the_cache() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let remote_skill = "https://github.com/user/repo/tree/main/skills/remote-skill";
    fixture.edit_catalog(|catalog| {
        catalog
            .replace(
                "      - source: rpp-hint.md\n",
                "      - source: 'https://github.com/user/repo/blob/main/remote.md'\n        target: '$workspace/REMOTE.md'\n      - source: rpp-hint.md\n"
            )
            .replace(
                "skills:\n  - source: 'skills/git-workflow'\n",
                &format!("skills:\n  - source: 'skills/git-workflow'\n  - source: '{remote_skill}'\n  - source: 'https://github.com/user/empty'\n")
            )
    })?;
    fixture.record_url_skill(remote_skill, &["remote-skill"])?;
    fixture.record_url_skill("https://github.com/user/empty", &[])?;
    let mut server = mockito::Server::new();
    let _file = server.mock("GET", "/user/repo/main/remote.md").with_body("# Remote\n").create();
    let mut manager = fixture.manager();
    manager.github = crate::test_support::mock_github(&server);
    let workspace = fixture.workspace().path().to_path_buf();

    // Regression (SPEC-05): init downloaded URL skills live although the cache held them.
    manager.init(&init_options(Some("fake"), Some("Rust++")))?;
    assert_eq!(fs::read_to_string(workspace.join("REMOTE.md"))?, "# Remote\n");
    assert!(workspace.join(".agents/skills/remote-skill/SKILL.md").is_file() == true, "the URL skill comes from the cache, under its own name");

    // Refreshing from the cache: a URL skill is selected by its name (SPEC-26), a URL file cannot be refreshed
    manager.update_partial(&[], &["remote-skill".to_string()], Some("Rust++"), Some("fake"), true, false)?;
    assert!(manager.update_partial(&["REMOTE.md".to_string()], &[], Some("Rust++"), Some("fake"), true, false).is_err() == true);
    fs::remove_file(fixture.config_dir.path().join("rpp-format.toml"))?;
    let missing = manager.update_partial(&[".rpp.toml".to_string()], &[], Some("Rust++"), Some("fake"), true, false);
    assert!(missing.is_err_and(|e| e.to_string().contains("not found in local template cache")) == true);

    // Offline, the URL file is only a warning; the URL skill needs no network
    fs::write(fixture.config_dir.path().join("rpp-format.toml"), "max_width = 167\n")?;
    fs::remove_dir_all(workspace.join(".agents/skills/remote-skill"))?;
    fixture.manager().init(&UpdateOptions { force: true, ..init_options(Some("fake"), Some("Rust++")) })?;
    assert!(workspace.join(".agents/skills/remote-skill/SKILL.md").is_file() == true);
    Ok(())
}

#[test]
fn test_init_reports_missing_or_unusable_main_templates() -> anyhow::Result<()>
{
    let empty = tempfile::TempDir::new()?;
    let workspace = tempfile::TempDir::new()?;
    let no_cache = crate::test_support::manager_in(empty.path().join("templates"), workspace.path());
    assert!(no_cache.init(&init_options(Some("fake"), None)).is_err() == true);

    let fixture = IntegrationFixture::new()?;
    fixture.edit_catalog(|catalog| catalog.replace("main:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\n", ""))?;
    assert!(fixture.init(Some("fake"), None).is_err_and(|e| e.to_string().contains("Missing 'main'")) == true);
    assert!(fixture.merge_dry_run(None, None).is_err_and(|e| e.to_string().contains("Missing 'main'")) == true);

    let fixture = IntegrationFixture::new()?;
    fixture.edit_catalog(|catalog| catalog.replace("  source: AGENTS.md\n", "  source: 'https://github.com/user/repo/blob/main/AGENTS.md'\n"))?;
    assert!(fixture.init(Some("fake"), None).is_err() == true, "the main template cannot be downloaded offline");

    let fixture = IntegrationFixture::new()?;
    fs::remove_file(fixture.config_dir.path().join("AGENTS.md"))?;
    assert!(fixture.init(Some("fake"), None).is_err_and(|e| e.to_string().contains("Main template not found")) == true);

    let fixture = IntegrationFixture::new()?;
    fs::write(fixture.config_dir.path().join("AGENTS.md"), [0xff, 0xfe])?;
    assert!(fixture.init(Some("fake"), None).is_err() == true, "a main template that is not text");
    // Without --agent: fake was never installed, which would fail before the template is read.
    assert!(fixture.merge_dry_run(None, None).is_err_and(|e| e.to_string().contains("not installed") == false) == true);
    Ok(())
}

#[test]
fn test_init_handles_preambles_missions_directories_and_plain_main_templates() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fs::write(fixture.config_dir.path().join("preamble.md"), "## Preamble\n")?;
    fs::write(fixture.config_dir.path().join("rpp-hint.md"), [0xff, 0xfe])?;
    fixture.edit_catalog(|catalog| {
        catalog.replace("principles:\n", "preamble:\n  - source: preamble.md\n    target: '$instructions'\n\nprinciples:\n").replace(
            "  fake:\n    prompts:\n", "  fake:\n    directories:\n      - target: '$workspace/.fake/cache'\n      - target: '$workspace/.fake/cache'\n    prompts:\n"
        )
    })?;
    fixture.init_with(UpdateOptions { mission: Some("Ship small, safe changes."), ..init_options(Some("fake"), Some("Rust++")) })?;
    let agents_md = fs::read_to_string(fixture.workspace().path().join("AGENTS.md"))?;
    assert!(agents_md.contains("## Preamble") == true && agents_md.contains("Ship small, safe changes.") == true, "{}", agents_md);
    assert!(fixture.workspace().path().join(".fake/cache").is_dir() == true);

    // A catalog without fragments installs the main template as is
    let plain = IntegrationFixture::new()?;
    fs::write(
        plain.config_dir.path().join("templates.yml"),
        "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\n  fake: {}\n  foobar: {}\nlanguages: {}\n"
    )?;
    plain.init(Some("bogus"), None)?;
    assert!(fs::read_to_string(plain.workspace().path().join("AGENTS.md"))?.contains(TEMPLATE_MARKER) == true);
    Ok(())
}

#[test]
fn test_init_reports_broken_includes_and_agent_skills_missing_from_the_cache() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.edit_catalog(|catalog| catalog.replace("  CppScript:\n    includes: [cmake]\n", "  CppScript:\n    includes: [ghost]\n"))?;
    assert!(fixture.init(None, Some("CppScript")).is_err_and(|e| e.to_string().contains("Include 'ghost'")) == true);

    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.edit_catalog(|catalog| catalog.replace("  fake:\n    prompts:\n", "  fake:\n    skills:\n      - source: skills/fake-only-engine\n    prompts:\n"))?;
    assert!(fixture.manager().update_full(None, None, false, false).is_err() == true, "an agent skill missing from the cache");
    Ok(())
}

#[test]
fn test_merge_leaves_out_files_that_are_not_text() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fs::write(fixture.config_dir.path().join("skills/git-workflow/logo.png"), [0x89, 0x50, 0xff, 0xfe])?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.merge_dry_run(Some("fake"), Some("Rust++"))?;
    Ok(())
}

#[test]
fn test_init_preflight_reports_targets_in_the_way() -> anyhow::Result<()>
{
    let preflight_error = |setup: &dyn Fn(&IntegrationFixture) -> anyhow::Result<()>| -> anyhow::Result<String> {
        let fixture = IntegrationFixture::new()?;
        setup(&fixture)?;
        Ok(fixture.init(Some("fake"), Some("Rust++")).err().map(|e| e.to_string()).unwrap_or_default())
    };

    let agents_md_dir = preflight_error(&|fixture| Ok(fs::create_dir_all(fixture.workspace().path().join("AGENTS.md"))?))?;
    assert!(agents_md_dir.contains("is a directory") == true, "{}", agents_md_dir);
    let marker_file = preflight_error(&|fixture| Ok(fs::write(fixture.workspace().path().join(".fake"), "a file")?))?;
    assert!(marker_file.contains("exists as a file") == true, "{}", marker_file);
    let parent_file = preflight_error(&|fixture| {
        fs::create_dir_all(fixture.workspace().path().join(".fake"))?;
        Ok(fs::write(fixture.workspace().path().join(".fake/commands"), "a file")?)
    })?;
    assert!(parent_file.contains("is not a directory") == true, "{}", parent_file);
    let target_dir = preflight_error(&|fixture| Ok(fs::create_dir_all(fixture.workspace().path().join(".rpp.toml"))?))?;
    assert!(target_dir.contains("exists as a directory") == true, "{}", target_dir);
    let duplicate = preflight_error(&|fixture| {
        fixture.edit_catalog(|catalog| {
            catalog.replace(
                "      - source: git-workflow-summary.md\n",
                "      - source: git-workflow-summary.md\n        target: '$workspace/.rpp.toml'\n      - source: git-workflow-summary.md\n"
            )
        })
    })?;
    assert!(duplicate.contains("duplicate target") == true, "{}", duplicate);
    let source_dir = preflight_error(&|fixture| {
        let source = fixture.config_dir.path().join("rpp-format.toml");
        fs::remove_file(&source)?;
        Ok(fs::create_dir_all(&source)?)
    })?;
    assert!(source_dir.is_empty() == false, "a source that is a directory cannot be hashed");
    Ok(())
}

#[test]
fn test_init_shares_or_refuses_files_owned_by_another_language() -> anyhow::Result<()>
{
    let shared_gitignore = |fixture: &IntegrationFixture| -> anyhow::Result<()> {
        fs::write(fixture.config_dir.path().join("cppscript-gitignore"), "build/\n")?;
        fixture.edit_catalog(|catalog| {
            catalog.replace(
                "      - source: cppscript-format.json\n        target: '$workspace/.cppscript-format'\n      - source: shared-gitignore\n",
                "      - source: cppscript-format.json\n        target: '$workspace/.cppscript-format'\n      - source: cppscript-gitignore\n"
            )
        })
    };

    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    shared_gitignore(&fixture)?;
    fs::write(fixture.workspace().path().join(".gitignore"), "mine/\n")?;
    let modified = fixture.init(Some("fake"), Some("CppScript")).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(modified.contains("has local modifications") == true, "{}", modified);

    // A merged file whose template moved on is kept, or replaced with --force
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let rpp = fixture.workspace().path().join(".rpp.toml");
    fs::write(&rpp, "merged = true\n")?;
    let mut tracker = FileTracker::new(fixture.workspace().path(), crate::test_support::fixed_now)?;
    let metadata = tracker.get_metadata(&rpp).cloned().ok_or_else(|| anyhow::anyhow!("not tracked"))?;
    tracker.record(&rpp, FileTracker::calculate_sha256(&rpp)?, Some("old-template".into()), 5, &crate::file_tracker::Provenance {
        lang:     metadata.lang.clone(),
        agent:    metadata.agent.clone(),
        category: metadata.category.clone(),
        origin:   metadata.origin.clone()
    });
    tracker.save()?;
    fixture.init(Some("bogus"), Some("Rust++"))?;
    assert_eq!(fs::read_to_string(&rpp)?, "merged = true\n");
    fixture.init_force(Some("fake"), Some("Rust++"))?;
    assert!(fs::read_to_string(&rpp)? != "merged = true\n");
    Ok(())
}

#[test]
fn test_init_dry_run_previews_every_planned_action() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path();
    fs::write(workspace.join("AGENTS.md"), format!("{}\n# From the template\n", TEMPLATE_MARKER))?;
    fs::write(fixture.config_dir.path().join("rpp-format.toml"), "max_width = 140\n")?;
    fs::create_dir_all(workspace.join(".bogus"))?;
    let dry_run = |force: bool| fixture.init_with(UpdateOptions { dry_run: true, force, ..init_options(Some("bogus"), Some("Rust++")) });
    dry_run(false)?;

    fs::write(workspace.join("AGENTS.md"), "# My own notes\n")?;
    dry_run(false)?;
    dry_run(true)?;
    assert_eq!(fs::read_to_string(workspace.join("AGENTS.md"))?, "# My own notes\n");
    Ok(())
}

#[test]
fn test_init_reports_unusable_trackers_and_main_files() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path();
    // An AGENTS.md slopctl never wrote is the user's: init keeps it, whatever it holds (SPEC-15).
    fs::write(workspace.join("AGENTS.md"), [0xff, 0xfe])?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    assert_eq!(fs::read(workspace.join("AGENTS.md"))?, vec![0xff, 0xfe]);
    fs::remove_file(workspace.join("AGENTS.md"))?;
    fs::remove_file(workspace.join(".slopctl/tracker.yml"))?;
    crate::test_support::break_tracker(workspace);
    assert!(fixture.init(Some("fake"), Some("Rust++")).is_err() == true);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_a_failed_init_still_records_what_it_wrote() -> anyhow::Result<()>
{
    // Regression (SPEC-14): the tracker was saved only at the end, so files written before a failure
    // stayed untracked, and an untracked AGENTS.md counts as the user's own.
    use std::os::unix::fs::PermissionsExt;

    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let commands = workspace.join(".fake/commands");
    fs::create_dir_all(&commands)?;
    fs::set_permissions(&commands, fs::Permissions::from_mode(0o555))?;
    let result = fixture.init(Some("fake"), Some("Rust++"));
    fs::set_permissions(&commands, fs::Permissions::from_mode(0o755))?;

    assert!(result.is_err() == true, "the prompt cannot be written");
    assert!(workspace.join("AGENTS.md").is_file() == true);
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&workspace.join("AGENTS.md")).is_some() == true, "AGENTS.md is recorded although a later write failed");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_init_reports_targets_it_cannot_write() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    let set_mode = |path: &Path, mode: u32| fs::set_permissions(path, fs::Permissions::from_mode(mode));

    // A file that cannot be written fails the install
    let prompt = workspace.join(".fake/commands/init-session.md");
    fs::remove_file(&prompt)?;
    set_mode(&workspace.join(".fake/commands"), 0o555)?;
    let copy = fixture.init_force(Some("fake"), Some("Rust++"));
    set_mode(&workspace.join(".fake/commands"), 0o755)?;
    assert!(copy.is_err() == true);

    // So does an AGENTS.md that cannot be written, and an unreadable tracked target
    fs::write(workspace.join("AGENTS.md"), format!("{}\n# From the template\n", TEMPLATE_MARKER))?;
    set_mode(&workspace.join("AGENTS.md"), 0o444)?;
    let main = fixture.init_force(Some("fake"), Some("Rust++"));
    set_mode(&workspace.join("AGENTS.md"), 0o644)?;
    assert!(main.is_err() == true);
    set_mode(&workspace.join(".rpp.toml"), 0o000)?;
    let unreadable = fixture.init_force(Some("fake"), Some("Rust++"));
    set_mode(&workspace.join(".rpp.toml"), 0o644)?;
    assert!(unreadable.is_err() == true);

    // A dangling link in a cached skill is no file to install
    std::os::unix::fs::symlink(workspace.join("missing"), fixture.config_dir.path().join("skills/git-workflow/dangling"))?;
    fixture.init_force(Some("fake"), Some("Rust++"))?;
    assert!(workspace.join(".agents/skills/git-workflow/dangling").exists() == false);
    Ok(())
}

#[test]
fn test_engine_reports_a_missing_cache_and_tracker_behind_loaded_catalogs() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let manager = fixture.manager();
    let catalogs = crate::agent_overlay::load_effective_catalogs(&manager.config_dir, None, &manager.workspace)?;
    let engine = crate::template_engine::TemplateEngine::new(&manager);

    crate::test_support::break_tracker(&manager.workspace);
    assert!(manager.install(&engine, &init_options(Some("fake"), Some("Rust++")), &catalogs).is_err() == true);
    fs::remove_file(manager.config_dir.join("templates.yml"))?;
    let missing = manager.install(&engine, &init_options(Some("fake"), Some("Rust++")), &catalogs);
    assert!(missing.is_err_and(|e| e.to_string().contains("Global templates not found")) == true);
    Ok(())
}

#[test]
fn test_init_handles_deleted_shared_and_modified_files_on_another_install() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path();
    fs::remove_file(workspace.join(".rpp.toml"))?;
    fs::write(workspace.join(".gitignore"), "mine/\n")?;
    fixture.init_with(UpdateOptions { dry_run: true, ..init_options(Some("bogus"), Some("Rust++")) })?;
    fixture.init(Some("bogus"), Some("Rust++"))?;
    assert!(workspace.join(".rpp.toml").is_file() == true, "a tracked file that was deleted is installed again");
    assert_eq!(fs::read_to_string(workspace.join(".gitignore"))?, "mine/\n");

    // An unmodified file owned by one language cannot take another language's different template
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    fs::write(fixture.config_dir.path().join("cppscript-gitignore"), "build/\n")?;
    fixture.edit_catalog(|catalog| {
        catalog.replace(
            "      - source: cppscript-format.json\n        target: '$workspace/.cppscript-format'\n      - source: shared-gitignore\n",
            "      - source: cppscript-format.json\n        target: '$workspace/.cppscript-format'\n      - source: cppscript-gitignore\n"
        )
    })?;
    let shared = fixture.init(Some("fake"), Some("CppScript")).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(shared.contains("already owned by another language or agent") == true, "{}", shared);

    // Neither can a merged one whose template moved on
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let gitignore = fixture.workspace().path().join(".gitignore");
    let mut tracker = FileTracker::new(fixture.workspace().path(), crate::test_support::fixed_now)?;
    let metadata = tracker.get_metadata(&gitignore).cloned().ok_or_else(|| anyhow::anyhow!("not tracked"))?;
    tracker.record(&gitignore, metadata.original_sha.clone(), Some("old-template".into()), 5, &crate::file_tracker::Provenance {
        lang:     metadata.lang.clone(),
        agent:    metadata.agent.clone(),
        category: metadata.category.clone(),
        origin:   metadata.origin.clone()
    });
    tracker.save()?;
    let merged = fixture.init(Some("fake"), Some("CppScript")).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(merged.contains("cannot be shared with a new language or agent") == true, "{}", merged);
    Ok(())
}

#[test]
fn test_init_installs_a_plain_main_template_with_a_mission_and_rejects_one_that_is_not_text() -> anyhow::Result<()>
{
    let plain = IntegrationFixture::new()?;
    fs::write(
        plain.config_dir.path().join("templates.yml"),
        "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\n  fake: {}\n  foobar: {}\nlanguages: {}\n"
    )?;
    plain.init_with(UpdateOptions { mission: Some("Keep it simple."), ..init_options(Some("bogus"), None) })?;
    assert!(fs::read_to_string(plain.workspace().path().join("AGENTS.md"))?.contains("Keep it simple.") == true);

    // Without a mission the plain template is copied as it is; one that is not text fails.
    fs::remove_file(plain.workspace().path().join(".slopctl/config.yml"))?;
    fs::write(plain.config_dir.path().join("AGENTS.md"), [0xff, 0xfe])?;
    assert!(plain.init_force(Some("bogus"), None).is_err() == true);
    Ok(())
}

#[test]
fn test_skills_from_urls_need_github_and_the_cache() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.edit_catalog(|catalog| {
        catalog.replace(
            "      - source: rpp-hint.md\n", "      - source: 'https://example.com/remote.md'\n        target: '$workspace/REMOTE.md'\n      - source: rpp-hint.md\n"
        )
    })?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    assert!(fixture.workspace().path().join("REMOTE.md").exists() == false, "a non-GitHub file URL is only a warning");

    fixture.edit_catalog(|catalog| {
        catalog.replace("skills:\n  - source: 'skills/git-workflow'\n", "skills:\n  - source: 'skills/git-workflow'\n  - source: 'https://example.com/skill'\n")
    })?;
    // A URL skill the cache does not hold fails every strict load (SPEC-05)
    let not_cached = "skill 'https://example.com/skill' is not cached; run 'slopctl templates --update'";
    assert!(fixture.init_force(Some("fake"), Some("Rust++")).is_err_and(|e| e.to_string() == not_cached) == true);
    assert!(fixture.manager().update_full(None, None, false, false).is_err_and(|e| e.to_string() == not_cached) == true);
    Ok(())
}

#[test]
fn test_uncached_url_skills_fail_strict_loads_and_are_skipped_by_lenient_ones() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.edit_catalog(|catalog| {
        catalog.replace(
            "    skills:\n      - source: 'skills/rpp-coding-conventions'\n", "    skills:\n      - source: 'https://github.com/user/repo/tree/main/rpp-remote'\n"
        )
    })?;

    assert!(fixture.init(Some("bogus"), None).is_err_and(|e| e.to_string().contains("is not cached; run 'slopctl templates --update'")) == true);
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.status(false)?;
    assert!(captured.err.text().contains("Skipping skill 'https://github.com/user/repo/tree/main/rpp-remote'") == true, "{}", captured.err.text());
    Ok(())
}

#[test]
fn test_update_refreshes_single_file_skills_from_the_cache() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fs::write(fixture.config_dir.path().join("single-skill-update.md"), "# Single\n")?;
    fixture.edit_catalog(|catalog| {
        catalog.replace("skills:\n  - source: 'skills/git-workflow'\n", "skills:\n  - source: 'skills/git-workflow'\n  - source: single-skill-update.md\n")
    })?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    fs::write(fixture.config_dir.path().join("single-skill-update.md"), "# Single v2\n")?;

    fixture.manager().update_full(None, None, false, false)?;
    let installed = fixture.workspace().path().join(".agents/skills/single-skill-update.md/single-skill-update.md");
    assert_eq!(fs::read_to_string(installed)?, "# Single v2\n");
    Ok(())
}

// ── Skill placement as reconciliation (SPEC 10.2) ────────────────────────────

/// Every skill copy (a directory with a SKILL.md) in the fixture's skill directories, relative and sorted
fn skill_copies(workspace: &Path) -> Vec<String>
{
    let mut copies: Vec<String> = [".agents/skills", ".bogus/skills", ".fake/skills"]
        .iter()
        .flat_map(|dir| {
            crate::utils::read_dir_lenient(&workspace.join(dir))
                .filter(|entry| entry.path().join("SKILL.md").is_file() == true)
                .map(|entry| format!("{}/{}", dir, entry.file_name().to_string_lossy()))
                .collect::<Vec<_>>()
        })
        .collect();
    copies.sort();
    copies
}

/// `names` as copies in `dir`
fn copies_in(dir: &str, names: &[&str]) -> Vec<String>
{
    names.iter().map(|name| format!("{}/{}", dir, name)).collect()
}

const RUST_SKILLS: [&str; 3] = ["git-workflow", "rpp-coding-conventions", "semantic-versioning"];

#[test]
fn test_skills_follow_the_installed_agents() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();

    fixture.init(None, Some("Rust++"))?;
    assert_eq!(skill_copies(&workspace), copies_in(".agents/skills", &RUST_SKILLS), "without agents the shared directory holds every skill");

    // A native-only agent joins: every skill moves into its directory, no hydration step (SPEC-24).
    fixture.init(Some("bogus"), None)?;
    assert_eq!(skill_copies(&workspace), copies_in(".bogus/skills", &RUST_SKILLS));

    // A cross-client reader joins: the shared copies come back.
    fixture.init(Some("fake"), None)?;
    let mut both = copies_in(".agents/skills", &RUST_SKILLS);
    both.extend(copies_in(".bogus/skills", &RUST_SKILLS));
    assert_eq!(skill_copies(&workspace), both);

    // Owners record who needs a copy, never the flags of the command that wrote it (SPEC-20, SPEC-21).
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    let owners = |path: &str| tracker.get_metadata(&workspace.join(path)).map(|meta| (meta.lang.clone(), meta.agent.clone()));
    assert_eq!(owners(".agents/skills/rpp-coding-conventions/SKILL.md"), Some((vec!["Rust++".to_string()], vec!["fake".to_string()])));
    assert_eq!(owners(".bogus/skills/rpp-coding-conventions/SKILL.md"), Some((vec!["Rust++".to_string()], vec!["bogus".to_string()])));
    assert_eq!(owners(".agents/skills/git-workflow/SKILL.md"), Some((Vec::new(), vec!["fake".to_string()])));

    fixture.remove_agent("bogus")?;
    assert_eq!(skill_copies(&workspace), copies_in(".agents/skills", &RUST_SKILLS), "the native copies go with their only reader");
    fixture.remove_agent("fake")?;
    assert_eq!(skill_copies(&workspace), copies_in(".agents/skills", &RUST_SKILLS), "without agents the shared directory stays");
    fixture.remove_lang("Rust++")?;
    assert_eq!(skill_copies(&workspace), copies_in(".agents/skills", &["git-workflow", "semantic-versioning"]), "top-level skills belong to the workspace");
    Ok(())
}

#[test]
fn test_remove_all_moves_skills_to_the_shared_directory() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    assert_eq!(skill_copies(&workspace), copies_in(".bogus/skills", &RUST_SKILLS));

    fixture.remove_all()?;

    assert_eq!(skill_copies(&workspace), copies_in(".agents/skills", &RUST_SKILLS), "the language still needs its skills, now in the shared dir");
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert!(tracker.get_installed_agents().is_empty() == true);
    assert_eq!(tracker.get_installed_languages(), vec!["Rust++".to_string()]);
    Ok(())
}

#[test]
fn test_removing_an_agent_that_owns_the_shared_directory_keeps_other_readers_copies() -> anyhow::Result<()>
{
    // Regression (SPEC-23): foobar's skill_dir is .agents/skills itself, and removing it wiped
    // every shared copy although fake still reads them.
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("foobar"), Some("Rust++"))?;
    fixture.init(Some("fake"), None)?;

    fixture.remove_agent("foobar")?;

    assert_eq!(skill_copies(&workspace), copies_in(".agents/skills", &RUST_SKILLS));
    Ok(())
}

#[test]
fn test_adding_an_agent_skips_a_language_that_left_the_catalog() -> anyhow::Result<()>
{
    // SPEC-24: adding a native-only agent must not fail once an installed language was dropped
    // upstream; placement skips a language the catalog no longer has.
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(None, Some("Rust++"))?;
    fixture.edit_catalog(|catalog| catalog.replace("  Rust++:\n", "  RustPlusPlus:\n"))?;

    fixture.init(Some("bogus"), None)?;

    assert!(workspace.join(".bogus/skills/git-workflow/SKILL.md").exists() == true);
    Ok(())
}

#[test]
fn test_an_agent_skill_overrides_the_shared_skill_of_the_same_name() -> anyhow::Result<()>
{
    // SPEC-27: fake ships its own git-workflow; it gets the variant and stops reading the shared copy.
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let variant = fixture.config_dir.path().join("agents/fake/git-workflow");
    fs::create_dir_all(&variant)?;
    fs::write(variant.join("SKILL.md"), "# fake's git-workflow\n")?;
    fixture.edit_catalog(|catalog| catalog.replace("  fake:\n    prompts:\n", "  fake:\n    skills:\n      - source: agents/fake/git-workflow\n    prompts:\n"))?;

    fixture.init(Some("fake"), None)?;
    assert_eq!(fs::read_to_string(workspace.join(".fake/skills/git-workflow/SKILL.md"))?, "# fake's git-workflow\n");
    assert!(workspace.join(".agents/skills/git-workflow").exists() == false, "no other reader needs the shared copy");
    assert!(workspace.join(".agents/skills/semantic-versioning/SKILL.md").exists() == true, "skills fake does not override stay shared");

    fixture.init(Some("foobar"), None)?;
    assert!(workspace.join(".agents/skills/git-workflow/SKILL.md").exists() == true, "foobar reads the shared copy");
    Ok(())
}

#[test]
fn test_remove_reconciles_skills_and_keeps_modified_and_untracked_copies() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    let modified = workspace.join(".bogus/skills/git-workflow/SKILL.md");
    fs::write(&modified, "# my notes\n")?;
    let untracked = workspace.join(".agents/skills/semantic-versioning/SKILL.md");
    fs::create_dir_all(untracked.with_file_name(""))?;
    fs::write(&untracked, "# mine\n")?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.remove(Some("bogus"), None, false, true, &mut crate::test_support::ScriptedPrompt::default())?;
    // Paths are compared with forward slashes on every platform.
    let preview = captured.out.take().replace('\\', "/");
    assert!(preview.contains(".agents/skills/rpp-coding-conventions/SKILL.md (would be created)") == true, "{}", preview);
    assert!(preview.contains(".bogus/skills/rpp-coding-conventions/SKILL.md (would be removed as stale)") == true, "{}", preview);

    manager.remove(Some("bogus"), None, false, false, &mut crate::test_support::ScriptedPrompt::answering(&[true]))?;

    assert_eq!(fs::read_to_string(&modified)?, "# my notes\n", "a modified copy that is no longer placed is kept without --force");
    assert_eq!(fs::read_to_string(&untracked)?, "# mine\n", "an untracked file where a copy belongs is never replaced without --force");
    assert!(workspace.join(".bogus/skills/rpp-coding-conventions").exists() == false);
    assert!(workspace.join(".agents/skills/rpp-coding-conventions/SKILL.md").exists() == true, "the remaining language's skill is placed again");
    assert!(captured.out.take().contains("+ ") == true, "the confirmation lists the copies it places");
    Ok(())
}

#[test]
fn test_init_reports_skill_copies_it_moves_replaces_or_keeps() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(None, Some("Rust++"))?;
    let untracked = workspace.join(".bogus/skills/semantic-versioning/SKILL.md");
    fs::create_dir_all(untracked.with_file_name(""))?;
    fs::write(&untracked, "# mine\n")?;
    let modified = workspace.join(".agents/skills/git-workflow/SKILL.md");
    fs::write(&modified, "# my notes\n")?;
    fs::write(fixture.config_dir.path().join("skills/rpp-coding-conventions/SKILL.md"), "# rpp v2\n")?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.init(&UpdateOptions { agent: Some("bogus"), dry_run: true, ..Default::default() })?;
    // Paths are compared with forward slashes on every platform.
    let preview = captured.out.take().replace('\\', "/");
    assert!(preview.contains(".agents/skills/rpp-coding-conventions/SKILL.md (would be removed - no longer placed)") == true, "{}", preview);
    assert!(preview.contains("semantic-versioning/SKILL.md (skipped - not installed by slopctl; use --force to replace it)") == true, "{}", preview);
    assert!(
        preview.contains("git-workflow/SKILL.md (skipped - local modifications preserved") == true,
        "a modified copy that is no longer placed is kept: {}",
        preview
    );

    manager.init(&UpdateOptions { agent: Some("bogus"), ..Default::default() })?;
    assert!(captured.out.take().contains("(skipped - not installed by slopctl; use --force to replace it)") == true);
    assert_eq!(fs::read_to_string(&untracked)?, "# mine\n", "an untracked copy stays without --force");
    assert_eq!(fs::read_to_string(&modified)?, "# my notes\n");
    assert_eq!(fs::read_to_string(workspace.join(".bogus/skills/rpp-coding-conventions/SKILL.md"))?, "# rpp v2\n");

    fs::write(fixture.config_dir.path().join("skills/rpp-coding-conventions/SKILL.md"), "# rpp v3\n")?;
    manager.init(&UpdateOptions { agent: Some("fake"), dry_run: true, ..Default::default() })?;
    assert!(
        captured.out.take().replace('\\', "/").contains(".bogus/skills/rpp-coding-conventions/SKILL.md (would be overwritten)") == true,
        "an unedited copy of an older template"
    );
    fixture.init_force(Some("bogus"), None)?;
    assert_eq!(fs::read_to_string(&untracked)?, "---\nname: semantic-versioning\n---\n# semantic-versioning\n", "--force replaces the untracked copy");
    Ok(())
}

#[test]
fn test_update_replaces_skill_owners_stamped_by_older_versions() -> anyhow::Result<()>
{
    // Regression (SPEC-20): top-level copies took their owners from the flags of the command that
    // wrote them. Reconciliation replaces them with who needs the copy, even when nothing is written.
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;
    let git_workflow = workspace.join(".agents/skills/git-workflow/SKILL.md");
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    tracker.add_owners(&git_workflow, &crate::file_tracker::Provenance::new("Rust++", crate::file_tracker::AGENT_ALL, "skill"));
    tracker.save()?;
    let stamped = || -> anyhow::Result<Vec<String>> {
        Ok(FileTracker::new(&workspace, crate::test_support::fixed_now)?.get_metadata(&git_workflow).map(|meta| meta.lang.clone()).unwrap_or_default())
    };

    fixture.manager().update_full(None, None, false, true)?;
    assert_eq!(stamped()?, vec!["Rust++".to_string()], "a dry run saves nothing");

    fixture.manager().update_full(None, None, false, false)?;
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    let metadata = tracker.get_metadata(&git_workflow).ok_or_else(|| anyhow::anyhow!("git-workflow is tracked"))?;
    assert_eq!((metadata.lang.clone(), metadata.agent.clone()), (Vec::new(), vec!["fake".to_string()]), "a top-level skill belongs to no language");
    Ok(())
}

#[test]
fn test_remove_reconciles_an_agent_that_left_only_skill_copies() -> anyhow::Result<()>
{
    // The user deleted fake's directory (its prompt and marker) by hand, so only skills are left to settle.
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(Some("bogus"), None)?;
    fs::remove_dir_all(workspace.join(".fake"))?;

    fixture.remove_agent("fake")?;

    assert_eq!(skill_copies(&workspace), copies_in(".bogus/skills", &RUST_SKILLS), "no installed agent reads .agents/skills any more");
    assert_eq!(FileTracker::new(&workspace, crate::test_support::fixed_now)?.get_installed_agents(), vec!["bogus".to_string()]);
    Ok(())
}

#[test]
fn test_init_merges_identical_file_entries_and_fails_on_missing_sources() -> anyhow::Result<()>
{
    // Rust++ and an integration both ship .rpp.toml from the same source.
    let fixture = IntegrationFixture::new()?;
    fixture.edit_catalog(|catalog| {
        catalog.replace(
            "integration:\n  git:\n    files:\n",
            "integration:\n  git:\n    files:\n      - source: rpp-format.toml\n        target: '$workspace/.rpp.toml'\n      - source: missing.md\n        target: \
             '$workspace/MISSING.md'\n"
        )
    })?;
    let workspace = fixture.workspace().path().to_path_buf();

    // Regression (SPEC-29): a source missing from the cache was skipped in a full run.
    let refused = fixture.init(Some("fake"), Some("Rust++"));
    assert!(refused.is_err_and(|e| e.to_string().contains("'missing.md' not found in local template cache")) == true);
    assert!(workspace.join(".rpp.toml").exists() == false, "nothing is installed");

    fs::write(fixture.config_dir.path().join("missing.md"), "# Present\n")?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert_eq!(tracker.get_metadata(&workspace.join(".rpp.toml")).map(|meta| meta.lang.clone()), Some(vec!["Rust++".to_string()]), "one entry, owned by the language");
    Ok(())
}

// ── AGENTS.md from the full installed state (SPEC-15, SPEC-16, SPEC-36) ──────────

#[test]
fn test_agents_md_is_assembled_from_every_installed_language_and_the_stored_mission() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let agents_md = || fs::read_to_string(workspace.join("AGENTS.md"));

    fixture.init_with(UpdateOptions { mission: Some("Keep it simple."), ..init_options(Some("fake"), Some("Rust++")) })?;
    assert!(agents_md()?.contains("Keep it simple.") == true);
    assert_eq!(crate::config::Config::load_workspace(&workspace)?.mission.as_deref(), Some("Keep it simple."), "a given mission is stored");
    fixture.init_with(UpdateOptions { mission: Some("Other."), dry_run: true, force: true, ..init_options(Some("fake"), None) })?;
    fixture.init_with(UpdateOptions { mission: Some("Keep it simple."), force: true, ..init_options(Some("fake"), None) })?;
    assert_eq!(crate::config::Config::load_workspace(&workspace)?.mission.as_deref(), Some("Keep it simple."), "a dry run stores nothing");
    fs::write(workspace.join(".slopctl/config.yml"), "templates: [broken")?;
    assert!(fixture.init_force(Some("fake"), None).is_err() == true, "an unreadable workspace configuration");
    crate::config::Config { mission: Some("Keep it simple.".to_string()), ..Default::default() }.save_workspace(&workspace)?;

    // Regression (SPEC-16): the second language's fragment never arrived, and its init dropped the first.
    fixture.init(None, Some("CppScript"))?;
    let content = agents_md()?;
    assert!(content.contains("## Rust++ Conventions") == true && content.contains("## CMake Conventions") == true, "{}", content);
    assert!(content.contains("Keep it simple.") == true, "the stored mission is used again");

    // Regression (SPEC-16): a forced agent install wiped the languages section.
    fixture.init_force(Some("bogus"), None)?;
    let content = agents_md()?;
    assert!(content.contains("## Rust++ Conventions") == true && content.contains("## CMake Conventions") == true, "{}", content);
    assert!(content.contains("Keep it simple.") == true);
    Ok(())
}

#[test]
fn test_init_keeps_an_edited_agents_md_and_updates_only_its_sections() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;
    // Regression (SPEC-15): the edit keeps the template marker, which used to mean "not customized".
    let edited = format!("{}\n# My project\n", crate::template_engine::TEMPLATE_MARKER);
    fs::write(workspace.join("AGENTS.md"), &edited)?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.status(false)?;
    assert!(captured.out.take().contains("AGENTS.md: exists (customized)") == true);
    manager.init(&init_options(None, Some("CppScript")))?;

    assert_eq!(fs::read_to_string(workspace.join("AGENTS.md"))?, edited, "the edit removed every section marker, so nothing can be inserted");
    let out = captured.out.take();
    assert!(out.contains("AGENTS.md has local changes; only the sections slopctl wrote are updated") == true, "{out}");
    assert!(out.contains("AGENTS.md: section 'cmake-hint.md' (skipped - the file has no <!-- {languages} --> marker for it)") == true, "{out}");
    assert!(out.contains("AGENTS.md: section 'rpp-hint.md' (skipped - you removed it; --force restores it)") == true, "{out}");
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    let owners = tracker.get_metadata(&workspace.join("AGENTS.md")).map(|meta| meta.lang.clone()).unwrap_or_default();
    assert_eq!(owners, vec!["CppScript".to_string(), "Rust++".to_string()], "the kept file still records the new language");
    Ok(())
}

#[test]
fn test_status_reports_where_agents_md_comes_from() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);

    fs::write(workspace.join("AGENTS.md"), "# Mine\n")?;
    manager.status(false)?;
    assert!(captured.out.take().contains("AGENTS.md: exists (not installed by slopctl)") == true);

    fs::remove_file(workspace.join("AGENTS.md"))?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    manager.status(false)?;
    assert!(captured.out.take().contains("AGENTS.md: exists (from template)") == true, "an assembled AGENTS.md is not customized (SPEC-15)");
    Ok(())
}

#[test]
fn test_assembly_drops_a_crlf_template_marker() -> anyhow::Result<()>
{
    // Regression (SPEC-15): the marker line of a CRLF template survived assembly.
    let fixture = IntegrationFixture::new()?;
    let template = fixture.config_dir.path().join("AGENTS.md");
    fs::write(&template, fs::read_to_string(&template)?.replace('\n', "\r\n"))?;

    fixture.init(Some("fake"), Some("Rust++"))?;

    let content = fs::read_to_string(fixture.workspace().path().join("AGENTS.md"))?;
    assert!(content.contains(crate::template_engine::TEMPLATE_MARKER) == false, "{}", content);
    Ok(())
}

#[test]
fn test_merge_without_lang_covers_every_installed_language() -> anyhow::Result<()>
{
    // Regression (SPEC-36): without --lang, merge left out every language file.
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;
    fs::remove_file(workspace.join(".rpp.toml"))?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.merge(&MergeOptions { lang: None, agent: None, mission: None, ..Default::default() }, true, false, false)?;

    assert!(captured.out.text().contains(".rpp.toml") == true, "{}", captured.out.text());
    Ok(())
}

#[test]
fn test_update_rejects_two_languages_writing_one_target_differently() -> anyhow::Result<()>
{
    // Regression (SPEC-34): the language resolved last silently won.
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(None, Some("CppScript"))?;
    fs::write(fixture.config_dir.path().join("cpp-gitignore"), "build/\n")?;
    fixture.edit_catalog(|catalog| {
        catalog.replace(
            "      - source: cppscript-format.json\n        target: '$workspace/.cppscript-format'\n      - source: shared-gitignore\n",
            "      - source: cppscript-format.json\n        target: '$workspace/.cppscript-format'\n      - source: cpp-gitignore\n"
        )
    })?;

    let full = fixture.manager().update_full(None, None, false, false);
    assert!(
        full.is_err_and(|e| e.to_string().contains("both write to the same file") && e.to_string().contains("(CppScript)") && e.to_string().contains("(Rust++)")) ==
            true
    );
    let partial = fixture.manager().update_partial(&[".gitignore".to_string()], &[], None, None, true, false);
    assert!(partial.is_err_and(|e| e.to_string().contains("both write to the same file")) == true);
    assert_eq!(fs::read_to_string(fixture.workspace().path().join(".gitignore"))?, "target/\n", "nothing is written");

    // A file without owners (an integration file) is named as the workspace's.
    fixture.edit_catalog(|catalog| {
        catalog
            .replace("      - source: cpp-gitignore\n", "      - source: shared-gitignore\n")
            .replace("  updates:\n    files:\n", "  updates:\n    files:\n      - source: cpp-gitignore\n        target: '$workspace/.gitignore'\n")
    })?;
    let integration = fixture.manager().update_full(None, None, false, false);
    assert!(integration.is_err_and(|e| e.to_string().contains("(workspace)")) == true);
    Ok(())
}

#[test]
fn test_remove_previews_exactly_what_it_deletes() -> anyhow::Result<()>
{
    // Regression (SPEC-40): the preview listed a shared file as deleted that the run then kept.
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(None, Some("CppScript"))?;
    let kept = "/.gitignore (kept - still used by CppScript)";
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);

    manager.remove(None, Some("Rust++"), false, true, &mut crate::test_support::ScriptedPrompt::default())?;
    // Paths are compared with forward slashes on every platform.
    let preview = captured.out.take().replace('\\', "/");
    assert!(preview.contains(kept) == true, "{}", preview);
    assert!(preview.lines().any(|line| line.ends_with("/.gitignore") == true) == false, "not listed as deleted: {}", preview);

    manager.remove(None, Some("Rust++"), false, false, &mut crate::test_support::ScriptedPrompt::answering(&[true]))?;
    let run = captured.out.take().replace('\\', "/");
    assert!(run.contains(kept) == true, "the confirmation lists it as kept: {}", run);
    assert!(workspace.join(".gitignore").is_file() == true);
    assert!(workspace.join(".rpp.toml").exists() == false);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_init_reports_a_stale_skill_copy_it_cannot_delete() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(None, Some("Rust++"))?;
    let skill = workspace.join(".agents/skills/rpp-coding-conventions");
    fs::set_permissions(&skill, fs::Permissions::from_mode(0o555))?;

    // Adding a native-only agent moves the copy; the old one cannot be deleted.
    let result = fixture.init(Some("bogus"), None);
    fs::set_permissions(&skill, fs::Permissions::from_mode(0o755))?;

    assert!(result.is_err() == true);
    Ok(())
}

// ── Small P2 fixes (SPEC-09, 33, 35, 42, 43) ─────────────────────────────────

#[test]
fn test_templates_list_shows_each_skill_once_and_marks_installed_ones() -> anyhow::Result<()>
{
    // Regression (SPEC-09): installed language and agent skills were listed again as extras.
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path();
    let mut tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    tracker.record_installation(&workspace.join(".agents/skills/retired/SKILL.md"), "sha".into(), 5, "Rust++".into(), "fake".into(), "skill".into());
    tracker.save()?;
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);

    manager.list_global()?;

    let out = captured.out.text();
    assert_eq!(out.matches("rpp-coding-conventions").count(), 1, "{}", out);
    assert!(out.contains("rpp-coding-conventions (local) (installed)") == true, "{}", out);
    assert!(out.contains("Installed Skills Not in the Catalog:\n  • retired (installed)") == true, "{}", out);
    Ok(())
}

#[test]
fn test_update_file_selects_section_files_with_real_targets() -> anyhow::Result<()>
{
    // SPEC-33: a principles entry with a file target can be refreshed on its own.
    let fixture = IntegrationFixture::new()?;
    fixture.edit_catalog(|catalog| {
        catalog.replace(
            "principles:\n  - source: core-principles.md\n    target: '$instructions'\n",
            "principles:\n  - source: core-principles.md\n    target: '$instructions'\n  - source: core-principles.md\n    target: '$workspace/PRINCIPLES.md'\n"
        )
    })?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let principles = fixture.workspace().path().join("PRINCIPLES.md");
    fs::remove_file(&principles)?;

    fixture.manager().update_partial(&["PRINCIPLES.md".to_string()], &[], None, None, false, false)?;

    assert_eq!(fs::read_to_string(&principles)?, "## Principles\n");
    Ok(())
}

#[test]
fn test_update_reports_untracked_files_apart_from_modified_ones() -> anyhow::Result<()>
{
    // Regression (SPEC-35): an untracked file at a catalog target was reported as a local modification.
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    tracker.remove_entry(&workspace.join(".rpp.toml"));
    tracker.save()?;
    fs::write(workspace.join(".rpp.toml"), "max_width = 80\n")?;
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);

    manager.update_full(None, None, false, false)?;

    let out = captured.out.text();
    assert!(out.contains(".rpp.toml (skipped - exists but not installed by slopctl; 'slopctl diff' shows how it differs, --force replaces it)") == true, "{}", out);
    assert!(out.contains(".rpp.toml (skipped - local modifications preserved") == false, "{}", out);
    Ok(())
}

#[test]
fn test_remove_drops_the_entries_of_files_that_are_already_gone() -> anyhow::Result<()>
{
    // Regression (SPEC-42): entries of missing files stayed behind without owners.
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    fixture.init(None, Some("CppScript"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    fs::remove_file(workspace.join(".rpp.toml"))?;
    fs::remove_file(workspace.join(".gitignore"))?;

    fixture.remove_lang("Rust++")?;

    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert!(tracker.get_metadata(&workspace.join(".rpp.toml")).is_none() == true, "only Rust++ had it");
    let gitignore = tracker.get_metadata(&workspace.join(".gitignore")).map(|meta| meta.lang.clone());
    assert_eq!(gitignore, Some(vec!["CppScript".to_string()]), "CppScript still needs it, so its entry stays");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_remove_lists_a_file_once_in_a_workspace_reached_through_a_symlink() -> anyhow::Result<()>
{
    // Regression (SPEC-43): catalog paths were canonicalized and tracker paths were not.
    let root = tempfile::TempDir::new()?;
    let real = root.path().join("real");
    fs::create_dir_all(&real)?;
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&real, &link)?;
    let fixture = IntegrationFixture::new()?.with_workspace(link);
    fixture.init(Some("bogus"), None)?;
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);

    manager.remove(Some("bogus"), None, false, true, &mut crate::test_support::ScriptedPrompt::default())?;

    let preview = captured.out.text();
    assert_eq!(preview.matches("instructions.md").count(), 1, "{}", preview);
    Ok(())
}

// ── merge: plain copies, stale SHAs and leftover partials (SPEC-37) ──────────

#[test]
fn test_merge_refreshes_unedited_files_without_an_llm() -> anyhow::Result<()>
{
    // Regression (SPEC-37): an unedited copy of an older template went to the LLM.
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    fs::write(fixture.config_dir.path().join("rpp-format.toml"), "max_width = 120\n")?;
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);

    // No provider is configured: a plain refresh does not need one.
    manager.merge(&MergeOptions::default(), false, false, false)?;

    assert_eq!(fs::read_to_string(workspace.join(".rpp.toml"))?, "max_width = 120\n");
    let out = captured.out.text();
    assert!(out.contains("0 new, 1 to refresh, 0 to merge") == true && out.contains("Refreshed ") == true, "{}", out);
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert_eq!(tracker.check_modification(&workspace.join(".rpp.toml"))?, crate::file_tracker::FileStatus::Unmodified, "recorded as a plain copy");
    Ok(())
}

#[test]
fn test_merge_records_the_sha_of_a_file_that_matches_its_template_again() -> anyhow::Result<()>
{
    // Regression (SPEC-37): an unchanged file never had a stale tracker SHA repaired.
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let workspace = fixture.workspace().path().to_path_buf();
    fs::write(workspace.join(".rpp.toml"), "max_width = 100\n")?;
    fs::write(fixture.config_dir.path().join("rpp-format.toml"), "max_width = 100\n")?;
    let status = || -> anyhow::Result<crate::file_tracker::FileStatus> {
        FileTracker::new(&workspace, crate::test_support::fixed_now)?.check_modification(&workspace.join(".rpp.toml"))
    };
    assert_eq!(status()?, crate::file_tracker::FileStatus::Modified);

    fixture.manager().merge(&MergeOptions::default(), true, false, true)?;
    assert_eq!(status()?, crate::file_tracker::FileStatus::Modified, "a dry run records nothing");
    fixture.manager().merge(&MergeOptions::default(), false, false, false)?;
    assert_eq!(status()?, crate::file_tracker::FileStatus::Unmodified);
    Ok(())
}

#[test]
fn test_merge_resumes_or_discards_a_leftover_partial() -> anyhow::Result<()>
{
    let (fixture, mut server) = diverged_merge_fixture()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let session = workspace.join(".fake/commands/init-session.md");
    fs::write(workspace.join("AGENTS.md.partial"), "# Merged before the interruption\n")?;
    fs::write(workspace.join(".fake/commands/init-session.md.partial"), "# Session merged before\n")?;
    let _reply = crate::test_support::mock_ollama_reply(&mut server, "# Merged again\n", "stop");

    // --resume takes each partial as the merge result, without an LLM call.
    fixture.manager().merge(&MergeOptions { partials: crate::PartialHandling::Resume, ..merge_options() }, false, false, false)?;
    assert_eq!(fs::read_to_string(workspace.join("AGENTS.md"))?, "# Merged before the interruption\n");
    assert_eq!(fs::read_to_string(&session)?, "# Session merged before\n");
    assert!(workspace.join("AGENTS.md.partial").exists() == false);

    // --discard-partial merges the file again.
    fs::write(&session, "# Edited again\n")?;
    fs::write(workspace.join(".fake/commands/init-session.md.partial"), "# Stale partial\n")?;
    fixture.manager().merge(&MergeOptions { partials: crate::PartialHandling::Discard, ..merge_options() }, false, false, false)?;
    assert_eq!(fs::read_to_string(&session)?, "# Merged again\n");
    assert!(workspace.join(".fake/commands/init-session.md.partial").exists() == false);
    Ok(())
}

#[test]
fn test_remove_force_still_asks_and_init_force_replaces_untracked_files() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let cwd = fixture.workspace().path().to_path_buf();
    fixture.init(Some("fake"), Some("Rust++"))?;

    // Regression (SPEC-41): --force meant both 'do not ask' and 'delete my changes'.
    let mut declined = crate::test_support::ScriptedPrompt::answering(&[false]);
    fixture.manager().remove(None, Some("Rust++"), true, false, &mut declined)?;
    assert_eq!(declined.questions.len(), 1, "--force still asks");
    assert!(cwd.join(".rpp.toml").exists() == true, "a declined removal deletes nothing");

    // Regression (SPEC-41): init --force refused an untracked file that update --force replaces.
    let mut tracker = FileTracker::new(&cwd, crate::test_support::fixed_now)?;
    tracker.remove_entry(&cwd.join(".rpp.toml"));
    tracker.save()?;
    fs::write(cwd.join(".rpp.toml"), "mine\n")?;
    let refused = fixture.init(Some("bogus"), Some("Rust++"));
    assert!(refused.is_err_and(|e| e.to_string().contains("replace it with --force")) == true, "without --force an untracked file stops init");
    fixture.manager().init(&UpdateOptions { lang: Some("Rust++"), agent: Some("fake"), force: true, ..Default::default() })?;
    assert!(fs::read_to_string(cwd.join(".rpp.toml"))? != "mine\n", "init --force replaces it");
    Ok(())
}

#[test]
fn test_update_creates_agent_directories_and_fails_on_missing_sources() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let cwd = fixture.workspace().path().to_path_buf();
    let templates = fixture.config_dir.path().join("templates.yml");
    let with_directory =
        fs::read_to_string(&templates)?.replace("  fake:\n    prompts:\n", "  fake:\n    directories:\n      - target: '$workspace/.fake/cache'\n    prompts:\n");
    fs::write(&templates, with_directory)?;
    fixture.init(Some("fake"), Some("Rust++"))?;
    let cache = cwd.join(".fake/cache");

    // Regression (SPEC-29): only init created agent directories.
    fs::remove_dir(&cache)?;
    fixture.manager().update_full(None, None, false, true)?;
    assert!(cache.exists() == false, "a dry run creates nothing");
    fixture.manager().update_full(None, None, false, false)?;
    assert!(cache.is_dir() == true);
    fs::remove_dir(&cache)?;
    fs::remove_dir_all(cwd.join(".fake"))?;
    fs::write(cwd.join(".fake"), "in the way\n")?;
    assert!(fixture.manager().update_full(None, None, false, false).is_err() == true, "a file in the way is reported");
    fs::remove_file(cwd.join(".fake"))?;

    // Regression (SPEC-29): a source missing from the cache was dropped silently in a full refresh.
    fs::remove_file(fixture.config_dir.path().join("rpp-format.toml"))?;
    let refreshed = fixture.manager().update_full(None, None, false, false);
    assert!(refreshed.is_err_and(|e| e.to_string().contains("not found in local template cache")) == true);

    // Regression (SPEC-29): only init checked the catalog version.
    fs::write(&templates, fs::read_to_string(&templates)?.replacen("version: 5", "version: 9", 1))?;
    assert!(fixture.manager().update_full(None, None, false, false).is_err_and(|e| e.to_string().contains("Unsupported template version: 9")) == true);
    fs::write(&templates, fs::read_to_string(&templates)?.replacen("version: 9", "version: 1", 1))?;
    assert!(fixture.manager().update_full(None, None, false, false).is_err_and(|e| e.to_string().contains("V1 templates are no longer supported")) == true);
    Ok(())
}

// ── Fenced fragments (MERGE-RETIREMENT-PLAN phase 1) ─────────────────────────

/// The parts the tracker records for the workspace's AGENTS.md
fn recorded_parts(workspace: &Path) -> anyhow::Result<BTreeMap<String, String>>
{
    let tracker = FileTracker::new(workspace, crate::test_support::fixed_now)?;
    Ok(tracker.get_metadata(&workspace.join("AGENTS.md")).ok_or_else(|| anyhow::anyhow!("AGENTS.md must be tracked"))?.parts.clone())
}

#[test]
fn test_init_fences_every_fragment_and_records_its_part() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path();
    fixture.init(Some("bogus"), Some("Rust++"))?;

    let agents_md = fs::read_to_string(workspace.join("AGENTS.md"))?;
    assert!(
        agents_md.contains("<!-- {languages} -->\n\n<!-- {fragment rpp-hint.md} -->\n## Rust++ Conventions\n<!-- {/fragment} -->") == true,
        "the fragment is fenced under its catalog source: {agents_md}"
    );
    let written = crate::parts::parse(&agents_md);
    assert_eq!(written.problems, Vec::new());
    let recorded = recorded_parts(workspace)?;
    assert_eq!(recorded, written.shas(), "the tracker records every part init wrote");
    assert!(recorded.contains_key("rpp-hint.md") == true && recorded.contains_key("git-workflow-summary.md") == true, "{recorded:?}");
    Ok(())
}

#[test]
fn test_layer_fragments_are_keyed_by_their_path_inside_the_layer() -> anyhow::Result<()>
{
    let fixture = LayeredFixture::new()?;
    let cwd = fixture.workspace().path().to_path_buf();
    fixture.enable_layer(&cwd)?;
    fixture.init(Some("fake"), Some("Rust++"))?;

    let keys: Vec<String> = recorded_parts(&cwd)?.into_keys().collect();
    assert!(keys.contains(&"private-hint.md".to_string()) == true && keys.contains(&"rpp-hint.md".to_string()) == true, "{keys:?}");
    assert!(keys.iter().all(|key| Path::new(key).is_absolute() == false), "keys never name a cache path: {keys:?}");
    Ok(())
}

#[test]
fn test_doctor_reports_a_broken_fragment_fence_in_agents_md() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    let agents_md = workspace.join("AGENTS.md");
    fs::write(&agents_md, fs::read_to_string(&agents_md)?.replacen(crate::parts::FRAGMENT_END, "", 1))?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.doctor(false, false, false, false)?;

    let out = captured.out.text();
    assert!(out.contains("Fence: AGENTS.md (a fragment starts inside fragment '") == true, "{out}");
    assert!(out.contains("1 broken fragment fence (no automatic fix available; repair the fence lines by hand)") == true, "{out}");
    assert!(out.contains("doctor --fix") == false, "a broken fence is informational: {out}");
    Ok(())
}

// ── AGENTS.md sync (MERGE-RETIREMENT-PLAN phase 2, SPEC-52) ───────────────────

/// Appends the user's own text to AGENTS.md, so the file is edited but every part is still slopctl's
fn add_notes(workspace: &Path) -> anyhow::Result<()>
{
    let path = workspace.join("AGENTS.md");
    fs::write(&path, format!("{}\nMy notes.\n", fs::read_to_string(&path)?))?;
    Ok(())
}

/// Runs a full update and returns its output
fn update_output(fixture: &IntegrationFixture, force: bool, dry_run: bool) -> anyhow::Result<String>
{
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.update_full(None, None, force, dry_run)?;
    Ok(captured.out.text())
}

/// Adds an integration fragment `github-hint.md` to the fixture catalog
fn add_github_fragment(fixture: &IntegrationFixture) -> anyhow::Result<()>
{
    let d = fixture.config_dir.path();
    let catalog = fs::read_to_string(d.join("templates.yml"))?
        .replace("integration:\n", "integration:\n  github:\n    files:\n      - source: github-hint.md\n        target: '$instructions'\n");
    fs::write(d.join("templates.yml"), catalog)?;
    fs::write(d.join("github-hint.md"), "## GitHub\n")?;
    Ok(())
}

#[test]
fn test_update_brings_new_and_changed_sections_into_an_edited_agents_md() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    add_notes(&workspace)?;
    fs::write(fixture.config_dir.path().join("rpp-hint.md"), "## Rust++ Conventions\n\nNew rule.\n")?;
    add_github_fragment(&fixture)?;

    let preview = update_output(&fixture, false, true)?;
    assert!(preview.contains("AGENTS.md: section 'github-hint.md' would be added") == true, "{preview}");

    let out = update_output(&fixture, false, false)?;
    assert!(out.contains("AGENTS.md: section 'rpp-hint.md' refreshed") == true && out.contains("AGENTS.md: section 'github-hint.md' added") == true, "{out}");
    assert!(out.contains("Refreshed 1 file;") == true, "{out}");
    let content = fs::read_to_string(workspace.join("AGENTS.md"))?;
    assert!(content.contains("New rule.") == true && content.contains("## GitHub") == true && content.ends_with("\nMy notes.\n") == true, "{content}");
    let github = content.find("## GitHub").unwrap_or_default();
    assert!(
        content.find("## Recent Updates").is_some_and(|last| last < github) == true && github < content.len() - "\nMy notes.\n".len(),
        "after the last part of its section: {content}"
    );

    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert_eq!(
        tracker.check_modification(&workspace.join("AGENTS.md"))?,
        crate::file_tracker::FileStatus::Modified,
        "an edited file stays edited, so init never regenerates it"
    );
    assert_eq!(recorded_parts(&workspace)?, crate::parts::parse(&content).shas());
    assert!(update_output(&fixture, false, false)?.contains("Workspace is up to date") == true, "a second run has nothing to do");
    Ok(())
}

#[test]
fn test_update_keeps_an_edited_section_until_forced() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    let path = workspace.join("AGENTS.md");
    fs::write(&path, fs::read_to_string(&path)?.replace("## Rust++ Conventions\n", "## Rust++ Conventions\n\nMy rule.\n"))?;
    fs::write(fixture.config_dir.path().join("rpp-hint.md"), "## Rust++ Conventions\n\nNew rule.\n")?;

    let out = update_output(&fixture, false, false)?;
    assert!(
        out.contains("AGENTS.md: section 'rpp-hint.md' (skipped - you edited it; 'slopctl diff' shows the template, --force replaces or removes it)") == true,
        "{out}"
    );
    assert!(fs::read_to_string(&path)?.contains("My rule.") == true);

    let forced = update_output(&fixture, true, false)?;
    assert!(forced.contains("AGENTS.md: section 'rpp-hint.md' refreshed") == true, "{forced}");
    let content = fs::read_to_string(&path)?;
    assert!(content.contains("New rule.") == true && content.contains("My rule.") == false, "{content}");
    Ok(())
}

#[test]
fn test_update_registers_the_sections_of_an_agents_md_written_before_fences() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    // What a v26 install looks like: the same text without fence lines, and no recorded parts.
    let path = workspace.join("AGENTS.md");
    let unfenced: String = fs::read_to_string(&path)?
        .lines()
        .filter(|line| line.contains("{fragment ") == false && line.contains("{/fragment}") == false)
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(&path, format!("{unfenced}\nMy notes.\n"))?;
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    tracker.set_parts(&path, BTreeMap::new());
    tracker.save()?;

    let out = update_output(&fixture, false, false)?;
    assert!(out.contains("AGENTS.md: section 'rpp-hint.md' now tracked") == true, "{out}");
    let content = fs::read_to_string(&path)?;
    let found = crate::parts::parse(&content);
    assert!(found.problems.is_empty() == true && found.parts.len() == recorded_parts(&workspace)?.len() && found.parts.len() >= 4, "{content}");
    assert!(content.ends_with("\nMy notes.\n") == true);
    Ok(())
}

#[test]
fn test_update_regenerates_an_unedited_agents_md_and_recreates_a_deleted_one() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    let path = workspace.join("AGENTS.md");
    fixture.init(Some("bogus"), Some("Rust++"))?;
    fs::write(fixture.config_dir.path().join("rpp-hint.md"), "## Rust++ Conventions\n\nNew rule.\n")?;

    assert!(update_output(&fixture, false, true)?.contains("AGENTS.md (would be regenerated)") == true);
    update_output(&fixture, false, false)?;
    assert!(fs::read_to_string(&path)?.contains("New rule.") == true);
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert_eq!(tracker.check_modification(&path)?, crate::file_tracker::FileStatus::Unmodified, "a regenerated file is recorded as written");

    fs::remove_file(&path)?;
    assert!(update_output(&fixture, false, true)?.contains("AGENTS.md (would be created)") == true);
    update_output(&fixture, false, false)?;
    assert!(fs::read_to_string(&path)?.contains("New rule.") == true, "update restores a deleted AGENTS.md");
    Ok(())
}

#[test]
fn test_update_keeps_the_stored_mission_instead_of_the_catalog_mission() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init_with(UpdateOptions { mission: Some("Keep it simple."), ..init_options(Some("bogus"), None) })?;
    add_notes(&workspace)?;

    let out = update_output(&fixture, false, false)?;
    assert!(out.contains("Workspace is up to date") == true && out.contains("mission") == false, "{out}");
    let keys: Vec<String> = recorded_parts(&workspace)?.into_keys().collect();
    assert!(keys.contains(&"mission".to_string()) == true && keys.contains(&"mission-statement.md".to_string()) == false, "{keys:?}");
    Ok(())
}

#[test]
fn test_update_forgets_the_record_of_a_section_gone_from_file_and_catalog() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), None)?;
    add_notes(&workspace)?;
    let path = workspace.join("AGENTS.md");
    let before = fs::read_to_string(&path)?;
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    tracker.set_parts(&path, recorded_parts(&workspace)?.into_iter().chain([("gone.md".to_string(), "sha".to_string())]).collect());
    tracker.save()?;

    update_output(&fixture, false, true)?;
    assert!(recorded_parts(&workspace)?.contains_key("gone.md") == true, "a dry run records nothing");
    assert!(update_output(&fixture, false, false)?.contains("Workspace is up to date") == true);
    assert!(recorded_parts(&workspace)?.contains_key("gone.md") == false);
    assert_eq!(fs::read_to_string(&path)?, before, "only the record changes");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_update_saves_the_tracker_when_agents_md_cannot_be_written() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    add_notes(&workspace)?;
    fs::write(fixture.config_dir.path().join("rpp-hint.md"), "## Rust++ Conventions\n\nNew rule.\n")?;
    let path = workspace.join("AGENTS.md");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444))?;
    let result = update_output(&fixture, false, false);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    assert!(result.is_err() == true, "a read-only AGENTS.md cannot be synced");
    assert!(fs::read_to_string(&path)?.contains("New rule.") == false);
    Ok(())
}

#[test]
fn test_init_adds_the_new_language_sections_to_an_edited_agents_md() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    add_notes(&workspace)?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.init(&UpdateOptions { dry_run: true, ..init_options(None, Some("CppScript")) })?;
    let preview = captured.out.take();
    assert!(preview.contains("AGENTS.md: section 'cmake-hint.md' would be added") == true, "{preview}");

    manager.init(&init_options(None, Some("CppScript")))?;
    let out = captured.out.take();
    assert!(out.contains("AGENTS.md: section 'cmake-hint.md' added") == true, "{out}");
    let content = fs::read_to_string(workspace.join("AGENTS.md"))?;
    assert!(
        content.contains("## CMake Conventions") == true && content.contains("## Rust++ Conventions") == true && content.ends_with("\nMy notes.\n") == true,
        "{content}"
    );
    Ok(())
}

#[test]
fn test_init_keeps_an_agents_md_slopctl_did_not_install() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fs::write(workspace.join("AGENTS.md"), "# Mine\n")?;

    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.init(&UpdateOptions { dry_run: true, ..init_options(Some("bogus"), None) })?;
    assert!(captured.out.take().contains("AGENTS.md (skipped - not installed by slopctl)") == true);
    manager.init(&init_options(Some("bogus"), None))?;
    let out = captured.out.take();
    assert!(out.contains("AGENTS.md was not installed by slopctl, or cannot be read, and is kept") == true, "{out}");
    assert!(out.contains("Skipping AGENTS.md (not installed by slopctl)") == true, "{out}");
    assert_eq!(fs::read_to_string(workspace.join("AGENTS.md"))?, "# Mine\n");
    Ok(())
}

#[test]
fn test_update_fails_when_a_directory_is_where_agents_md_belongs() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), None)?;
    fs::remove_file(workspace.join("AGENTS.md"))?;
    fs::create_dir(workspace.join("AGENTS.md"))?;
    let result = update_output(&fixture, false, false);
    assert!(result.is_err_and(|error| error.to_string().contains("exists as a directory")) == true);
    Ok(())
}

/// Runs `remove --lang` without `--force`, answering its question with yes, and returns its output
fn remove_lang_output(fixture: &IntegrationFixture, lang: &str, force: bool, dry_run: bool) -> anyhow::Result<String>
{
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.remove(None, Some(lang), force, dry_run, &mut crate::utils::AssumeYes)?;
    Ok(captured.out.text())
}

#[test]
fn test_remove_lang_takes_its_sections_out_of_an_edited_agents_md() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    fixture.init(None, Some("CppScript"))?;
    add_notes(&workspace)?;

    let preview = remove_lang_output(&fixture, "CppScript", false, true)?;
    assert!(preview.contains("AGENTS.md: section 'cmake-hint.md' would be removed") == true, "{preview}");
    assert!(fs::read_to_string(workspace.join("AGENTS.md"))?.contains("## CMake Conventions") == true, "a dry run writes nothing");

    let out = remove_lang_output(&fixture, "CppScript", false, false)?;
    assert!(out.contains("AGENTS.md: section 'cmake-hint.md' would be removed") == true, "listed before the confirmation: {out}");
    assert!(out.contains("AGENTS.md: section 'cmake-hint.md' removed") == true, "{out}");
    let content = fs::read_to_string(workspace.join("AGENTS.md"))?;
    assert!(content.contains("## CMake Conventions") == false && content.contains("## Rust++ Conventions") == true, "{content}");
    assert!(content.ends_with("\nMy notes.\n") == true && recorded_parts(&workspace)?.contains_key("cmake-hint.md") == false);
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert_eq!(tracker.check_modification(&workspace.join("AGENTS.md"))?, crate::file_tracker::FileStatus::Modified);
    Ok(())
}

#[test]
fn test_remove_lang_keeps_an_unedited_agents_md_unedited() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;

    remove_lang_output(&fixture, "Rust++", false, false)?;
    let path = workspace.join("AGENTS.md");
    assert!(fs::read_to_string(&path)?.contains("## Rust++ Conventions") == false);
    let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    assert_eq!(tracker.check_modification(&path)?, crate::file_tracker::FileStatus::Unmodified, "init may still regenerate it");
    Ok(())
}

#[test]
fn test_remove_lang_keeps_an_edited_section_unless_forced() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    fixture.init(None, Some("CppScript"))?;
    let path = workspace.join("AGENTS.md");
    fs::write(&path, fs::read_to_string(&path)?.replace("## CMake Conventions\n", "## CMake Conventions\n\nMy rule.\n"))?;

    let out = remove_lang_output(&fixture, "CppScript", false, false)?;
    assert!(
        out.contains("AGENTS.md: section 'cmake-hint.md' (skipped - you edited it; 'slopctl diff' shows the template, --force replaces or removes it)") == true,
        "{out}"
    );
    assert!(fs::read_to_string(&path)?.contains("My rule.") == true);

    // The language is released already; a forced update removes the part the catalog no longer provides for it.
    let forced = update_output(&fixture, true, false)?;
    assert!(forced.contains("AGENTS.md: section 'cmake-hint.md' removed") == true, "{forced}");
    assert!(fs::read_to_string(&path)?.contains("My rule.") == false);
    Ok(())
}

#[test]
fn test_remove_lang_leaves_a_missing_or_foreign_agents_md_alone() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    fixture.init(None, Some("CppScript"))?;
    let path = workspace.join("AGENTS.md");

    fs::remove_file(&path)?;
    assert!(remove_lang_output(&fixture, "CppScript", false, false)?.contains("AGENTS.md") == false);

    fs::write(&path, "# Mine\n")?;
    let mut tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
    tracker.remove_entry(&path);
    tracker.save()?;
    assert!(remove_lang_output(&fixture, "Rust++", false, false)?.contains("AGENTS.md:") == false);
    assert_eq!(fs::read_to_string(&path)?, "# Mine\n");
    Ok(())
}

// ── Changelog header sync (MERGE-RETIREMENT-PLAN phase 3, SPEC-52) ────────────

#[test]
fn test_update_refreshes_the_changelog_header_and_never_the_log() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), None)?;
    let updates = workspace.join("UPDATES.md");
    let template = fixture.config_dir.path().join("UPDATES.md");
    let logged = format!("{}\n### 2026-02-02 (v1.2.3, user change)\n\n- user-authored entry\n", fs::read_to_string(&updates)?);
    fs::write(&updates, &logged)?;

    // The first update records the header, which still matches; only the tracker changes.
    assert_eq!(update_output(&fixture, false, true)?, "✓ Workspace is up to date (5 files checked)\n");
    let recorded = || -> anyhow::Result<bool> {
        let tracker = FileTracker::new(&workspace, crate::test_support::fixed_now)?;
        Ok(tracker.get_metadata(&updates).is_some_and(|metadata| metadata.parts.contains_key("head")))
    };
    assert!(recorded()? == false, "a dry run records nothing");
    update_output(&fixture, false, false)?;
    assert!(recorded()? == true);

    fs::write(&template, fs::read_to_string(&template)?.replace("# Recent Updates & Decisions", "# Decisions"))?;
    assert!(update_output(&fixture, false, true)?.contains("UPDATES.md: part above the changelog marker would be refreshed") == true);
    let out = update_output(&fixture, false, false)?;
    assert!(out.contains("UPDATES.md: part above the changelog marker refreshed") == true && out.contains("Refreshed 1 file;") == true, "{out}");
    assert_eq!(fs::read_to_string(&updates)?, logged.replace("# Recent Updates & Decisions", "# Decisions"));

    fs::write(&updates, fs::read_to_string(&updates)?.replace("# Decisions", "# Our decisions"))?;
    fs::write(&template, fs::read_to_string(&template)?.replace("# Decisions", "# Log"))?;
    let kept = update_output(&fixture, false, false)?;
    assert!(
        kept.contains(
            "UPDATES.md (skipped - the part above the changelog marker differs from the template; 'slopctl diff' shows how, --force replaces it and keeps the log)"
        ) == true,
        "{kept}"
    );
    update_output(&fixture, true, false)?;
    assert_eq!(fs::read_to_string(&updates)?, logged.replace("# Recent Updates & Decisions", "# Log"), "--force replaces only the header");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_update_saves_the_tracker_when_a_changelog_header_cannot_be_written() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), None)?;
    let updates = workspace.join("UPDATES.md");
    let template = fixture.config_dir.path().join("UPDATES.md");
    fs::write(&template, fs::read_to_string(&template)?.replace("# Recent Updates & Decisions", "# Decisions"))?;
    fs::set_permissions(&updates, fs::Permissions::from_mode(0o444))?;
    let result = update_output(&fixture, false, false);
    let partial = fixture.manager().update_partial(&["UPDATES.md".to_string()], &[], None, None, false, false);
    fs::set_permissions(&updates, fs::Permissions::from_mode(0o644))?;
    assert!(result.is_err() == true && partial.is_err() == true, "a read-only changelog file cannot get its header");
    Ok(())
}

#[test]
fn test_update_file_previews_a_changelog_header_refresh() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    fixture.init(Some("bogus"), None)?;
    let template = fixture.config_dir.path().join("UPDATES.md");
    fs::write(&template, fs::read_to_string(&template)?.replace("# Recent Updates & Decisions", "# Decisions"))?;
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.update_partial(&["UPDATES.md".to_string()], &[], None, None, false, true)?;
    assert!(captured.out.text().contains("UPDATES.md: part above the changelog marker would be refreshed") == true);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_update_never_writes_a_changelog_header_through_a_symbolic_link() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), None)?;
    let updates = workspace.join("UPDATES.md");
    fs::rename(&updates, workspace.join("LOG.md"))?;
    std::os::unix::fs::symlink("LOG.md", &updates)?;
    let template = fixture.config_dir.path().join("UPDATES.md");
    fs::write(&template, fs::read_to_string(&template)?.replace("# Recent Updates & Decisions", "# Decisions"))?;

    fixture.manager().update_partial(&["UPDATES.md".to_string()], &[], None, None, true, false)?;
    update_output(&fixture, true, false)?;
    assert!(fs::read_to_string(workspace.join("LOG.md"))?.starts_with("# Recent Updates & Decisions") == true, "the linked file keeps its header (SPEC-49)");
    assert!(crate::utils::is_symlink(&updates) == true);
    Ok(())
}

// ── slopctl diff (MERGE-RETIREMENT-PLAN phase 4) ─────────────────────────────

/// Runs `slopctl diff` and returns its output
fn diff_output(fixture: &IntegrationFixture, paths: &[&str], name_only: bool) -> anyhow::Result<String>
{
    let mut manager = fixture.manager();
    let captured = crate::test_support::capture(&mut manager);
    manager.diff(&paths.iter().map(|path| path.to_string()).collect::<Vec<_>>(), name_only)?;
    Ok(captured.out.text())
}

#[test]
fn test_diff_shows_what_update_force_would_change() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    assert_eq!(diff_output(&fixture, &[], false)?, "✓ No differences: the workspace matches the templates\n");

    let agents_md = workspace.join("AGENTS.md");
    fs::write(&agents_md, fs::read_to_string(&agents_md)?.replace("## Rust++ Conventions\n", "## Rust++ Conventions\n\nMy rule.\n"))?;
    fs::write(workspace.join(".rpp.toml"), "max_width = 100\n")?;
    let updates = workspace.join("UPDATES.md");
    fs::write(&updates, format!("{}- my entry\n", fs::read_to_string(&updates)?))?;
    let template = fixture.config_dir.path().join("UPDATES.md");
    fs::write(&template, fs::read_to_string(&template)?.replace("# Recent Updates & Decisions", "# Decisions"))?;
    add_github_fragment(&fixture)?;

    assert_eq!(
        diff_output(&fixture, &[], true)?,
        "AGENTS.md (section 'rpp-hint.md')\nAGENTS.md (section 'github-hint.md')\n.rpp.toml\nUPDATES.md (above the changelog marker)\n"
    );
    let out = diff_output(&fixture, &[], false)?;
    assert!(out.contains("--- a/AGENTS.md (section 'rpp-hint.md')\n+++ b/AGENTS.md (section 'rpp-hint.md')\n") == true, "{out}");
    assert!(out.contains("-My rule.\n") == true && out.contains("+## GitHub\n") == true, "{out}");
    assert!(out.contains("-max_width = 100\n+max_width = 167\n") == true, "{out}");
    assert!(out.contains("-# Recent Updates & Decisions\n+# Decisions\n") == true && out.contains("my entry") == false, "the log is never shown: {out}");
    assert!(out.contains('\u{1b}') == false, "plain text, ready to pipe");

    assert_eq!(diff_output(&fixture, &[".rpp.toml"], true)?, ".rpp.toml\n");
    assert_eq!(diff_output(&fixture, &["AGENTS.md"], true)?, "AGENTS.md (section 'rpp-hint.md')\nAGENTS.md (section 'github-hint.md')\n");
    let unknown = fixture.manager().diff(&["nope.md".to_string(), ".rpp.toml".to_string()], false);
    assert!(unknown.is_err_and(|e| e.to_string().contains("No template provides 'nope.md'")) == true);
    Ok(())
}

#[test]
fn test_diff_shows_a_whole_agents_md_that_update_would_write() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    fs::write(fixture.config_dir.path().join("rpp-hint.md"), "## Rust++ Conventions\n\nNew rule.\n")?;
    let out = diff_output(&fixture, &["AGENTS.md"], false)?;
    assert!(out.starts_with("--- a/AGENTS.md\n+++ b/AGENTS.md\n") == true && out.contains("+New rule.\n") == true, "an unedited file is diffed whole: {out}");

    fs::remove_file(workspace.join("AGENTS.md"))?;
    let missing = diff_output(&fixture, &["AGENTS.md"], false)?;
    assert!(
        missing.contains("+# Project\n") == true && missing.lines().filter(|line| line.starts_with('-') && line.starts_with("---") == false).count() == 0,
        "{missing}"
    );
    Ok(())
}

#[test]
fn test_diff_reports_unreadable_state_and_catalog_conflicts() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    assert!(fixture.manager().diff(&[], false).is_ok() == true, "an empty workspace has nothing to show");
    fixture.init(Some("bogus"), Some("Rust++"))?;
    fixture.init(None, Some("CppScript"))?;

    fs::remove_file(workspace.join(".rpp.toml"))?;
    fs::create_dir(workspace.join(".rpp.toml"))?;
    assert!(fixture.manager().diff(&[], false).is_err() == true, "a directory where a file belongs cannot be read");
    fs::remove_dir(workspace.join(".rpp.toml"))?;

    fs::write(fixture.config_dir.path().join("cpp-gitignore"), "build/\n")?;
    fixture.edit_catalog(|catalog| {
        catalog.replacen(
            "      - source: shared-gitignore\n        target: '$workspace/.gitignore'\n\n",
            "      - source: cpp-gitignore\n        target: '$workspace/.gitignore'\n\n", 1
        )
    })?;
    let conflict = fixture.manager().diff(&[], false);
    assert!(conflict.is_err_and(|e| e.to_string().contains("duplicate target")) == true);

    crate::test_support::break_tracker(&workspace);
    assert!(fixture.manager().diff(&[], false).is_err() == true, "an unreadable tracker");
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_diff_leaves_out_symbolic_links() -> anyhow::Result<()>
{
    let fixture = IntegrationFixture::new()?;
    let workspace = fixture.workspace().path().to_path_buf();
    fixture.init(Some("bogus"), Some("Rust++"))?;
    fs::write(workspace.join("mine.toml"), "max_width = 100\n")?;
    fs::remove_file(workspace.join(".rpp.toml"))?;
    std::os::unix::fs::symlink("mine.toml", workspace.join(".rpp.toml"))?;
    assert_eq!(diff_output(&fixture, &[], true)?, "✓ No differences: the workspace matches the templates\n", "nothing writes through a link (SPEC-49)");
    Ok(())
}
