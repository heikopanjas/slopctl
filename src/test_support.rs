//! Shared test helpers: fixtures, test doubles, and guards for process-global state (cwd)

/// Serializes tests that call `std::env::set_current_dir` (process-global state).
/// Shared across all test modules in the crate.
pub(crate) static CWD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One-time-cached "known good" cwd for test isolation.
///
/// Initialised by `cwd_test_guard()` on its first invocation. Used as the
/// recovery target whenever a previous test panicked while inside a tempdir
/// that has since been removed (which would otherwise make `current_dir()`
/// fail with ENOENT and cascade across the suite).
static ORIGINAL_CWD: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// RAII guard that holds `CWD_LOCK` and restores cwd on drop
pub(crate) struct CwdTestGuard
{
    _lock: std::sync::MutexGuard<'static, ()>
}

impl Drop for CwdTestGuard
{
    fn drop(&mut self)
    {
        if let Some(orig) = ORIGINAL_CWD.get()
        {
            let _ = std::env::set_current_dir(orig);
        }
    }
}

/// Test helper: locks `CWD_LOCK`, restores cwd to a known-good directory, and
/// returns a guard that re-restores cwd on drop.
///
/// Use at the top of any test that calls `std::env::set_current_dir`. The
/// helper recovers transparently if a previous test panicked inside a tempdir
/// that has been cleaned up (cwd points at a deleted inode), by resetting cwd
/// to the cached startup directory before the new test runs.
pub(crate) fn cwd_test_guard() -> CwdTestGuard
{
    let lock = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let orig = ORIGINAL_CWD.get_or_init(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))));
    let _ = std::env::set_current_dir(orig);
    CwdTestGuard { _lock: lock }
}

/// Prompt test double: answers from a script and records every question (stub and spy)
///
/// A question beyond the scripted answers is an error, so a test that does not expect
/// a confirmation fails when one is asked.
#[derive(Default)]
pub(crate) struct ScriptedPrompt
{
    answers:       std::collections::VecDeque<bool>,
    pub questions: Vec<String>
}

impl ScriptedPrompt
{
    /// A prompt that answers the given questions in order
    pub fn answering(answers: &[bool]) -> Self
    {
        Self { answers: answers.iter().copied().collect(), questions: Vec::new() }
    }
}

impl crate::utils::Prompt for ScriptedPrompt
{
    fn confirm(&mut self, question: &str) -> crate::Result<bool>
    {
        self.questions.push(question.to_string());
        self.answers.pop_front().ok_or_else(|| anyhow::anyhow!("unexpected confirmation prompt: {}", question))
    }
}

/// GitHub client that never reaches a real host: a closed local port and no waits
///
/// Tests that do not mock the network use this, so an accidental download fails at once
/// instead of contacting GitHub.
pub(crate) fn offline_github() -> crate::github::GitHub
{
    let closed = "http://127.0.0.1:1".to_string();
    crate::github::GitHub { api_base: closed.clone(), raw_base: closed.clone(), site_base: closed, ..quiet_github() }
}

/// GitHub client whose API and raw-content requests go to a local mock server, without waits
pub(crate) fn mock_github(server: &mockito::Server) -> crate::github::GitHub
{
    crate::github::GitHub { api_base: server.url(), raw_base: server.url(), site_base: server.url(), ..quiet_github() }
}

/// GitHub client with a fixed clock, no waits and its own throttle; the base for the test clients
fn quiet_github() -> crate::github::GitHub
{
    crate::github::GitHub { sleep: |_| {}, now: fixed_instant, ..crate::github::GitHub::default() }
}

/// A fixed point in time, the same for the whole test run
pub(crate) fn fixed_instant() -> std::time::Instant
{
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *START.get_or_init(std::time::Instant::now)
}

/// Timestamp the test clock reports as the current time
pub(crate) const FIXED_NOW: &str = "2026-01-02T03:04:05+00:00";

/// Test clock for tracker entries and catalog manifests: always [`FIXED_NOW`]
pub(crate) fn fixed_now() -> String
{
    FIXED_NOW.to_string()
}

/// In-memory output stream that several writers share; clones see the same bytes
#[derive(Clone, Default)]
pub(crate) struct SharedBuffer(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl SharedBuffer
{
    /// Everything written so far, with ANSI color codes removed
    pub fn text(&self) -> String
    {
        strip_ansi(&String::from_utf8_lossy(&self.0.borrow()))
    }

    /// Everything written so far, color codes included
    pub fn raw(&self) -> String
    {
        String::from_utf8_lossy(&self.0.borrow()).into_owned()
    }

    /// Everything written so far without color codes, emptying the buffer
    pub fn take(&self) -> String
    {
        strip_ansi(&String::from_utf8_lossy(&self.0.take()))
    }
}

impl std::io::Write for SharedBuffer
{
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize>
    {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()>
    {
        Ok(())
    }
}

/// The two streams behind a capturing [`crate::ui::Ui`]
pub(crate) struct Captured
{
    pub out: SharedBuffer,
    pub err: SharedBuffer
}

/// A sink that records its output, and the buffers to read it back from
pub(crate) fn capturing_ui() -> (crate::ui::Ui, Captured)
{
    let captured = Captured { out: SharedBuffer::default(), err: SharedBuffer::default() };
    (crate::ui::Ui::new(Box::new(captured.out.clone()), Box::new(captured.err.clone())), captured)
}

/// Swaps a capturing sink into `manager` and returns its buffers
pub(crate) fn capture(manager: &mut crate::TemplateManager) -> Captured
{
    let (ui, captured) = capturing_ui();
    manager.ui = ui;
    captured
}

/// A sink that discards everything, so tests keep the terminal clean (libtest only captures the print macros)
pub(crate) fn silent_ui() -> crate::ui::Ui
{
    crate::ui::Ui::new(Box::new(std::io::sink()), Box::new(std::io::sink()))
}

/// Removes ANSI escape sequences (`ESC [ ... <letter>`) from `text`
pub(crate) fn strip_ansi(text: &str) -> String
{
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next()
    {
        if c == '\x1b'
        {
            chars.by_ref().find(|c| c.is_ascii_alphabetic() == true);
        }
        else
        {
            plain.push(c);
        }
    }
    plain
}

/// Template manager on `config_dir` for `workspace`: no global configuration, offline GitHub access,
/// a temporary home directory and a silent sink, so tests never touch the developer's real files
pub(crate) fn manager_in(config_dir: impl Into<std::path::PathBuf>, workspace: impl Into<std::path::PathBuf>) -> crate::TemplateManager
{
    crate::TemplateManager {
        config_dir: config_dir.into(),
        global_dir: None,
        github:     offline_github(),
        workspace:  workspace.into(),
        ui:         silent_ui(),
        env:        |_| None,
        now:        fixed_now
    }
}

/// Template manager on `config_dir` whose workspace is `<config_dir>/workspace` (see [`manager_in`])
///
/// For tests that do not care about the workspace; it never reads the process working directory.
pub(crate) fn manager(config_dir: impl Into<std::path::PathBuf>) -> crate::TemplateManager
{
    let config_dir = config_dir.into();
    let workspace = config_dir.join("workspace");
    manager_in(config_dir, workspace)
}

/// Builds a `.tar.gz` archive holding `files` (path inside the archive, content)
pub(crate) fn tarball(files: &[(&str, &[u8])]) -> Vec<u8>
{
    use flate2::{Compression, write::GzEncoder};

    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    for (path, content) in files
    {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        builder.append_data(&mut header, path, *content).expect("append file to tarball");
    }
    builder.finish().expect("finish tarball");
    builder.into_inner().expect("unwrap gzip encoder").finish().expect("finish gzip")
}

/// Builds a GitHub-style tarball containing a file at `repo_relative_path`
pub(crate) fn github_tarball_at(repo_relative_path: &str, content: &[u8]) -> Vec<u8>
{
    tarball(&[(&format!("owner-repo-deadbeef/{}", repo_relative_path), content)])
}

/// Builds a GitHub-style tarball with a skill directory at the repository root
pub(crate) fn github_tarball_with_skill(skill_name: &str, skill_content: &[u8]) -> Vec<u8>
{
    github_tarball_at(&format!("{}/SKILL.md", skill_name), skill_content)
}

/// Writes a model catalog to `config_dir` whose only provider, Ollama, talks to `server`
///
/// Ollama needs no API key, so tests can run a full LLM round trip against the mock server.
pub(crate) fn write_ollama_model_defaults(config_dir: &std::path::Path, server: &mockito::Server) -> anyhow::Result<()>
{
    let catalog = format!(
        "version: 1\nproviders:\n  - name: ollama\n    endpoint: {url}/api/chat\n    models_endpoint: {url}/api/tags\n    default_model: test-ollama-model\n    api: \
         ollama\n    max_tokens: 1024\n",
        url = server.url()
    );
    std::fs::write(config_dir.join(crate::model_defaults::MODEL_DEFAULTS_FILE), catalog)?;
    Ok(())
}

/// Mocks one Ollama chat reply, streamed as JSON lines like the real API
///
/// `done_reason` is `stop` for a complete answer and `length` for one cut off at the token limit.
pub(crate) fn mock_ollama_reply(server: &mut mockito::Server, content: &str, done_reason: &str) -> mockito::Mock
{
    let chunk = serde_json::json!({ "message": { "content": content }, "done": false });
    let done = serde_json::json!({ "done": true, "prompt_eval_count": 50, "eval_count": 20, "done_reason": done_reason });
    server.mock("POST", "/api/chat").with_body(format!("{}\n{}\n", chunk, done)).create()
}

/// Single-owner shorthand for `FileTracker::record`, used to set up tracker state
pub(crate) trait RecordInstallation
{
    fn record_installation(&mut self, file_path: &std::path::Path, original_sha: String, template_version: u32, lang: String, agent: String, category: String);
}

impl RecordInstallation for crate::file_tracker::FileTracker
{
    fn record_installation(&mut self, file_path: &std::path::Path, original_sha: String, template_version: u32, lang: String, agent: String, category: String)
    {
        let provenance = crate::file_tracker::Provenance { lang: vec![lang], agent: vec![agent], category, origin: None };
        self.record(file_path, original_sha, None, template_version, &provenance);
    }
}

/// Makes a workspace's tracker unreadable by putting a directory where `tracker.yml` belongs
///
/// A tracker the test's setup already wrote is replaced.
pub(crate) fn break_tracker(workspace: &std::path::Path)
{
    let tracker = workspace.join(crate::file_tracker::SLOPCTL_DIR).join("tracker.yml");
    let _ = std::fs::remove_file(&tracker);
    std::fs::create_dir_all(&tracker).expect("create the tracker blocker");
}

/// Writes a minimal valid catalog to `config_dir`: language `Rust++`, agent `bogus`, and an AGENTS.md template
pub(crate) fn write_minimal_catalog(config_dir: &std::path::Path)
{
    std::fs::create_dir_all(config_dir).expect("create the config dir");
    std::fs::write(
        config_dir.join("templates.yml"),
        "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n  bogus: {}\nlanguages:\n  Rust++:\n    files: []\n"
    )
    .expect("write templates.yml");
    std::fs::write(config_dir.join("AGENTS.md"), "# Project\n").expect("write AGENTS.md");
    std::fs::write(
        config_dir.join(crate::agent_defaults::AGENT_DEFAULTS_FILE),
        "version: 2\nagents:\n  - name: bogus\n    markers: [.bogus]\n    prompt_dir: '$workspace/.bogus/prompts'\n    skill_dir: '$workspace/.bogus/skills'\n    \
         reads_cross_client_skills: true\n"
    )
    .expect("write agent-defaults.yml");
}

/// Writes a catalog with one top-level skill `skills/<skill_source_name>` and the given agents, for skill routing tests
/// Build a minimal config_dir whose top-level `skills:` section contains one skill.
/// The agents list must include every agent name used in `--agent` for the test.
pub(crate) fn setup_toplevel_skill_routing_config(config_dir: &std::path::Path, skill_source_name: &str, agents: &[&str]) -> anyhow::Result<()>
{
    use std::fs;
    let agents_yaml = agents.iter().map(|a| format!("  {}: {{}}", a)).collect::<Vec<_>>().join("\n");
    let yaml = format!(
        "version: 5\nmain:\n  source: AGENTS.md\n  target: '$workspace/AGENTS.md'\nagents:\n{}\nlanguages: {{}}\nskills:\n  - source: 'skills/{}'\nintegration: \
         {{}}\n",
        agents_yaml, skill_source_name
    );
    fs::write(config_dir.join("templates.yml"), yaml)?;
    fs::write(config_dir.join("AGENTS.md"), "<!-- SLOPCTL-TEMPLATE -->\n# Project\n")?;
    let skill_dir = config_dir.join("skills").join(skill_source_name);
    fs::create_dir_all(&skill_dir)?;
    fs::write(skill_dir.join("SKILL.md"), "# Skill")?;
    Ok(())
}

/// Writes `agent-defaults.yml` with `(name, reads_cross_client_skills, skill_dir override)` agents
pub(crate) fn write_synthetic_agent_defaults(config_dir: &std::path::Path, agents: &[(&str, bool, Option<&str>)]) -> anyhow::Result<()>
{
    let entries = agents
        .iter()
        .map(|(name, reads_cross_client_skills, skill_dir_override)| {
            let skill = skill_dir_override.map(|d| format!("'{d}'")).unwrap_or_else(|| format!("'$workspace/.{name}/skills'"));
            format!(
                "  - name: {name}\n    markers:\n      - .{name}\n    prompt_dir: '$workspace/.{name}/prompts'\n    skill_dir: {skill}\n    \
                 reads_cross_client_skills: {reads_cross_client_skills}\n"
            )
        })
        .collect::<Vec<_>>()
        .join("");
    std::fs::write(config_dir.join(crate::agent_defaults::AGENT_DEFAULTS_FILE), format!("version: 2\nagents:\n{entries}"))?;
    Ok(())
}

/// Creates a repository with one commit on branch `main` and returns its `file://` URL
pub(crate) fn make_repo(dir: &std::path::Path, files: &[(&str, &str)]) -> String
{
    for (path, content) in files
    {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    }
    for args in [vec!["init", "--quiet", "--initial-branch", "main"], vec!["add", "."], vec![
        "-c", "user.name=slopctl", "-c", "user.email=slopctl@example.invalid", "commit", "--quiet", "-m", "init",
    ]]
    {
        let status = std::process::Command::new("git").current_dir(dir).args(args).status().unwrap();
        assert!(status.success() == true);
    }
    // file URLs need forward slashes and a leading `/` before a Windows drive letter
    let path = dir.to_string_lossy().replace('\\', "/");
    if path.starts_with('/') == true
    {
        format!("file://{}", path)
    }
    else
    {
        format!("file:///{}", path)
    }
}
