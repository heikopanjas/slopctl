//! Template management functionality for slopctl

mod agents_md;
mod changelog;
mod defaults;
mod diff;
mod doctor;
mod init;
mod list;
mod merge;
mod remove;
mod scope;
mod update;
mod verify;

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf}
};

pub(crate) use defaults::{AGENTS_COMMAND, DefaultsCommand, MODELS_COMMAND};
pub use merge::{MergeOptions, PartialHandling};
use owo_colors::OwoColorize;

use crate::{
    Result,
    agent_defaults::AGENT_DEFAULTS_FILE,
    agent_overlay::{EffectiveCatalogs, load_effective_catalogs, load_effective_catalogs_lenient},
    config::{Config, EffectiveConfig, LayerSpec},
    file_tracker::{self, FileTracker, SLOPCTL_DIR},
    git,
    github::{self, RepoTarballCache, RepoTarballKey},
    model_defaults::MODEL_DEFAULTS_FILE,
    template_layer::{self, SourceManifest, UrlSkillNames},
    ui::Ui,
    utils::{copy_dir_all, plural}
};

/// Manages template files for coding agent instructions
///
/// The `TemplateManager` handles all operations related to template storage,
/// verification, and synchronization. Templates are stored in the global
/// cache directory (`$XDG_CACHE_HOME/slopctl/templates`, or
/// `$HOME/.cache/slopctl/templates` — same on all platforms).
pub struct TemplateManager
{
    pub(crate) config_dir: PathBuf,
    /// Global config directory (`config.yml`, layers, agent overlays); `None` disables global configuration
    pub(crate) global_dir: Option<PathBuf>,
    /// GitHub endpoints and retry timing for template and skill downloads
    pub(crate) github:     crate::github::GitHub,
    /// Workspace the commands operate on (the working directory at startup)
    pub(crate) workspace:  PathBuf,
    /// Destination for every user-facing line
    pub(crate) ui:         Ui,
    /// Environment variable lookup; tests pass a fixed map instead of the process environment
    pub(crate) env:        fn(&str) -> Option<String>,
    /// Current time as RFC 3339, recorded in the tracker and in catalog manifests
    pub(crate) now:        fn() -> String
}

impl TemplateManager
{
    /// Creates a TemplateManager from the process environment
    ///
    /// This is the one place that reads the working directory, the home directory, the
    /// environment and the clock; everything else receives them through the manager. A missing home directory
    /// resolves to an empty path, as `dirs` gives no further fallback.
    ///
    /// # Arguments
    ///
    /// * `ui` - Destination for user-facing output
    ///
    /// # Errors
    ///
    /// Returns an error if the current working directory cannot be read (e.g. it was deleted)
    pub fn new(ui: Ui) -> Result<Self>
    {
        let home = dirs::home_dir().unwrap_or_default();
        let workspace = find_workspace_root(&std::env::current_dir()?, &home);
        let env: fn(&str) -> Option<String> = |key| std::env::var(key).ok();
        Ok(Self {
            config_dir: crate::utils::global_cache_dir(&home, env("XDG_CACHE_HOME")),
            global_dir: Some(crate::config::Config::get_global_dir(&home, env("XDG_CONFIG_HOME"))),
            github: crate::github::GitHub::default(),
            workspace,
            ui,
            env,
            now: || chrono::Utc::now().to_rfc3339()
        })
    }

    /// Checks if global templates exist
    ///
    /// Returns true if the global template directory exists and contains templates.yml
    pub fn has_global_templates(&self) -> bool
    {
        self.config_dir.join("templates.yml").exists()
    }

    /// Fails with an actionable message when the global template cache is missing
    ///
    /// # Errors
    ///
    /// Returns an error naming `slopctl templates --update` when there is no `templates.yml`
    pub(crate) fn require_global_templates(&self) -> Result<()>
    {
        require_global_templates(&self.config_dir)
    }

    /// The shipped catalogs of this workspace merged with its layers and overlays (strict)
    ///
    /// # Errors
    ///
    /// Returns an error if a catalog, layer or overlay cannot be loaded (see `load_effective_catalogs`)
    pub(crate) fn catalogs(&self) -> Result<EffectiveCatalogs>
    {
        load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), &self.workspace)
    }

    /// Like [`Self::catalogs`], but tolerates missing shipped catalogs and skips unusable layers, printing their warnings
    ///
    /// # Errors
    ///
    /// Returns an error if a shipped catalog or an overlay is invalid (see `load_effective_catalogs_lenient`)
    pub(crate) fn catalogs_lenient(&self) -> Result<EffectiveCatalogs>
    {
        load_effective_catalogs_lenient(&self.config_dir, self.global_dir.as_deref(), &self.workspace).inspect(|catalogs| self.ui.warnings(&catalogs.warnings))
    }

    /// The merged workspace and global configuration
    ///
    /// # Errors
    ///
    /// Returns an error naming the file when a configuration file exists but cannot be read or parsed (SPEC-01)
    pub(crate) fn effective_config(&self) -> Result<EffectiveConfig>
    {
        EffectiveConfig::load(self.global_dir.as_deref(), &self.workspace)
    }

    /// Migrates the legacy tracker (only with `apply_migration`) and opens the workspace tracker
    ///
    /// A failed migration is not fatal: the command continues with the workspace tracker.
    ///
    /// # Errors
    ///
    /// Returns an error if the tracker file exists but cannot be read
    pub(crate) fn open_tracker(&self, apply_migration: bool) -> Result<FileTracker>
    {
        let _ = self.try_migrate_tracker(apply_migration);
        FileTracker::open(&self.workspace, &self.ui, self.now)
    }

    /// Downloads or copies templates from a source (URL or local path)
    ///
    /// Supports both local file paths and URLs. For URLs starting with http/https,
    /// templates are downloaded. For local paths, templates are copied. The cache is
    /// replaced as a whole, see [`fetch_catalog`].
    ///
    /// # Arguments
    ///
    /// * `source` - Path or URL to download/copy templates from
    ///
    /// # Errors
    ///
    /// Returns an error if download or copy operation fails
    pub fn download_or_copy_templates(&self, source: &str) -> Result<()>
    {
        self.download_or_copy_templates_from(&CatalogSource::uri(source))
    }

    /// Fetches the baseline templates from a source with optional git `ref` and subdirectory `path`
    ///
    /// # Errors
    ///
    /// Returns an error if the fetch fails or the source holds no valid `templates.yml`
    pub fn download_or_copy_templates_from(&self, source: &CatalogSource) -> Result<()>
    {
        fetch_catalog(self, source, &self.config_dir)
    }

    /// Fetches the template layers configured for a workspace
    ///
    /// `templates --update` refreshes every layer; `init` passes `only_missing` to fetch just the
    /// layers that were never fetched or whose configuration changed since.
    ///
    /// # Arguments
    ///
    /// * `only_missing` - Skip layers whose cache matches their configuration
    /// * `dry_run` - Only report what would be fetched; with `only_missing`, a layer that needs fetching is an error
    ///
    /// # Errors
    ///
    /// Returns an error if the layer configuration is invalid, a fetch fails, or `init --dry-run`
    /// finds a layer it would have to fetch
    pub fn fetch_layers(&self, only_missing: bool, dry_run: bool) -> Result<()>
    {
        for (spec, scope) in EffectiveConfig::configured_layers(self.global_dir.as_deref(), &self.workspace)?
        {
            let dir = template_layer::layer_cache_dir(&self.config_dir, &spec.id);
            let current = SourceManifest::read(&dir).ok().flatten().is_some_and(|manifest| manifest.matches(&spec) == true);
            if only_missing == true && current == true
            {
                self.ui.ok(&format!("Template layer '{}' is cached", spec.id.green()));
            }
            // `init --dry-run` previews against the cache and never fetches, so it cannot preview a layer it lacks (SPEC-29).
            else if only_missing == true && dry_run == true
            {
                return Err(anyhow::anyhow!(
                    "Template layer '{}' is not fetched or its configuration changed; a dry run does not fetch it. Run 'slopctl templates --update' first.",
                    spec.id
                ));
            }
            else if dry_run == true
            {
                self.ui.info(&format!("Dry run: would fetch template layer '{}' ({}) from {}", spec.id.green(), scope, spec.uri.yellow()));
            }
            else
            {
                self.fetch_layer(&spec)?;
            }
        }
        Ok(())
    }

    /// Fetches a configured template layer into its cache directory
    ///
    /// # Errors
    ///
    /// Returns an error if the fetch fails or the layer's `templates.yml` declares another id
    pub fn fetch_layer(&self, spec: &LayerSpec) -> Result<()>
    {
        self.ui.info(&format!("Fetching template layer '{}'...", spec.id.green()));
        fetch_catalog(self, &CatalogSource::layer(spec), &template_layer::layer_cache_dir(&self.config_dir, &spec.id))
    }

    /// Returns the path to the workspace-local `.slopctl/` directory
    pub fn slopctl_dir(workspace: &Path) -> PathBuf
    {
        workspace.join(SLOPCTL_DIR)
    }

    /// Fails unless this is a slopctl workspace: one with `.slopctl/`, or with entries still in the legacy global tracker
    ///
    /// `update`, `merge`, `remove` and `doctor` call it; outside a workspace they would otherwise
    /// work on, or create, a `.slopctl/` in whatever directory they run in (SPEC-50).
    ///
    /// # Errors
    ///
    /// Returns an error naming the directory and pointing to `slopctl init`
    pub fn require_workspace(&self) -> Result<()>
    {
        let legacy = file_tracker::legacy_tracker_path(&self.config_dir).exists();
        require!(
            Self::slopctl_dir(&self.workspace).is_dir() == true || legacy == true,
            Err(anyhow::anyhow!(
                "'{}' is not a slopctl workspace: no {}/ here or above it, up to the git root. Run 'slopctl init' first.",
                self.workspace.display(),
                SLOPCTL_DIR
            ))
        );
        Ok(())
    }

    /// Returns true if the workspace has a local tracker file
    pub fn is_workspace_initialized(workspace: &Path) -> bool
    {
        Self::slopctl_dir(workspace).join("tracker.yml").exists()
    }

    /// Migrate this workspace's entries from the legacy global tracker
    ///
    /// Runs only when `.slopctl/tracker.yml` does not exist, and converts the entries of the
    /// global `installed_files.json` that belong to this workspace. Only commands that write
    /// files pass `apply`; dry runs and read-only commands just report pending entries, since
    /// migrating writes the workspace tracker and the global file (SPEC-48). Files on disk without a
    /// tracker record are never registered here: they belong to the user (see `docs/SPEC.md`,
    /// SPEC-11). `init` records an untracked file only when it is identical to its template.
    ///
    /// Returns the number of migrated entries.
    pub fn try_migrate_tracker(&self, apply: bool) -> Result<usize>
    {
        let workspace = &self.workspace;
        let global_path = file_tracker::legacy_tracker_path(&self.config_dir);
        if Self::is_workspace_initialized(workspace) == true || global_path.exists() == false
        {
            return Ok(0);
        }

        // Loading a tracker that does not exist yet cannot fail; it shares the migration's error path.
        let migrated = FileTracker::new(workspace, self.now).and_then(|mut tracker| tracker.migrate_from_global(&global_path, apply))?;
        if migrated > 0 && apply == true
        {
            self.ui.info(&format!("Migrated {} tracked file{} from global tracker", migrated, plural(migrated, "", "s")));
        }
        else if migrated > 0
        {
            self.ui.info(&format!(
                "{} tracked file{} in the legacy global tracker belong to this workspace; the next command that writes files migrates them",
                migrated,
                plural(migrated, "", "s")
            ));
        }

        Ok(migrated)
    }

    /// The mission for AGENTS.md: `given`, stored in the workspace configuration unless `dry_run`, else the stored one
    ///
    /// A mission given once survives later runs instead of falling back to the template's (SPEC-16).
    ///
    /// # Errors
    ///
    /// Returns an error if the workspace configuration cannot be read or written
    pub(super) fn mission(&self, given: Option<&str>, dry_run: bool) -> Result<Option<String>>
    {
        Config::load_workspace(&self.workspace).and_then(|mut config| match given
        {
            | Some(text) if dry_run == false && config.mission.as_deref() != Some(text) =>
            {
                config.mission = Some(text.to_string());
                config.save_workspace(&self.workspace).map(|()| config.mission)
            }
            | Some(text) => Ok(Some(text.to_string())),
            | None => Ok(config.mission)
        })
    }

    /// Extract a skill name from an installed skill file path
    ///
    /// Looks for a `/skills/<name>/` segment in the path and returns the name.
    pub(crate) fn extract_skill_name_from_path(path: &Path) -> Option<String>
    {
        let components: Vec<&OsStr> = path.components().map(|c| c.as_os_str()).collect();

        for (i, component) in components.iter().enumerate()
        {
            if *component == "skills" && i + 1 < components.len()
            {
                return Some(components[i + 1].to_string_lossy().to_string());
            }
        }

        None
    }

    /// Returns the `skills/<name>` root directory containing a skill path.
    pub(crate) fn skill_root_from_path(path: &Path) -> Option<PathBuf>
    {
        path.ancestors().find(|candidate| candidate.parent().and_then(Path::file_name) == Some(OsStr::new("skills"))).map(Path::to_path_buf)
    }
}

/// The workspace for a command run in `start`: the nearest directory at or above it holding `.slopctl/`
///
/// The search stops at the git root (a directory holding `.git`) and at `home`, both included,
/// so a workspace never extends past its repository. Without one, `start` itself is the
/// workspace, which is where `init` creates it (SPEC-50).
pub(crate) fn find_workspace_root(start: &Path, home: &Path) -> PathBuf
{
    for dir in start.ancestors()
    {
        if dir.join(SLOPCTL_DIR).is_dir() == true
        {
            return dir.to_path_buf();
        }
        if dir.join(".git").exists() == true || dir == home
        {
            break;
        }
    }
    start.to_path_buf()
}

/// Fails with an actionable message when `config_dir` holds no `templates.yml`
///
/// # Errors
///
/// Returns an error naming `slopctl templates --update`
pub(crate) fn require_global_templates(config_dir: &Path) -> Result<()>
{
    require!(
        config_dir.join("templates.yml").exists() == true,
        Err(anyhow::anyhow!("Global templates not found. Please run 'slopctl templates --update' first to download templates."))
    );
    Ok(())
}

/// How a catalog source is fetched, decided by its URI alone
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind
{
    /// A git repository, cloned with the user's `git`
    Git,
    /// An `http(s)` URL of a `.tar.gz` or `.tgz` archive with one top-level directory
    Archive,
    /// Any other `http(s)` URL: a GitHub tree URL, downloaded as one repository tarball
    GitHubTree,
    /// A directory (or, for a defaults catalog, a file) on the local file system
    Local
}

impl SourceKind
{
    /// Classifies a catalog source URI
    ///
    /// Git URLs come first, because an `http(s)` URL ending in `.git` names a repository.
    pub fn of(uri: &str) -> Self
    {
        if git::is_git_url(uri) == true
        {
            Self::Git
        }
        else if github::is_url(uri) == false
        {
            Self::Local
        }
        else if uri.ends_with(".tar.gz") == true || uri.ends_with(".tgz") == true
        {
            Self::Archive
        }
        else
        {
            Self::GitHubTree
        }
    }
}

/// Where a template catalog is fetched from
///
/// `uri` is a local path, a git URL, an archive URL or a GitHub tree URL ([`SourceKind`]); `ref`
/// (git only) and `path` (not for GitHub tree URLs) select a branch/tag and the subdirectory
/// holding `templates.yml`. Layers also carry the id their `templates.yml` must declare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogSource<'a>
{
    pub uri:         &'a str,
    pub git_ref:     Option<&'a str>,
    pub path:        Option<&'a str>,
    pub expected_id: Option<&'a str>
}

impl<'a> CatalogSource<'a>
{
    /// A plain source URI (local path or URL), as used for the baseline
    pub fn uri(uri: &'a str) -> Self
    {
        Self { uri, git_ref: None, path: None, expected_id: None }
    }

    /// The source of a configured template layer
    pub fn layer(spec: &'a LayerSpec) -> Self
    {
        Self { uri: &spec.uri, git_ref: spec.git_ref.as_deref(), path: spec.path.as_deref(), expected_id: Some(&spec.id) }
    }

    /// Classifies the source and rejects a `ref` or `path` its kind does not take
    ///
    /// # Errors
    ///
    /// Returns an error for a `ref` on anything but a git source, or a `path` on a GitHub tree URL
    pub fn checked_kind(&self) -> Result<SourceKind>
    {
        let kind = SourceKind::of(self.uri);
        require!(kind == SourceKind::Git || self.git_ref.is_none() == true, Err(anyhow::anyhow!("'ref' only applies to git sources, not to '{}'", self.uri)));
        require!(
            kind != SourceKind::GitHubTree || self.path.is_none() == true,
            Err(anyhow::anyhow!("'path' does not apply to a GitHub tree URL, which already names its directory: '{}'", self.uri))
        );
        Ok(kind)
    }

    /// The source for display, e.g. `git@host:org/repo.git (path: templates, ref: develop)`
    pub fn describe(&self) -> String
    {
        let details: Vec<String> =
            [self.path.map(|path| format!("path: {}", path)), self.git_ref.map(|git_ref| format!("ref: {}", git_ref))].into_iter().flatten().collect();
        if details.is_empty() == true
        {
            self.uri.to_string()
        }
        else
        {
            format!("{} ({})", self.uri, details.join(", "))
        }
    }
}

/// Fetches a template catalog from `source` into `dest`, replacing its previous content
///
/// The catalog is staged in a sibling directory and swapped in only after the fetch succeeded,
/// so a failed fetch leaves the old cache intact and files dropped upstream do not linger.
/// Agent and model defaults and the legacy tracker have their own update paths. In the baseline
/// cache they are always carried over, so the copy a baseline ships never replaces one from
/// `agents.uri` (refreshing them is `refresh_defaults`' job, SPEC-07); a layer's own
/// `agent-defaults.yml` replaces its cached one. Every fetch writes a [`SourceManifest`].
/// `manager` supplies the output sink, GitHub access and clock.
///
/// # Errors
///
/// Returns an error if the source is invalid, the fetch fails, the catalog declares the wrong id,
/// or the cache cannot be replaced
pub(crate) fn fetch_catalog(manager: &TemplateManager, source: &CatalogSource, dest: &Path) -> Result<()>
{
    // Staging and the retired copy live next to the cache, so the swap is a rename on one file system.
    let parent = dest.with_file_name("");
    let staging = fs::create_dir_all(&parent).and_then(|()| tempfile::Builder::new().prefix(".slopctl-staging-").tempdir_in(&parent))?;
    let config = fetch_catalog_into(manager, source, staging.path())?;

    if let Some(expected) = source.expected_id
    {
        require!(
            config.id.as_deref() == Some(expected),
            Err(anyhow::anyhow!(
                "templates.yml from '{}' declares id '{}', but it is configured as template layer '{}'",
                source.uri,
                config.id.unwrap_or_default(),
                expected
            ))
        );
    }

    // Copying a file that exists into the fresh staging directory cannot fail on its own, and neither
    // can creating the cache directory (empty on a first fetch) once its parent exists, or a rename
    // between sibling directories; all share the error path of creating the retired directory.
    let _retired = [AGENT_DEFAULTS_FILE, MODEL_DEFAULTS_FILE, defaults::AGENT_DEFAULTS_MANIFEST, defaults::MODEL_DEFAULTS_MANIFEST, file_tracker::LEGACY_TRACKER_FILE]
        .into_iter()
        .filter(|name| dest.join(name).is_file() == true && (source.expected_id.is_none() == true || staging.path().join(name).exists() == false))
        .try_for_each(|name| fs::copy(dest.join(name), staging.path().join(name)).map(drop))
        .and_then(|()| fs::create_dir_all(dest))
        .and_then(|()| tempfile::Builder::new().prefix(".slopctl-retired-").tempdir_in(&parent))
        .and_then(|retired| swap_dirs(staging.path(), dest, retired.path(), |from, to| fs::rename(from, to)).map(|()| retired))?;
    // The staging directory is now the cache; the retired one is deleted when it goes out of scope.
    let _ = staging.keep();
    Ok(())
}

/// Replaces `dest` with `staging`, moving the old content into `retired` first
///
/// A failed swap is rolled back, so `dest` keeps its old content. `rename` is `fs::rename` in
/// production; tests pass a failing one, as a real rename between sibling directories does not fail.
///
/// # Errors
///
/// Returns the error of the failed rename
fn swap_dirs(staging: &Path, dest: &Path, retired: &Path, rename: fn(&Path, &Path) -> std::io::Result<()>) -> std::io::Result<()>
{
    let previous = retired.join("previous");
    rename(dest, &previous)?;
    rename(staging, dest).or_else(|error| rename(&previous, dest).and(Err(error)))
}

/// Parses a GitHub tree URL catalog source
///
/// # Errors
///
/// Returns an error naming the expected format when `uri` is not a GitHub URL
fn github_tree_url(uri: &str) -> Result<github::GitHubUrl>
{
    github::parse_github_url(uri).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL format. Expected: https://github.com/owner/repo/tree/branch/path"))
}

/// Fetches a validated catalog into an empty directory, writes its manifest and returns the catalog
///
/// Git URLs are cloned with the user's `git`, archive URLs downloaded and extracted, GitHub tree
/// URLs downloaded as one repository tarball, and anything else is a local directory
/// ([`SourceKind`]). URL-based skills are cached in every case.
fn fetch_catalog_into(manager: &TemplateManager, source: &CatalogSource, dest: &Path) -> Result<crate::bom::TemplateConfig>
{
    let (ui, github) = (&manager.ui, &manager.github);
    let kind = source.checked_kind()?;
    let mut tarballs = RepoTarballCache::new();
    let parsed: github::GitHubUrl;
    // A clone or an extracted archive lives until the catalog is copied out of it.
    let (_scratch, commit, root, path) = match kind
    {
        | SourceKind::Git =>
        {
            ui.info(&format!("Cloning {}...", source.uri.yellow()));
            // Creating the checkout directory cannot fail on its own; it shares the clone's error path.
            let (checkout, commit) = tempfile::TempDir::new()
                .map_err(anyhow::Error::from)
                .and_then(|checkout| git::clone_shallow(source.uri, source.git_ref, checkout.path()).map(|commit| (checkout, commit)))?;
            let root = checkout.path().to_path_buf();
            (Some(checkout), Some(commit), root, source.path)
        }
        | SourceKind::Archive =>
        {
            ui.info(&format!("Downloading {}...", source.uri.yellow()));
            let (archive, root) = github.download_archive(source.uri)?;
            (Some(archive), None, root, source.path)
        }
        | SourceKind::GitHubTree =>
        {
            parsed = github_tree_url(source.uri)?;
            ui.info(&format!("Downloading {}/{} (branch: {})...", parsed.owner.green(), parsed.repo.green(), parsed.branch.yellow()));
            // URL skills from the same repository reuse the tarball the catalog came from.
            let root = tarballs.repo_root(github, &RepoTarballKey::from_github_url(&parsed))?.to_path_buf();
            // The newest commit of the catalog directory lets --verify notice any changed file; without it
            // (e.g. rate limited) --verify reports the freshness as unknown (SPEC-08).
            (None, github.latest_commit(&parsed).ok(), root, Some(parsed.path.as_str()))
        }
        | SourceKind::Local => (None, None, PathBuf::from(source.uri), source.path)
    };
    let catalog = catalog_root(&root, path)?;
    // Local and archive sources are hashed; git and GitHub sources are identified by their commit.
    // A catalog that was just copied can be hashed, so both share the copy's error path.
    let hashed = matches!(kind, SourceKind::Local | SourceKind::Archive);
    let (config, content_hash) = copy_validated_catalog(ui, &catalog, dest, source.uri)
        .and_then(|config| hashed.then(|| crate::utils::hash_tree(&catalog)).transpose().map(|hash| (config, hash)))?;
    let url_skills = cache_url_skills(manager, dest, &mut tarballs, &config)?;
    let ships = [AGENT_DEFAULTS_FILE, MODEL_DEFAULTS_FILE].into_iter().filter(|name| catalog.join(name).is_file() == true).map(str::to_string).collect();

    SourceManifest {
        uri: source.uri.to_string(),
        git_ref: source.git_ref.map(str::to_string),
        path: source.path.map(str::to_string),
        commit,
        content_hash,
        ships,
        fetched: (manager.now)(),
        url_skills
    }
    .write(dest)?;
    Ok(config)
}

/// Caches every URL-based skill of `config` into `dest/skills/<name>/`
///
/// One tarball is fetched per external repository; `tarballs` also holds tarballs fetched earlier in
/// the run. A URL can yield several skills (a repository root containing many skill directories),
/// so the discovered names are returned per URL; the catalog manifest records them.
///
/// # Errors
///
/// Returns an error if a skill URL is invalid or cannot be fetched
fn cache_url_skills(manager: &TemplateManager, dest: &Path, tarballs: &mut RepoTarballCache, config: &crate::bom::TemplateConfig) -> Result<UrlSkillNames>
{
    let mut url_skills = UrlSkillNames::new();
    for source in config.url_skill_sources()
    {
        url_skills.insert(source.to_string(), cache_url_skill(manager, dest, tarballs, source)?);
    }
    Ok(url_skills)
}

/// Caches the skills of one URL source into `dest/skills/<name>/` and returns their names
///
/// # Errors
///
/// Returns an error if the URL is not a GitHub URL, its tarball cannot be fetched, or a skill cannot be copied
fn cache_url_skill(manager: &TemplateManager, dest: &Path, tarballs: &mut RepoTarballCache, source: &str) -> Result<Vec<String>>
{
    let parsed = github::parse_github_url(source).ok_or_else(|| anyhow::anyhow!("Invalid GitHub URL for skill cache: {}", source))?;
    manager.ui.info(&format!("Caching skills from {}...", source.yellow()));

    let repo_root = tarballs.repo_root(&manager.github, &RepoTarballKey::from_github_url(&parsed))?;
    let mut names = Vec::new();
    for (skill_name, skill_path) in github::discover_skills_at(repo_root, &parsed, source, &manager.ui)
    {
        // A skill is identified by its discovered name; two skills with one name would overwrite each other (SPEC-06).
        let cached = dest.join("skills").join(&skill_name);
        if cached.exists() == true
        {
            return Err(anyhow::anyhow!("skill '{}' from {} has the same name as another skill of the catalog; rename one of them", skill_name, source));
        }
        manager.ui.progress(&format!("Caching skill '{}'... ", skill_name.green()));
        github::copy_skill_tree(&skill_path, &cached)?;
        manager.ui.done(true);
        names.push(skill_name);
    }
    Ok(names)
}

/// Resolves the catalog directory inside a checkout or local source
fn catalog_root(root: &Path, path: Option<&str>) -> Result<PathBuf>
{
    match path
    {
        // `.` names the root itself, which `safe_relative_path` rejects as naming nothing
        | Some(path) if Path::new(path).components().all(|component| component == std::path::Component::CurDir) == false =>
            Ok(root.join(crate::utils::safe_relative_path(path)?)),
        | _ => Ok(root.to_path_buf())
    }
}

/// Validates the `templates.yml` in `source_path` and copies the catalog into `dest`
fn copy_validated_catalog(ui: &Ui, source_path: &Path, dest: &Path, uri: &str) -> Result<crate::bom::TemplateConfig>
{
    require!(source_path.exists() == true, Err(anyhow::anyhow!("Source path does not exist: {}", source_path.display())));
    let source_config = source_path.join("templates.yml");
    require!(
        source_config.exists() == true,
        Err(anyhow::anyhow!(
            "Source '{}' has no templates.yml at {}; a template source must include one (set its 'path' if the catalog lives in a subdirectory)",
            uri,
            source_path.display()
        ))
    );
    let config: crate::bom::TemplateConfig =
        crate::utils::read_yaml(&source_config).map_err(|e| anyhow::anyhow!("Invalid templates.yml in source '{}': {}", uri, e))?;

    ui.info(&format!("Copying templates from {}...", uri.yellow()));
    let copied = copy_dir_all(source_path, dest)?;
    ui.ok(&format!("Copied {} template file{}", copied, plural(copied, "", "s")));
    Ok(config)
}

#[cfg(test)] mod tests;
