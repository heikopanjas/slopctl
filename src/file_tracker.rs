use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::Read,
    path::{Path, PathBuf}
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ui::Ui;

/// Legacy sentinel for language-agnostic ownership.
pub const LANG_NONE: &str = "none";

/// Legacy sentinel for agent-agnostic ownership.
pub const AGENT_ALL: &str = "all";

/// The two kinds of owner a tracked file can have
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner
{
    Lang,
    Agent
}

impl Owner
{
    /// Both kinds, languages first
    const ALL: [Self; 2] = [Self::Lang, Self::Agent];

    /// Legacy scalar value that means "no owner of this kind"
    fn sentinel(self) -> &'static str
    {
        match self
        {
            | Self::Lang => LANG_NONE,
            | Self::Agent => AGENT_ALL
        }
    }

    /// Fails unless `name` is among the `installed` owners of this kind
    ///
    /// Installed means owning at least one tracker entry (`FileTracker::installed_owners`).
    /// `init` is the only command that installs a language or agent; commands that only
    /// refresh or narrow scope call this so they never install one (`docs/SPEC.md`, 10.1).
    ///
    /// # Errors
    ///
    /// Returns an error naming the `slopctl init` call that installs it
    pub fn require_installed(self, installed: &[String], name: &str) -> anyhow::Result<()>
    {
        let (noun, flag) = match self
        {
            | Self::Lang => ("Language", "--lang"),
            | Self::Agent => ("Agent", "--agent")
        };
        require!(
            installed.iter().any(|owner| owner == name) == true,
            Err(anyhow::anyhow!("{} '{}' is not installed in this workspace.\nUse 'slopctl init {} {}' to install it.", noun, name, flag, name))
        );
        Ok(())
    }
}

/// Where a template file comes from and who owns it, as the tracker records it
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provenance
{
    /// Language owners
    pub lang:     Vec<String>,
    /// Agent owners
    pub agent:    Vec<String>,
    /// Tracker category, from the templates.yml section the file resolves from
    pub category: String,
    /// Template system that provides the source; `None` for AGENTS.md and overlay agent files
    pub origin:   Option<String>
}

impl Provenance
{
    /// Provenance from scalar owners, where `LANG_NONE` and `AGENT_ALL` mean no owner; no origin yet
    pub fn new(lang: &str, agent: &str, category: impl Into<String>) -> Self
    {
        let owner_list = |owner: &str, kind: Owner| {
            if owner == kind.sentinel()
            {
                Vec::new()
            }
            else
            {
                vec![owner.to_string()]
            }
        };
        Self { lang: owner_list(lang, Owner::Lang), agent: owner_list(agent, Owner::Agent), category: category.into(), origin: None }
    }

    /// The owners of one kind
    pub fn owners(&self, kind: Owner) -> &[String]
    {
        match kind
        {
            | Owner::Lang => &self.lang,
            | Owner::Agent => &self.agent
        }
    }
}

/// Metadata about an installed template file
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileMetadata
{
    pub original_sha:     String,
    /// SHA-256 of the template content the installed file was based on, stored only when it
    /// differs from `original_sha` (a merged file); `None` means the file is a plain template copy
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_sha:     Option<String>,
    pub template_version: u32,
    pub installed_date:   String,
    #[serde(default)]
    pub lang:             Vec<String>,
    #[serde(default)]
    pub agent:            Vec<String>,
    #[serde(default)]
    pub ref_count:        usize,
    pub category:         String,
    /// Id of the template system that provided the installed content; `None` for legacy entries,
    /// AGENTS.md (which merges every system) and overlay agent files
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin:           Option<String>,
    /// SHA-256 of the body of each fenced part slopctl wrote into the file, by part key; only
    /// AGENTS.md has parts (`parts::parse`)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts:            BTreeMap<String, String>
}

impl FileMetadata
{
    /// SHA-256 of the template content the installed file was based on
    pub fn template_sha(&self) -> &str
    {
        self.template_sha.as_deref().unwrap_or(&self.original_sha)
    }

    /// The owners of one kind
    fn owners(&self, kind: Owner) -> &[String]
    {
        match kind
        {
            | Owner::Lang => &self.lang,
            | Owner::Agent => &self.agent
        }
    }

    /// The owners of one kind, for changing them
    fn owners_mut(&mut self, kind: Owner) -> &mut Vec<String>
    {
        match kind
        {
            | Owner::Lang => &mut self.lang,
            | Owner::Agent => &mut self.agent
        }
    }

    /// Keep owner arrays sorted, unique, free of empty and sentinel values, and reflected in `ref_count`.
    fn normalize_ownership(&mut self)
    {
        for kind in Owner::ALL
        {
            let owners: BTreeSet<String> = self.owners(kind).iter().filter(|owner| owner.is_empty() == false && owner.as_str() != kind.sentinel()).cloned().collect();
            *self.owners_mut(kind) = owners.into_iter().collect();
        }
        self.ref_count = self.lang.len() + self.agent.len();
    }

    /// The owners left once `released` are released, languages first
    pub fn remaining_owners(&self, released: &[(Owner, String)]) -> Vec<String>
    {
        Owner::ALL
            .iter()
            .flat_map(|kind| self.owners(*kind).iter().filter(move |owner| released.iter().any(|(k, n)| k == kind && n == *owner) == false))
            .cloned()
            .collect()
    }

    /// Returns true when this entry has `name` among its owners of `kind`.
    pub fn has_owner(&self, kind: Owner, name: &str) -> bool
    {
        self.owners(kind).iter().any(|owner| owner == name)
    }

    /// Returns true when this entry is owned by the given language.
    pub fn has_lang(&self, lang: &str) -> bool
    {
        self.has_owner(Owner::Lang, lang)
    }

    /// Returns true if recording `provenance` would add an owner this entry does not have yet.
    pub fn would_add_owners(&self, provenance: &Provenance) -> bool
    {
        Owner::ALL.into_iter().any(|kind| provenance.owners(kind).iter().any(|owner| owner != kind.sentinel() && self.has_owner(kind, owner) == false))
    }

    /// Returns true when no language or agent references this entry.
    pub fn is_unreferenced(&self) -> bool
    {
        self.ref_count == 0
    }

    /// Returns true for an entry an older slopctl registered from disk instead of installing
    ///
    /// Registration recorded existing files with `template_version` 0, no owners and no origin,
    /// which made user files look like pristine installs. Such entries are dropped on load, so
    /// those files count as the user's again (`docs/SPEC.md`, SPEC-11).
    fn is_registration_leftover(&self) -> bool
    {
        self.template_version == 0 && self.is_unreferenced() == true && self.origin.is_none() == true
    }

    /// Release an owner, decrementing `ref_count` only on change.
    fn release_owner(&mut self, kind: Owner, name: &str) -> bool
    {
        let owners = self.owners_mut(kind);
        let before = owners.len();
        owners.retain(|owner| owner != name);
        let changed = before != owners.len();
        if changed == true
        {
            self.normalize_ownership();
        }
        changed
    }
}

/// Status of a tracked file
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileStatus
{
    /// File was never tracked by slopctl
    NotTracked,
    /// File exists and matches original SHA (user did not modify)
    Unmodified,
    /// File exists but SHA differs from original (user modified)
    Modified,
    /// File exists and matches what slopctl wrote, but that content was merged and differs from its template
    Merged,
    /// File was tracked but no longer exists on disk
    Deleted
}

impl FileStatus
{
    /// Returns true when the file on disk differs from its template: edited by the user or merged
    pub fn has_local_changes(&self) -> bool
    {
        matches!(self, Self::Modified | Self::Merged)
    }
}

/// Format of the tracker file `save` writes: `format: 2` with the entries under `files` (SPEC-13)
///
/// Format 1 is the bare map of entries older versions wrote; it is read and rewritten as format 2.
const TRACKER_FORMAT: u64 = 2;

/// The tracker file as `save` writes it
#[derive(Serialize)]
struct TrackerFile<'a>
{
    format: u64,
    files:  &'a BTreeMap<String, FileMetadata>
}

/// Parses a tracker file of any supported format
///
/// The outer `Result` fails for a file a newer slopctl wrote, which must not be overwritten. The
/// inner one fails when the file is not a map of entries at all; the caller then backs it up. A
/// single entry that does not parse is skipped with a warning instead of discarding the file.
///
/// # Errors
///
/// Returns an error when the file declares a format newer than [`TRACKER_FORMAT`]
fn parse_tracker(contents: &str, warnings: &mut Vec<String>) -> anyhow::Result<std::result::Result<BTreeMap<String, FileMetadata>, String>>
{
    let document: serde_yaml::Value = match serde_yaml::from_str(contents)
    {
        | Ok(document) => document,
        | Err(e) => return Ok(Err(e.to_string()))
    };
    // A format that is not a number counts as unknown, i.e. newer.
    let format = document.get("format").map(|format| format.as_u64().unwrap_or(u64::MAX));
    if let Some(newer) = format.filter(|format| *format > TRACKER_FORMAT)
    {
        return Err(anyhow::anyhow!("the tracker was written by a newer slopctl (format {}); update slopctl", newer));
    }
    let files = match format
    {
        | Some(_) => document.get("files").cloned().unwrap_or(serde_yaml::Value::Null),
        | None => document
    };
    let entries = match files
    {
        | serde_yaml::Value::Null => return Ok(Ok(BTreeMap::new())),
        | serde_yaml::Value::Mapping(entries) => entries,
        | _ => return Ok(Err("expected a map of file entries".to_string()))
    };
    let mut metadata = BTreeMap::new();
    for (key, value) in entries
    {
        let key = key.as_str().map(str::to_string).unwrap_or_else(|| format!("{:?}", key));
        match serde_yaml::from_value::<FileMetadata>(value)
        {
            | Ok(meta) =>
            {
                metadata.insert(key, meta);
            }
            | Err(e) => warnings.push(format!("Skipping tracker entry '{}': {}", key, e))
        }
    }
    Ok(Ok(metadata))
}

/// Name of the workspace-local slopctl directory
pub const SLOPCTL_DIR: &str = ".slopctl";

/// Name of the tracker YAML file inside the slopctl directory
const TRACKER_FILE: &str = "tracker.yml";

/// Extension appended to an unreadable tracker file before it is replaced
const TRACKER_BACKUP_EXTENSION: &str = "bak";

/// Legacy tracker filename used in the global template directory
pub(crate) const LEGACY_TRACKER_FILE: &str = "installed_files.json";

/// Tracks installed template files using SHA checksums
///
/// Stores metadata in a workspace-local `.slopctl/tracker.yml` file.
/// All paths are stored relative to the workspace root.
pub struct FileTracker
{
    workspace:     PathBuf,
    metadata_path: PathBuf,
    /// Sorted by key, so a saved tracker diffs cleanly (SPEC-13)
    metadata:      BTreeMap<String, FileMetadata>,
    /// The tracker file on disk could not be parsed; `save` backs it up before overwriting
    unparseable:   Cell<bool>,
    /// Problems found while loading, one message each; [`Self::open`] shows them
    warnings:      Vec<String>,
    /// Current time as RFC 3339, recorded as `installed_date`
    now:           fn() -> String
}

impl FileTracker
{
    /// Converts a file path to a relative, forward-slash-normalised key.
    ///
    /// Tries `Path::strip_prefix` first (works even when the file has been
    /// deleted).  Falls back to `fs::canonicalize` only when the raw prefix
    /// strip fails — e.g. when one side is a short 8.3 name and the other is
    /// long on Windows.  All backslashes are normalised to `/` so tracker keys
    /// are platform-independent.
    fn to_relative_key(&self, file_path: &Path) -> String
    {
        // Fast path: strip the workspace prefix directly (no I/O, works for deleted files)
        if let Ok(relative) = file_path.strip_prefix(&self.workspace)
        {
            return relative.to_string_lossy().replace('\\', "/");
        }

        // Slow path: canonicalize both sides to resolve symlinks, short names, etc.
        let absolute = crate::utils::canonical_path(file_path);
        let workspace_canon = crate::utils::canonical_path(&self.workspace);

        if let Ok(relative) = absolute.strip_prefix(&workspace_canon)
        {
            return relative.to_string_lossy().replace('\\', "/");
        }

        // Last resort: return the path as-is with normalised separators
        file_path.to_string_lossy().replace('\\', "/")
    }

    /// Create a new FileTracker for a workspace
    ///
    /// Loads existing tracker data from `.slopctl/tracker.yml` in the
    /// workspace root. Creates the `.slopctl/` directory if it does not exist.
    ///
    /// # Arguments
    ///
    /// * `workspace` - Absolute path to the workspace root directory
    /// * `now` - Clock for `installed_date` (`TemplateManager.now`)
    ///
    /// # Errors
    ///
    /// Returns an error if the tracker file exists but cannot be read
    ///
    /// A tracker that exists but cannot be parsed (e.g. an obsolete format) starts empty with a
    /// warning; the next [`Self::save`] moves the old file to `tracker.yml.bak` instead of
    /// silently overwriting it.
    pub fn new(workspace: &Path, now: fn() -> String) -> anyhow::Result<Self>
    {
        let slopctl_dir = workspace.join(SLOPCTL_DIR);
        let metadata_path = slopctl_dir.join(TRACKER_FILE);

        let mut unparseable = false;
        let mut warnings = Vec::new();
        let mut metadata: BTreeMap<String, FileMetadata> = if metadata_path.exists() == true
        {
            let contents = fs::read_to_string(&metadata_path)?;
            match parse_tracker(&contents, &mut warnings)?
            {
                | Ok(metadata) => metadata,
                | Err(e) =>
                {
                    warnings.push(format!(
                        "Ignoring unreadable tracker {} ({}); it will be backed up to {}.{} on the next write",
                        metadata_path.display(),
                        e,
                        TRACKER_FILE,
                        TRACKER_BACKUP_EXTENSION
                    ));
                    unparseable = true;
                    BTreeMap::new()
                }
            }
        }
        else
        {
            BTreeMap::new()
        };
        for meta in metadata.values_mut()
        {
            meta.normalize_ownership();
        }
        metadata.retain(|_, meta| meta.is_registration_leftover() == false);

        Ok(Self { workspace: workspace.to_path_buf(), metadata_path, metadata, unparseable: Cell::new(unparseable), warnings, now })
    }

    /// Loads a workspace's tracker like [`Self::new`] and shows its load warnings on `ui`
    ///
    /// Commands use this; `new` is for callers that handle the warnings themselves.
    ///
    /// # Errors
    ///
    /// Returns an error if the tracker file exists but cannot be read
    pub fn open(workspace: &Path, ui: &Ui, now: fn() -> String) -> anyhow::Result<Self>
    {
        Self::new(workspace, now).inspect(|tracker| ui.warnings(&tracker.warnings))
    }

    /// Calculate SHA-256 checksum of a file
    pub fn calculate_sha256(file_path: &Path) -> anyhow::Result<String>
    {
        let mut file = fs::File::open(file_path)?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 8192];

        loop
        {
            let bytes_read = file.read(&mut buffer)?;
            if bytes_read == 0
            {
                break;
            }
            hasher.update(&buffer[..bytes_read]);
        }

        let hash = hasher.finalize();
        Ok(format!("{:x}", hash))
    }

    /// Calculate the SHA-256 checksum of in-memory content, formatted like `calculate_sha256`
    pub fn calculate_sha256_bytes(content: &[u8]) -> String
    {
        format!("{:x}", Sha256::digest(content))
    }

    /// Records an installation: what slopctl wrote, the template it came from, and its provenance
    ///
    /// Owners are added to those an existing entry already has; category and origin are replaced.
    ///
    /// # Arguments
    ///
    /// * `sha` - SHA-256 of the content slopctl wrote
    /// * `template_sha` - SHA-256 of the template content it was based on, when that differs (a merged file)
    /// * `template_version` - Version of the catalog the template comes from
    /// * `provenance` - Owners, category and origin of the file
    pub fn record(&mut self, file_path: &Path, sha: String, template_sha: Option<String>, template_version: u32, provenance: &Provenance)
    {
        let installed_date = (self.now)();
        let key = self.to_relative_key(file_path);
        let metadata = self.metadata.entry(key).or_default();
        metadata.template_sha = template_sha.filter(|template_sha| *template_sha != sha);
        metadata.original_sha = sha;
        metadata.template_version = template_version;
        metadata.installed_date = installed_date;
        metadata.category = provenance.category.clone();
        metadata.origin = provenance.origin.clone();
        for kind in Owner::ALL
        {
            metadata.owners_mut(kind).extend_from_slice(provenance.owners(kind));
        }
        metadata.normalize_ownership();
    }

    /// Replaces the recorded parts of a tracked file with the parts slopctl just wrote; untracked files are ignored
    pub fn set_parts(&mut self, file_path: &Path, parts: BTreeMap<String, String>)
    {
        let key = self.to_relative_key(file_path);
        self.metadata.entry(key).and_modify(|metadata| metadata.parts = parts);
    }

    /// Replaces the recorded SHA of a tracked file after slopctl rewrote it in place; untracked files are ignored
    ///
    /// The file stays unmerged (no template SHA), so commands treat the rewritten content as what
    /// slopctl installed.
    pub fn set_installed_sha(&mut self, file_path: &Path, sha: String)
    {
        let key = self.to_relative_key(file_path);
        self.metadata.entry(key).and_modify(|metadata| {
            metadata.original_sha = sha;
            metadata.template_sha = None;
        });
    }

    /// Where [`Self::save`] moves an unreadable tracker of `workspace` (`.slopctl/tracker.yml.bak`)
    pub fn backup_path(workspace: &Path) -> PathBuf
    {
        workspace.join(SLOPCTL_DIR).join(format!("{}.{}", TRACKER_FILE, TRACKER_BACKUP_EXTENSION))
    }

    /// Check the modification status of a file
    pub fn check_modification(&self, file_path: &Path) -> anyhow::Result<FileStatus>
    {
        let relative_key = self.to_relative_key(file_path);

        let metadata = match self.metadata.get(&relative_key)
        {
            | Some(meta) => meta,
            | None => return Ok(FileStatus::NotTracked)
        };

        let absolute = self.workspace.join(&relative_key);
        if absolute.exists() == false
        {
            return Ok(FileStatus::Deleted);
        }

        let current_sha = Self::calculate_sha256(&absolute)?;
        if current_sha == metadata.original_sha
        {
            if metadata.template_sha.is_some() == true
            {
                Ok(FileStatus::Merged)
            }
            else
            {
                Ok(FileStatus::Unmodified)
            }
        }
        else
        {
            Ok(FileStatus::Modified)
        }
    }

    /// Remove a tracked file entry
    pub fn remove_entry(&mut self, file_path: &Path)
    {
        let relative_key = self.to_relative_key(file_path);

        self.metadata.remove(&relative_key);
    }

    /// Get metadata for a tracked file
    pub fn get_metadata(&self, file_path: &Path) -> Option<&FileMetadata>
    {
        let relative_key = self.to_relative_key(file_path);

        self.metadata.get(&relative_key)
    }

    /// Returns every owner of `kind` across the tracked entries, sorted
    ///
    /// Unlike marker-directory detection, this reflects only what slopctl installed.
    pub fn installed_owners(&self, kind: Owner) -> Vec<String>
    {
        let owners: BTreeSet<&String> = self.metadata.values().flat_map(|meta| meta.owners(kind)).collect();
        owners.into_iter().cloned().collect()
    }

    /// Returns the installed languages for this workspace, sorted
    pub fn get_installed_languages(&self) -> Vec<String>
    {
        self.installed_owners(Owner::Lang)
    }

    /// Returns the installed agents for this workspace, sorted
    pub fn get_installed_agents(&self) -> Vec<String>
    {
        self.installed_owners(Owner::Agent)
    }

    /// Returns all tracked file entries
    ///
    /// Each entry is a `(PathBuf, &FileMetadata)` tuple where the path is
    /// relative to the workspace root.
    pub fn get_entries(&self) -> Vec<(PathBuf, &FileMetadata)>
    {
        self.metadata.iter().map(|(path_str, meta)| (PathBuf::from(path_str), meta)).collect()
    }

    /// Returns true when `file_path` is tracked and was installed from the template content with `template_sha`
    pub fn is_current(&self, file_path: &Path, template_sha: &str) -> bool
    {
        self.get_metadata(file_path).is_some_and(|metadata| metadata.template_sha() == template_sha)
    }

    /// Every tracked entry with its absolute path (workspace keys joined to the workspace)
    pub fn absolute_entries(&self) -> impl Iterator<Item = (PathBuf, &FileMetadata)>
    {
        self.metadata.iter().map(|(key, meta)| (self.workspace.join(key), meta))
    }

    /// The tracked entries of `category` with their absolute paths
    pub fn absolute_entries_by_category<'a>(&'a self, category: &'a str) -> impl Iterator<Item = (PathBuf, &'a FileMetadata)>
    {
        self.absolute_entries().filter(move |(_, meta)| meta.category == category)
    }

    /// Returns tracked file entries filtered by category
    ///
    /// # Arguments
    ///
    /// * `category` - Category to filter by (e.g. "skill", "agent", "language")
    pub fn get_entries_by_category(&self, category: &str) -> Vec<(PathBuf, &FileMetadata)>
    {
        self.metadata.iter().filter(|(_path_str, meta)| meta.category == category).map(|(path_str, meta)| (PathBuf::from(path_str), meta)).collect()
    }

    /// Release an owner from every tracked entry; true when any entry had it.
    ///
    /// Removing a language or agent must release its ownership tracker-wide, not only on files
    /// queued for deletion, so `installed_owners()` stays truthful even for entries whose files
    /// were deleted manually or live outside the removal sweep. Native-only agents also own shared
    /// cross-client copies that are never queued for deletion.
    pub fn clear_owner(&mut self, kind: Owner, name: &str) -> bool
    {
        // Not `any`: it stops at the first match and would leave the owner on later entries.
        self.metadata.values_mut().map(|meta| meta.release_owner(kind, name)).filter(|released| *released == true).count() > 0
    }

    /// Drops the entries of files that are gone and releases every owner of the rest; true when anything changed
    ///
    /// After `remove --purge` nothing counts as installed, while the files the purge kept (a
    /// customized AGENTS.md, changelog files, modified copies) stay recorded as slopctl's (SPEC-38).
    pub fn release_all(&mut self) -> bool
    {
        let before = self.metadata.len();
        let workspace = &self.workspace;
        self.metadata.retain(|key, _| workspace.join(key).exists() == true);
        let mut changed = self.metadata.len() != before;
        for kind in Owner::ALL
        {
            for name in self.installed_owners(kind)
            {
                changed |= self.clear_owner(kind, &name);
            }
        }
        changed
    }

    /// Adds the owners of `provenance` to a tracked file without touching its hashes
    ///
    /// `init` uses this for a customized AGENTS.md it keeps, so the language and agent it installs
    /// still count as installed (SPEC 10.1). Untracked files are ignored: nothing registers them.
    pub fn add_owners(&mut self, file_path: &Path, provenance: &Provenance)
    {
        let relative_key = self.to_relative_key(file_path);
        if let Some(meta) = self.metadata.get_mut(&relative_key)
        {
            for kind in Owner::ALL
            {
                meta.owners_mut(kind).extend_from_slice(provenance.owners(kind));
            }
            meta.normalize_ownership();
        }
    }

    /// Replaces the owners of a tracked file with those of `provenance`; true when they changed
    ///
    /// Skill copies record who needs them (SPEC 10.2); that changes with the installed set, so
    /// reconciliation replaces the owners instead of adding to them. Untracked files are ignored.
    pub fn assign_owners(&mut self, file_path: &Path, provenance: &Provenance) -> bool
    {
        let relative_key = self.to_relative_key(file_path);
        self.metadata.get_mut(&relative_key).is_some_and(|meta| {
            let before = (meta.lang.clone(), meta.agent.clone());
            meta.lang = provenance.lang.clone();
            meta.agent = provenance.agent.clone();
            meta.normalize_ownership();
            (meta.lang.clone(), meta.agent.clone()) != before
        })
    }

    /// Returns true when a path lies outside the workspace (a file an older slopctl installed into the home directory)
    ///
    /// Such files are shared with other projects and the user's own setup, so workspace
    /// commands may install and refresh them but never delete them (`docs/SPEC.md`, SPEC-25).
    pub fn is_outside_workspace(&self, file_path: &Path) -> bool
    {
        Path::new(&self.to_relative_key(file_path)).is_absolute()
    }

    /// Save metadata to disk
    ///
    /// Creates the `.slopctl/` directory if it does not exist.
    pub fn save(&self) -> anyhow::Result<()>
    {
        fs::create_dir_all(self.workspace.join(SLOPCTL_DIR))?;

        if self.unparseable.replace(false) == true && self.metadata_path.exists() == true
        {
            fs::rename(&self.metadata_path, Self::backup_path(&self.workspace))?;
        }

        crate::utils::write_yaml(&self.metadata_path, &TrackerFile { format: TRACKER_FORMAT, files: &self.metadata })?;
        Ok(())
    }

    /// Migrate entries from the legacy global tracker to this workspace-local tracker
    ///
    /// Reads the global `installed_files.json`, extracts entries whose
    /// `workspace` field matches this tracker's workspace root, converts
    /// their absolute paths to relative, and inserts them. With `apply`, the tracker
    /// is saved and the migrated entries are removed from the global file; without it,
    /// nothing is written and only the in-memory tracker changes (for dry runs and
    /// read-only commands).
    ///
    /// # Arguments
    ///
    /// * `global_tracker_path` - Path to the global `installed_files.json`
    /// * `apply` - Whether to write the result to disk
    ///
    /// # Returns
    ///
    /// The number of entries migrated, or 0 if the global file does not exist.
    pub fn migrate_from_global(&mut self, global_tracker_path: &Path, apply: bool) -> anyhow::Result<usize>
    {
        if global_tracker_path.exists() == false
        {
            return Ok(0);
        }

        let contents = fs::read_to_string(global_tracker_path)?;
        let global_entries: HashMap<String, LegacyMetadata> = serde_json::from_str(&contents).unwrap_or_else(|_| HashMap::new());
        let (migrated, remaining) = partition_legacy(global_entries, &crate::utils::canonical_path(&self.workspace));
        let count = migrated.len();
        self.metadata.extend(migrated);

        if count > 0 && apply == true
        {
            self.save()?;
            if remaining.is_empty() == true
            {
                let _ = fs::remove_file(global_tracker_path);
            }
            else
            {
                serde_json::to_string_pretty(&remaining).map_err(std::io::Error::other).and_then(|json| fs::write(global_tracker_path, json))?;
            }
        }

        Ok(count)
    }
}

/// One entry of the legacy global tracker (`installed_files.json`), keyed by absolute path
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LegacyMetadata
{
    original_sha:     String,
    template_version: u32,
    installed_date:   String,
    lang:             Option<String>,
    category:         String,
    #[serde(default)]
    workspace:        Option<String>
}

/// Splits legacy entries into those of `workspace` (converted, keyed relative to it) and the rest
///
/// An entry belongs to the workspace when it names it and its path lies inside it.
fn partition_legacy(entries: HashMap<String, LegacyMetadata>, workspace: &Path) -> (Vec<(String, FileMetadata)>, HashMap<String, LegacyMetadata>)
{
    let workspace_str = workspace.to_string_lossy();
    let mut migrated = Vec::new();
    let mut remaining = HashMap::new();
    for (abs_path, legacy) in entries
    {
        let relative = Path::new(&abs_path).strip_prefix(workspace).ok().map(|rel| rel.to_string_lossy().replace('\\', "/"));
        match relative
        {
            | Some(relative) if legacy.workspace.as_deref() == Some(workspace_str.as_ref()) =>
            {
                let mut metadata = FileMetadata {
                    original_sha: legacy.original_sha,
                    template_version: legacy.template_version,
                    installed_date: legacy.installed_date,
                    lang: legacy.lang.into_iter().collect(),
                    category: legacy.category,
                    ..Default::default()
                };
                metadata.normalize_ownership();
                migrated.push((relative, metadata));
            }
            | Some(_) | None =>
            {
                remaining.insert(abs_path, legacy);
            }
        }
    }
    (migrated, remaining)
}

/// Returns the path to the legacy global tracker file
///
/// Used during migration to locate the old `installed_files.json` that
/// lives alongside `templates.yml` in the global template directory.
pub fn legacy_tracker_path(global_template_dir: &Path) -> PathBuf
{
    global_template_dir.join(LEGACY_TRACKER_FILE)
}

#[cfg(test)] mod tests;
