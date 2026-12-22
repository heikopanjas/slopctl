# Project Instructions for AI Coding Agents

**Last updated:** 2026-12-22 (v27.1.0, review state: quiet edits, diff --all, resolve)

<!-- {mission} -->

## Mission Statement

slopctl is a Rust CLI tool that manages coding agent instruction files (AGENTS.md, CLAUDE.md) across workspaces. It downloads, installs, updates, and synchronizes templates and Agent Skills for multiple AI coding assistants (every agent in the default catalog, plus user-defined overlay agents) following the agents.md and agentskills.io community standards.

## Technology Stack

- **Language:** Rust (Edition 2024, nightly toolchain)
- **CLI Framework:** clap v4.5 (derive API) with clap_complete for shell completions and clap_mangen for man pages: `build.rs` includes `src/cli.rs` and writes `slopctl.1` plus one page per subcommand to `$OUT_DIR/man` in every profile (so coverage builds run all of it); `release.yml` ships them in the Linux and macOS archives under `man/`
- **Diffs:** similar v2.7 (Apache-2.0) for the unified diffs of `slopctl diff`
- **HTTP:** reqwest v0.12 (blocking, json) for GitHub API and template downloads; flate2 + tar for pure-Rust tarball extraction (cross-platform skill caching); mockito (dev-dependency) as the local mock HTTP server in tests
- **Git:** the user's `git` CLI (via `std::process::Command`) for git template sources; no git library dependency
- **Serialization:** serde + serde_yaml for templates.yml, agent-defaults.yml, and file tracker, serde_json for legacy migration
- **Version Control:** Git
- **Package Manager:** Cargo
- **CI/CD:** GitHub Actions (build.yml on develop and feature/** branches, push and pull request, Linux/macOS/Windows matrix; release.yml on main; its `licenses` job runs cargo-about with `about.toml` and `about.hbs` and attaches `THIRD-PARTY-LICENSES.html` to every stable release; its `starter` job verifies `starter/` with the freshly built slopctl and packs `slopctl-starter.tar.gz`, which the release attaches before sending the `slopctl-release` dispatch to `heikopanjas/slopctl-site` with the `SITE_DISPATCH_TOKEN` secret)
- **License:** MIT (`license = "MIT"` in `Cargo.toml`)
- **Website:** <https://slopctl.me> (also set as `homepage` in `Cargo.toml`)
- **Starter catalog:** `starter/` (`templates/`, `defaults/`, `LICENSE`) is the default template catalog, moved here from the retired `slopctl-starter` repository (catalog `id: slopctl-starter` kept, because it is the recorded origin of installed files). It is catalog data, not instructions for this repository: `starter/templates/AGENTS.md`, `UPDATES.md` and the skills there are templates slopctl installs elsewhere. `Cargo.toml` excludes it from the crate package. It is the built-in default source (`src/starter.rs`): the archive `https://slopctl.me/starter/slopctl-starter.tar.gz` (`path: templates` for the template catalog, `path: defaults` for agent and model defaults), with the GitHub tree URL of the same folder on `main` as fallback when no `fallbackUri` is configured. The site (`slopctl-site`, GitHub Pages) copies the archive from the latest slopctl release at build time; a missing archive only warns there. A change to `starter/` reaches users with the next release on `main`

## Session Protocol

When starting a new session, read this entire file and confirm you have
understood the project instructions before proceeding. Summarize the project
purpose and key conventions briefly. Do not make changes until you have
confirmed your understanding.

<!-- {principles} -->

## Primary Instructions

- Avoid making assumptions. If you need additional context to accurately answer the user, ask the user for the missing information. Be specific about which context you need.
- Always provide the name of the file in your response so the user knows where the code goes.
- Always break code up into modules and components so that it can be easily reused across the project.
- All code you write MUST be fully optimized. 'Fully optimized' includes maximizing algorithmic big-O efficiency for memory and runtime, following proper style conventions for the code, language (e.g. maximizing code reuse (DRY)), and no extra code beyond what is absolutely necessary to solve the problem the user provides (i.e. no technical debt). If the code is not fully optimized, you will be fined $100.

### Working Together

This file (`AGENTS.md`) is the primary instructions file for AI coding assistants working on this project. Agent-specific instruction files (such as `CLAUDE.md`, `.github/copilot-instructions.md`, `.cursorrules`) reference this document, maintaining a single source of truth.

When initializing a session or analyzing the workspace, refer to instruction files in this order:

1. `AGENTS.md` (this file - primary instructions and single source of truth)
2. Agent-specific reference file (if present - points back to AGENTS.md)

### Update Protocol (CRITICAL)

**PROACTIVELY update this file (`AGENTS.md`) as we work together.** Whenever you make a decision, choose a technology, establish a convention, or define a standard, you MUST update AGENTS.md immediately in the same response.

**Update ONLY this file (`AGENTS.md`)** when coding standards, conventions, or project decisions evolve. Do not modify agent-specific reference files unless the reference mechanism itself needs changes.

**When to update** (do this automatically, without being asked):

- Technology choices (build tools, languages, frameworks)
- Directory structure decisions
- Coding conventions and style guidelines
- Architecture decisions
- Naming conventions
- Build/test/deployment procedures

**How to update AGENTS.md:**

- Maintain the "Last updated" timestamp at the top
- Add content to the relevant section (Project Overview, Coding Standards, etc.)
- Log every change in the "Recent Updates & Decisions" log in `UPDATES.md` with:
  - Date (with time if multiple updates per day)
  - Brief description
  - Reasoning for the change
- New log entries go directly below the changelog marker in `UPDATES.md`, newest first; load the `recent-updates` skill for the full rules
- Preserve the AGENTS.md structure: title header → timestamp → main instructions

## Best Practices

### When Updating This Repository

1. **Maintain Consistency**: Keep code style consistent across the codebase
2. **Test First**: Write tests before implementing features when applicable
3. **Document Changes**: Update documentation when changing functionality
4. **Code Review**: Run `cargo fmt`, `cargo clippy`, and `cargo test` before committing
5. **Date Changes**: Update the "Last updated" timestamp in this file when making changes
6. **Log Updates**: Add entries to the "Recent Updates & Decisions" log in `UPDATES.md`

### Development Guidelines

- Use debug builds (`cargo build`) during development; reserve release builds for CI and deployment
- Branch model: `develop` is the active branch; `main` receives stable merges only (through a pull request from `develop`)
- Commit every change directly on `develop`. Do not create a feature branch unless the user asks for one; the user says when to switch to a feature branch
- Always use `--dry-run` to verify CLI behavior before writing destructive tests
- A dry run and a read-only command (`status`, `diff`, `doctor` without `--fix`) must not write any file, in the workspace or outside it. Pass `apply = false` to `try_migrate_tracker` from them, and never call `FileTracker::save()` on a dry-run path; `test_dry_runs_and_read_only_commands_write_nothing` guards this, so add new dry-run commands to it
- `main.rs` only calls `slopctl::app::run_from_args(std::env::args_os())`. Argument parsing, command dispatch, and error reporting live in `src/app.rs`, so tests can run any command line through `run_with_manager` with an injected `TemplateManager`. Library code never calls `std::process::exit`: it returns an error, and a usage error that already printed its hints returns the `Reported` marker so `report` does not print it twice. Business logic belongs in library modules
- Commands never read the terminal directly: questions go through the `utils::Prompt` trait, passed in as `&mut dyn Prompt`. Production uses `LinePrompt` on stdin/stdout, created once in `app.rs`; tests use `test_support::ScriptedPrompt`, which answers from a script, records every question, and errors on an unexpected one
- Commands never print directly either. Every user-facing line goes through the `ui::Ui` sink in `src/ui.rs`. `TemplateManager.ui` holds it, `TemplateEngine` carries a clone, and free functions that print take `ui: &Ui` (or the manager). `app::run_from_args` builds it once with `Ui::stdio()` and passes it to `TemplateManager::new(ui)`
- `Ui` writes results to stdout with `line`, `heading`, `blank`, `info`/`ok`/`warn`/`fail`, `marked`/`item` with a `ui::Mark`, `dry_run_complete`, `cancelled`, `progress` with `done`, and `write` for raw flushed text. It writes errors to stderr with `error`, `hint` and `warnings`. Only `Mark::render` assigns symbols their colors. Symbols used fewer than three times, such as `"○".blue()`, `"•".blue()`, `"→".yellow()` and `"!".red()`, stay inline in a `ui.line`
- `ui::emit` is the one place that ignores output errors, so a closed pipe never panics. `#![deny(clippy::print_stdout, clippy::print_stderr)]` in `lib.rs` keeps print macros out of the library. `LinePrompt` keeps its own stdout writer; it shares Rust's global stdout buffer with `Ui::stdio()`, so ordering holds
- Loaders report problems as data, not output: `TemplateSystems.warnings`, `EffectiveCatalogs.warnings` (the lenient loader collects layer and layer-config problems there) and `FileTracker.warnings`. Callers print them with `ui.warnings(..)`; command code opens the tracker with `FileTracker::open(workspace, &self.ui, self.now)`, which loads it like `FileTracker::new` and prints its warnings. Use `new` only where no warning can occur or the caller handles them
- Command code reaches workspace state through the `TemplateManager` session helpers instead of repeating their arguments: `catalogs()` and `catalogs_lenient()` (the lenient one also prints its warnings), `effective_config()` (fallible: a configuration file that does not parse is an error naming the file, never silently ignored, SPEC-01), `require_global_templates()`, and `open_tracker(apply_migration)`, which runs `try_migrate_tracker(apply)` and `FileTracker::open`. Open the tracker after loading the catalogs, so a catalog error is reported before a tracker error. `TemplateConfig::load(dir)` reads a `templates.yml`; its walks (`skill_lists`, `shared_skill_lists`, the `_mut` variants, `file_mappings_mut`, `url_skill_sources`) replace hand-written loops over the catalog sections. Use `EffectiveCatalogs::require_known_language`/`require_known_agent` for scope checks, `FileTracker::absolute_entries[_by_category]` instead of joining tracker keys by hand, `FileTracker::is_current` and `FileStatus::has_local_changes`
- Write, then record; delete, then unrecord; and save the tracker even when a step fails (SPEC-14). `apply_refresh` (shared by `update`, `init` and `remove`) runs its writes and deletions through `refresh_files` and always saves; `init` saves the tracker before returning a failed write. Never add a write path that records only at the end
- Bare and partial `update` collect candidates with `candidates_of`, which collapses identical sources for one target and rejects different ones (SPEC-34); `remove` decides before its preview which candidates other owners still need (`FileMetadata::remaining_owners`), so preview, confirmation and run list the same files (SPEC-40)
- The crate exposes only `app::run_from_args` (and `Result`): every other module is private and every re-export in `lib.rs` is `pub(crate)`. `main.rs` and the `tests/cli.rs` smoke test use nothing else, so `dead_code` reports any function only tests call; such functions are deleted or move to `test_support.rs` (as `make_repo` did), never kept public for tests. Doc examples cannot reach private items, so examples are unit tests
- `src/template_manager/` holds one file per command or concern: `init.rs` (`init` and its install half), `update.rs` (`update`, full and `--file`/`--skill`), `scope.rs` (`resolve_workspace_sets`, `effective_agent_scope`, `target_set`), `agents_md.rs` (AGENTS.md part sync), `changelog.rs` (changelog header sync), `diff.rs` (`diff`, and the `Change` list with a `Resolution` each that `resolve` shares), `resolve.rs` (`resolve`), `remove.rs`, `doctor.rs`, `list.rs` (`status`, `templates --list`), `verify.rs`, `defaults.rs` (the agent defaults catalog and the `DefaultsCommand` table the CLI dispatches on), and `mod.rs` (`TemplateManager`, catalog fetching and URL skill caching)
- One component per source file; shared helpers go in `utils.rs`. Use the existing `utils` helpers instead of writing their bodies again: `read_yaml`/`write_yaml` for YAML files, `write_file_with_mkdir`, `read_dir_lenient` for walks that skip unreadable entries, `normalize_path` for lexical normalization (never resolves a symlink), `canonical_path` only for the identity of the workspace directory, `is_symlink` for a link at a target, `display_path` for workspace-relative display, `sorted_keys` for sorted catalog names, `plural` for counts (never a hardcoded `(s)`), and `load_catalog`/`parse_catalog`/`validate_named_entries` for defaults catalogs
- Config keys live in one table: `SCALAR_KEYS` in `config.rs` lists every single-value key, and `Config::scalar`/`scalar_mut` map a key to its field; `get`, `set`, `unset`, `list`, `keys` and `valid_keys` go through them. `Config::keys` (each scalar key plus the fields of each configured layer) is the one list of keys a config can hold; `list` and `config --list --all` build on it. A new scalar key is one entry in the table plus one arm in each of the two lookups
- Config and catalog files reject unknown keys (`#[serde(deny_unknown_fields)]` on every `config.rs` and `bom.rs` struct; SPEC-02, SPEC-04). `AgentConfig` is the exception because agent overlays flatten it; `templates.yml` agent sections deserialize through the strict `AgentSection` instead. A new field needs no extra step, but a new struct in these files must carry the attribute. `config --set` checks values with `Config::check_value` before storing them. The only exception to unknown keys are the sections retired in v27.0.0 (`merge`, `models`): `Config` reads them into `retired_merge`/`retired_models` (`skip_serializing`), `app::warn_retired_config` warns once per file on stderr when they set something (empty sections an older version wrote stay silent), and `scalar_mut` names the retirement for their keys (`retired_key`). Delete them in v28.0.0, which makes them unknown keys again The strict catalog loader and `templates --verify` also reject names `bom::name_conflicts` reports: a shared group that is also a language, and `none`/`all` as a language or agent name

### Toolchain Pinning

- `rust-toolchain.toml` at the repo root pins the exact nightly (`channel = "nightly-YYYY-MM-DD"`) plus its `rustfmt`/`clippy` components; `rustup` and `dtolnay/rust-toolchain` in CI both read this file automatically, so local dev and CI always resolve to the identical toolchain build
- CI workflows (`build.yml`, `release.yml`) must NOT pass an explicit `toolchain:` input to `dtolnay/rust-toolchain` — that would override the pinned file with a floating channel and reintroduce drift; only `components:` is passed explicitly
- Do not use an unpinned `nightly` channel anywhere (CI matrix, local `rustup default`, etc.); a floating nightly silently changes the shipped `rustfmt` version over time
- To bump the toolchain: update the `channel` date in `rust-toolchain.toml` and run `cargo fmt`/`cargo clippy` locally to confirm the new toolchain formats and lints cleanly before committing
- Do NOT reintroduce `.rustfmt.toml`'s `required_version` as a substitute for this: `.rustfmt.toml` is a shared template (see below) installed into arbitrary downstream workspaces that do not get this repo's `rust-toolchain.toml`, so a hardcoded version pin there breaks `cargo fmt` for any user on a different rustfmt build. The toolchain file is the only place version pinning belongs.

### File Tracker Ownership

- Tracker entries use `lang: Vec<String>` and `agent: Vec<String>` owner arrays, plus a stored `ref_count`
- The tracker file is `format: 2` with the entries under `files`, written sorted (`BTreeMap`); `parse_tracker` also reads the bare format-1 map, skips a malformed entry with a warning, and refuses a newer format instead of overwriting it (SPEC-13). Bump `TRACKER_FORMAT` only together with a reader for the old layout
- `ref_count` must always equal `lang.len() + agent.len()`; add/remove operations increment or decrement only when a unique owner is added or released
- Legacy scalar tracker values (`lang: none`, `agent: all`) are obsolete; old `.slopctl/tracker.yml` files are not migrated and workspaces should recreate tracker state fresh
- Shared ownership only applies to identical files, such as shared `.editorconfig` and other formatter config files; if the incoming template SHA differs from the tracked SHA, `init` fails preflight with `InstallConflict::OwnedElsewhere`, naming the current owners (`FileMetadata::owner_labels`): the catalog gives one target two templates. A modified file is different: it is kept and gains the new owner (`SkipModified` plus `add_owners`, decision with user, v27.0.0). Skill copies are the exception: their owners are informational (see "Skill placement" below), so `plan_install(state, force, skill)` never reports owner conflicts for them and keeps an untracked differing copy with a report (`SkipUntracked`) instead of failing
- `AGENTS.md` is a special main file: ownership can be tracked, but normal `remove --lang` and `remove --agent` must not delete it; they remove only the parts of the released owners
- AGENTS.md part sync (`template_manager/agents_md.rs`, SPEC-52, MERGE-RETIREMENT-PLAN phase 2): `plan_sync` decides every part with the pure `decision::plan_part` and edits only the lines of parts through `parts::Document`/`Edits`; the user's text is never written. `plan_main` sends AGENTS.md through `classify_refresh` like any file (never forced for the whole file; `--force` works per part): `Write` regenerates a missing, deleted or unedited one, `Sync` handles a modified one. A sync records only `parts` (`apply_sync`), never the file SHA, so an edited file stays `Modified` and `init` never regenerates it whole; `remove` moves the SHA of an unedited file with it (`RemovalSync.installed_sha`). The fragment list always comes from `template_engine::main_fragments(ctx, mission)` with the stored mission, which both assembly and sync use; `remove` plans in removal mode (`plan_removal_sync`). An unfenced copy is recognized by `parts::heading_words` (leading words, ignoring level, case, emphasis and punctuation), never by exact line equality, because users extend headings. `MainPlan::Skip(MainSkip)` gives an untracked, linked or changelog-marked AGENTS.md its own skip line; never reuse the generic file lines for it, since `diff` and `--force` do not act on AGENTS.md as a whole. This repository's own AGENTS.md has no tracker entry since the registration-leftover cleanup (commit `e2efae2`): it is hand-maintained, and template sections such as `## GitHub Workflow` are added to it by hand
- AGENTS.md fragments are fenced (`src/parts.rs`, MERGE-RETIREMENT-PLAN phase 1): `parts::fence` wraps each fragment in `<!-- {fragment <key>} -->` and `<!-- {/fragment} -->`, `parts::parse` is the only reader of those lines, and the tracker's `FileMetadata.parts` holds the SHA of each part slopctl wrote, set with `FileTracker::set_parts` right after `record`. The key is `template_layer::relative_source` of the fragment's catalog source (`Fragment.key`, resolved once in `resolve_all_files_with`), never a cache path; a custom mission is `markers::MISSION_KEY`. Code that reads AGENTS.md for more than one check reads it once (`doctor` does the template-marker and the fence check on one read; `has_template_marker` takes content)
- AGENTS.md is assembled from the full installed state (SPEC-16): `resolve_all_files_with` collects the fragments (`$instructions` targets) of every installed language and agent plus the run's own, but their other files only for the run's own `--lang`/`--agent`. The mission is `--mission`, stored as the workspace `mission` config key by `TemplateManager::mission` (not in a dry run), else the stored one. Whether AGENTS.md is customized comes from the tracker status, never from the template marker (SPEC-15): `init` regenerates it while it is `Unmodified`, syncs the parts of a modified one and keeps an untracked or unreadable one, recording the new owners with `FileTracker::add_owners` in both cases; `status` and `remove --purge` use the same rule, and an unreadable file counts as customized. The marker only tells `doctor` that a raw template was never assembled (`has_template_marker`, line-based so CRLF works). the mission changes through `config --set mission` and the next `update`
- Files carrying the changelog marker (`<!-- {changelog} -->`, e.g. `UPDATES.md`): nothing writes below the marker, under any flag; `init` never writes them; `update` (full, `--file` and `--skill`, decided on the target, SPEC-17) refreshes only the header above the marker through `template_manager/changelog.rs` (SPEC-52): `plan_head` sends it through `decision::plan_part` as the part `changelog::HEAD_KEY`, `plan_refresh` hands the `SkipChangelog` candidates over in `RefreshPlan.changelog`, and kept headers never reach `apply_head`. Change the header of a shipped changelog template only in a release after the one that started recording headers, since unrecorded headers of grown logs count as edited. `remove`/`remove --purge` preserve the whole file (purge overrides with `--force`). Protection is keyed on `template_engine::is_changelog_protected`/`file_contains_changelog_marker` finding the marker as its own trimmed line on the target, never on `FileStatus` — keying on `Modified` alone misses a file whose tracker SHA was re-recorded by `merge`, and matching the marker as a raw substring false-positives on docs that mention it as example text (e.g. the `recent-updates` skill)
- Tracker categories (`main`/`agent`/`language`/`skill`/`integration`, plus `preamble`/`principles`/`mission` for section entries with real file targets) are recorded from the templates.yml section a file resolves from, carried on `ResolvedFile.provenance.category`; they must never be derived from path substrings
- No merged state since v27.0.0: a tracked file has one SHA, `original_sha`, which is what slopctl wrote (plus `parts` for AGENTS.md sections and changelog headers). Trackers from older versions may carry `template_sha` for files `merge` wrote; `FileMetadata.merged_from` reads it (never written) and loading moves it into `original_sha`, so the merged content reads as `Modified` against its template and is kept like any edit. `FileTracker::record(path, sha, version, &provenance)` has no template argument; a tracker refresh (`RefreshTracker`) keeps the recorded SHA
- No implicit registration: a file without a tracker entry belongs to the user, and nothing records it automatically. `try_migrate_tracker` only converts the legacy global tracker. The single way an existing file becomes tracked without being written is `init` finding it byte-identical to its template. Entries an older slopctl registered from disk (`template_version` 0, no owners, no origin) are dropped when the tracker loads (`FileMetadata::is_registration_leftover`), so real installs must never be recorded with `template_version` 0
- Review state (SPEC-53, decision with user, v27.1.0): the SHA a tracked file, AGENTS.md part or changelog header records is its base, the template slopctl last wrote or the user last resolved; never record the user's text as the base of a kept edit. An edit or deletion whose template still equals the base has nothing new: `RefreshBucket::Customized` and `PartAction::KeepCustomized`/`StayDeleted` are not reported, and `update` counts such files as up to date. `PartAction::keeps_edit` names the actions whose record must never change. `diff` classifies each target as `update` does (`--all`: as `update --force` does), so it shows what `update` writes or reports; `resolve` records what `diff` shows for edits (`diff::Resolution`) and never writes the user's text, except that a dropped edited section loses its fence lines. Placeholders in fragments need no catalog flag: filled-in sections stay quiet through this rule
- Init never hard-fails on a tracked modified file: it plans `SkipModified`, keeps the local version and records new owners (`add_owners`); `slopctl diff` shows the template changes, `--force` overwrites. An unmodified file that would gain an owner with a different template is a hard preflight error (`OwnedElsewhere`); an untracked collision is one too unless `--force` replaces it (SPEC-41), and an untracked file byte-identical to its template is recorded (`RefreshTracker`) instead of colliding
- Flags have one meaning each (SPEC-41): `--force` replaces modified and untracked files (deletes modified ones in `remove`), `--yes` answers `remove`'s confirmation through `utils::AssumeYes`. `--force` never skips a prompt; `remove` always asks through its `Prompt`. Neither flag overrides changelog protection outside `remove --purge --force`, and nothing writes through a symbolic link at a target (SPEC-49): `inspect_target` reports `TargetState::Symlink` first, and every write path that does not go through it (partial `update`, `merge`, AGENTS.md in `init`, `doctor --fix`) checks `is_symlink` itself
- Catalog sources (SPEC-07, SPEC-08): templates and agent defaults take a `CatalogSource` (uri, `ref`, `path`); a defaults catalog resolves `--from`, then `<section>.uri` (`EffectiveConfig::configured_source`), then the file the baseline ships (`SourceManifest::ships`), then the default (`app::resolve_defaults_source`). `templates --update` refreshes the agent defaults (`refresh_defaults`); the baseline fetch never replaces the cached defaults files, only a layer's own. Every fetch records its source: the cache's `.slopctl-source.yml` (with a commit for git and GitHub sources and `content_hash` from `utils::hash_tree` for local ones) and `.agent-defaults-source.yml`. `--verify` compares with `--from` or else the recorded source (`verify::verification_source`); an unreachable source is a warning unless `--strict`
- Dry runs never fetch (SPEC-29): `init --dry-run` without a cache, or with a layer that needs fetching (`fetch_layers(only_missing, dry_run)`), is an error pointing to `templates --update`. The catalog version is checked in the strict loader (`bom::require_supported_version`), never per command. A local catalog source missing from the cache is an error in every resolution (`missing_sources` in `resolve_all_files_with`); only URL files that cannot be fetched warn in a full run, because `update` never downloads. `update` creates the missing agent directories of its scope like `init`
- The workspace is found by `find_workspace_root` in `TemplateManager::new` (SPEC-50): the nearest directory holding `.slopctl/`, searched up to the git root or home, else the current directory. `update`, `diff`, `resolve`, `remove` and `doctor` call `require_workspace` in `app::run` before dispatch; a new command that works on an existing workspace must be added there
- Command verb separation: `init` installs something new (a language or agent) and rejects a no-op re-init when everything requested is already tracker-installed (bypass with `--force`); bare `slopctl update` refreshes the whole workspace from the local cache (selectors narrow it); `slopctl diff` shows template changes for customized files, read-only. "Already installed" is determined from FileTracker owners (`get_installed_languages`/`get_installed_agents`), never from marker directories, because agents create their own markers
- Removing an agent or language releases its ownership across ALL tracker entries (`FileTracker::clear_owner(Owner::Agent | Owner::Lang, ..)`), not only on deleted files; native-only agents also own shared cross-client copies that stay on disk. Release runs in every outcome except a dry run or a declined prompt: also on the "No files found" return (files deleted by hand), `--all` releases every installed agent, and `--purge` ends with `FileTracker::release_all` (entries of missing files dropped, kept files without owners). Save the tracker on those early returns only when something changed, so an untracked workspace never gets a tracker (SPEC-38)
- `file_tracker::Provenance { lang, agent, category, origin }` is the one carrier of a file's owners, category and template system: `ResolvedFile` embeds it, and `FileTracker::record(path, sha, version, &provenance)` is the only way to record an installation. Build it with `Provenance::new(lang, agent, category)` (the `LANG_NONE`/`AGENT_ALL` sentinels mean no owner) or `ResolvedFile::new`; AGENTS.md uses `UpdateOptions::main_provenance()`. Owner operations take an `Owner` (`Lang` or `Agent`) instead of having a lang and an agent copy: `FileMetadata::has_owner`/`remaining_owners` and `FileTracker::clear_owner`/`installed_owners`; `has_lang`/`has_agent`/`get_installed_languages`/`get_installed_agents` are thin wrappers
- Location-based removal checks (`path_belongs_to_agent`) match by `Path::starts_with` against the agent's catalog directories (markers, skill_dir, prompt_dir); never by substring or path-component name matching. They apply to agent files and to orphaned skills only; copies of catalog skills are never removed by location
- One definition of installed (SPEC-19, SPEC 10.1): a language or agent is installed if and only if it owns a tracker entry, and `init` is the only command that installs one. `update` scopes over the installed agents (`effective_agent_scope(agent, catalogs, installed_agents)`), skill placement covers the installed agents plus the run's `--agent` (`UpdateOptions.installed_agents`, filled from the tracker by the callers like `installed_languages`), and `remove`'s last cross-client reader check reads the tracker. Marker directories are hints only: `status` shows them as "Detected, not installed" and `doctor` as a detected agent that is not installed (`agent_defaults::detect_agents_by_markers`, used nowhere else), and `remove` searches every catalog agent's skill directory regardless of markers. `--lang` and `--agent` on `update` (bare and partial) require an installed language or agent and error with a `slopctl init` hint, through `Owner::require_installed(installed, name)`. Because `update` only resolves installed agents, every missing target it resolves is created; there is no per-agent creation gate any more

### Catalog Clash Resilience

- Skill placement is reconciliation (SPEC 10.2, `src/placement.rs`): `placement(config, agent catalog, Installed { languages, agents }, workspace)` is a pure function returning every needed copy with its directory and owners (requiring languages and agent, plus the installed agents that read the directory). `resolve_all_files_with` places skills for `installed_languages`/`installed_agents` plus the run's `--lang`/`--agent`; there is no per-run routing and no hydration. `init`, `remove` and bare `update` reconcile the tracked copies of every catalog skill (`catalog_skill_names`) against the full placement after the command: `stale_skill_copies` finds copies no longer placed, `plan_refresh`/`apply_refresh` create, refresh and delete (modified copies kept unless `--force`), and `assign_skill_owners` replaces the owners of every tracked copy in the placement (`FileTracker::assign_owners`). Never prune against a narrowed scope: several agents ship skills with the same name (e.g. `init-session`). Copies of skills that left the catalog are orphans and are never reconciled. `remove` plans the reconciliation for the installed set without the removed owners before its preview and confirmation (`resolve_after_removal`); without a template cache it leaves skills alone. An agent-list skill named like a shared skill overrides it for that agent (SPEC-27)
- One source per skill name: top-level, language and shared skills install into the same skill directories, so a name defined with two different sources there is a hard error in the strict loader (`bom::require_unique_skill_sources`, called from `load_effective_catalogs`) and an error in `templates --verify`. Agent skill lists may carry their own variant (they install into the agent's own directory); verify only warns about those. The lenient loader skips the check so `remove`/`status` keep working
- Include resolution tracks only the current include path (a stack, not a visited set), so a group or language reached through two paths (a diamond) is not a cycle. Identical entries reached twice are deduped (`resolve_language_files`/`resolve_language_skills`); only different sources for one target are a "duplicate target" error. The engine likewise collapses resolved entries with the same source and target, unioning their owners (`merge_identical_entries`), so a skill listed in a language and the top-level list installs once
- `fetch_catalog` (`template_manager/mod.rs`) is the only way a catalog enters a cache directory: it stages into a sibling dir and swaps it in after a successful fetch, so files dropped upstream never linger and a failed fetch keeps the old cache. `agent-defaults.yml` and the legacy tracker have their own update paths and are carried over; a leftover `model-defaults.yml` (retired in v27.0.0) is not, so the next fetch drops it
- An unreadable `.slopctl/tracker.yml` (e.g. the obsolete scalar format) still loads as empty, but warns, and the next save moves it to `tracker.yml.bak` instead of overwriting it
- slopctl installs only into the workspace (decided 2026-11-26, roadmap 3.1). Since v24.0.0 a `$userprofile` target in `templates.yml`, a layer or an overlay, and a `userprofile_skill_dir` in `agent-defaults.yml`, is a hard error (`agent_defaults::reject_userprofile`); every catalog path must start with `$workspace`. Do not add code, catalog entries or tests that write outside the workspace. The outside-workspace protection below stays for files an older slopctl installed into the home directory
- Every `remove` mode (`--agent`, `--lang`, `--all`, `--source`, `--purge`) passes its candidates through `split_user_owned` (`template_manager/remove.rs`) right before deletion: untracked files and files outside the workspace (`FileTracker::is_outside_workspace`, e.g. home-directory skills an older slopctl installed and every project shares) are never deleted, not even with `--force`; modified and merged files only with `--force`. `update`'s stale-skill pruning skips files outside the workspace for the same reason. Collection code may gather broadly (BoM targets, skill-directory scans); the gate is what protects user files, so it must stay the last step before deleting and every new removal path must use it. Kept files are reported with the reason. Delete a file first, then drop its tracker entry. Candidate and directory paths are normalized before deduplicating, and catalog (BoM) paths are joined with the workspace, never resolved against the process working directory (SPEC-43)
- `doctor` reports tracked files the current catalog no longer provides as `Orphaned` (informational, no automatic fix), or `Unowned` when no language or agent owns them; `update` keeps leaving them alone and `remove` owns their cleanup. Doctor resolves the catalog once per run (`catalog_view`, through `resolve_workspace_sets` and `candidates_of` like `update`), so both agree on what the catalog provides; when it cannot be resolved the catalog checks are skipped with a warning. `doctor --fix` restores a missing file from the cache and prunes its entry only when the catalog no longer provides it (`plan_missing`); a missing AGENTS.md is left to `update` (`MissingFix::LeaveToUpdate`), which recreates it, and without a resolved catalog the entry is kept. A provided language or agent file whose entry lacks an owner the catalog provides it for is reported as `Owners` (`missing_owners`), and `doctor --fix` adds them with `FileTracker::add_owners`; skill copies are left out because placement reconciles their owners, and integration and section files have no owners by design. Hints name the verb that fixes the case (`update`, `update --force`, `diff`, `templates --update`), never `init` for an installed workspace

### Template Layers

- A template system is a full catalog (`templates.yml`, its files and skills, optionally `agent-defaults.yml`). The baseline comes from `templates.uri` with optional `templates.ref`/`templates.path`, read from the same scope as the uri (`EffectiveConfig::baseline_source`; `--from` and `fallbackUri` use the uri alone); layers are configured as an ordered list under `templates.layers` (`LayerSpec { id, uri, ref, path }`, config keys `templates.layers.<id>.uri|ref|path`). Global layers come first, then workspace layers (`EffectiveConfig::layers` concatenates instead of shadowing); the same id in both scopes is an error
- Ids (`[a-z0-9_-]+`) are declared by the system author in `templates.yml` (`id:`), required for layers and checked against the configured id at fetch time; a baseline without one is `baseline`. Ids are for provenance, not namespacing: skill install slots are fixed by the agentskills.io name, so clashes are settled by precedence
- `template_layer::apply_layers`, called from `load_effective_catalogs` between the baseline load and overlays, is the only merge path. Rules, later wins: `main` replaced; `$instructions` fragments keyed by source path relative to their system; other files by target; keyed sections merged field by field; shared-list skills (top-level, languages, shared) settled globally by name so a name has one source; agent skill lists per agent; layer `agent-defaults.yml` entries by name. Every replacement is recorded in `TemplateSystems.overrides`
- Layer sources are rebased to absolute paths inside `layers/<id>/` (sibling of the baseline cache, `template_layer::layer_cache_dir`) with `utils::rebase_source`, shared with overlays. Layer file sources must be relative. URL skills of every system, the baseline included, are replaced by their cached copies at load time (`template_layer::resolve_url_skills`, one `skills/<name>` definition per discovered skill in the manifest's `url_skills`), before any name check, so identity is the discovered name everywhere (SPEC-05, SPEC-06). A strict load fails on a URL skill the cache does not hold; a lenient load skips it with a warning. The engine never downloads skills, and partial `update --skill` matches by name only (SPEC-26). `cache_url_skill` refuses a discovered name that already exists in the cache, and a repository-root `SKILL.md` is named from its frontmatter
- `fetch_catalog(&CatalogSource, dest)` fetches every system by its `SourceKind` (`SourceKind::of`, the only place a catalog URI is classified): git URLs (`git::is_git_url`) via the user's `git`, `http(s)` URLs ending in `.tar.gz`/`.tgz` as archives (`GitHub::download_archive`, extracted with `extract_tarball_gz`, one top-level directory), other `http(s)` URLs as GitHub tree URLs (one repository tarball, whose catalog directory is then copied like a local folder), everything else as a local folder. `CatalogSource::checked_kind` is the one check that a `ref` is only set on git sources and a `path` never on GitHub tree URLs; `fetch_catalog_into`, `CatalogFile::fetch` and `check_freshness` all match on its result, so a new source kind is one variant plus one arm in each. Local and archive sources record `content_hash`, git and GitHub sources a commit. URL skills are cached for every source kind, and each fetch writes `.slopctl-source.yml` (`SourceManifest`: uri, ref, path, commit, fetched, url_skills). The strict loader refuses an unfetched layer or one whose manifest no longer matches its config; the lenient loader warns and skips
- Provenance: `ResolvedFile.provenance.origin` comes from `EffectiveCatalogs::origin_of` (cache-path prefix; overlay files have none) and is stored as `FileMetadata.origin` by `FileTracker::record`, which every install site calls with the file's `Provenance`. AGENTS.md has no origin. `update` reports origin switches, `doctor` names orphans from systems not configured here, `remove --source <id>` removes a system's files
- Private layers belong in the global config; workspace config is committed, so workspace layers must be reachable by the whole team
- Layer test fixtures use the ids `fake-layer` and `bogus-layer`; integration tests keep the baseline at `<root>/templates` so layer caches stay per test

### Agent Overlays

- Users add agents without forking the template repo via `agents/<name>/agent.yml`, in the global slopctl config dir and in the workspace `.slopctl/agents/` (workspace wins on a name clash). `agent.yml` holds the `agent-defaults.yml` fields and the `templates.yml` agent sections (`instructions`, `prompts`, `skills`, `directories`) flattened side by side; unknown keys are rejected
- Overlays are add-only: a name that clashes with a shipped agent is a hard error. Sources must be relative to the agent directory (no absolute paths, `..`, or URLs) and are rewritten to absolute paths at load time (`std::path::absolute`, never `canonicalize`), so every existing `config_dir.join(source)` site works unchanged. Workspace overlays may only use `$workspace` targets and dirs
- `agent_overlay::load_effective_catalogs` is the single loader that merges the shipped `templates.yml`/`agent-defaults.yml` with overlays; commands must use it (or `load_effective_catalogs_lenient` where a missing shipped file is tolerated, i.e. `remove`, `status` detection, `agents --list`) instead of loading the shipped files directly. They take the global config directory as an argument; command code calls them through `TemplateManager::catalogs()`/`catalogs_lenient()`
- `src/template_engine/` is split by concern: `mod.rs` (`TemplateEngine`, `UpdateOptions`, `PartialSelectors`, re-exports), `resolve.rs` (resolved-file types, `resolve_all_files_with`, `build_target_content_map`, source lookup), `skills.rs` (the files of each placed skill copy and the `Resolution` run state; `src/placement.rs` decides which copies exist), `markers.rs` (template and changelog markers, `generate_fresh_main`). Methods one child calls on another are `pub(super)`; everything else stays private. The install half of `init` (preflight, writing, tracking) lives in `template_manager/init.rs` as `TemplateManager` methods next to `TemplateManager::init`; the engine only resolves
- File decisions are pure functions over pre-computed facts (`src/decision.rs`): `inspect_target` does the I/O once per target and returns a `TargetState` (`Missing`, `Directory`, `ChangelogProtected`, or `File(FileFacts { status, current, identical, adds_new_owners })`); `plan_install` (init preflight, with a `skill` flag) and `classify_refresh` (full update) map it to an action or a conflict. Removal uses the pure `keep_reason(status, force)`, AGENTS.md parts and changelog headers the pure `plan_part`, tracker migration `partition_legacy`. A new rule about which file gets copied, kept or skipped goes into these functions, never inline in an I/O loop, and their table tests list every `FileStatus` and flag combination exactly once (`decision/tests.rs` checks coverage and overlap of the rows). `resolve_all_files_with` reads no tracker: callers pass `UpdateOptions.installed_languages` and `installed_agents`
- `update` and `update --file`/`--skill` resolve through the same `resolve_workspace_sets(catalogs, tracker, lang, agent, partial)`: every installed language still in the catalog (or `--lang`) crossed with every installed agent still in the catalog (or `--agent`); partial mode passes its selectors. Files a full update leaves alone are collected in a `SkipReport` and printed once (`SkipReport::skip(bucket, path)`); AGENTS.md parts a sync keeps go into `SkipReport.sections`, which do not count as files; every "left alone" message goes through it, never a separate `ui.info` note
- A document is split at the changelog marker only with `template_engine::split_at_changelog`, which uses the same standalone-line rule as `file_contains_changelog_marker`; `join_at_changelog(head, log)` puts the halves back together
- The global config directory (`config.yml`, global layers, global agent overlays) is resolved once, in `TemplateManager::new` via `Config::get_global_dir(home, xdg_config)` (`XDG_CONFIG_HOME` or `~/.config/slopctl`), and stored as `TemplateManager.global_dir`. Everything else receives it as a parameter: `EffectiveConfig::load(global_dir, workspace)`, `Config::load_global(dir)`/`save_global(dir)`, `EffectiveConfig::configured_layers(global_dir, workspace)`. `None` means no global configuration; tests construct `TemplateManager { config_dir, global_dir: None }` (or a temp dir) so they never read the developer's real config. Never call `Config::get_global_dir` anywhere else
- The rule "an agent must be in both shipped catalogs" lives only on `EffectiveCatalogs` (`require_known_agent`, `require_agent_consistent`, `catalog_mismatches`). `init`/`update` hard-error on a mismatch with an `agents --update` hint, `templates --verify` reports it, and `remove` only warns so tracker records can still clean up. Overlay test fixtures use the artificial agent names `bogus`, `fake`, and `overlayfake`

### Security & Safety

- Never include API keys, tokens, or credentials in code
- Always require explicit human confirmation before commits
- Maintain conventional commit message standards
- Keep change history transparent through commit messages
- GitHub API access is unauthenticated (no tokens or credentials); unauthenticated limits apply (~60 REST requests/hour per IP, plus raw.githubusercontent.com throttling)
- Every GitHub request goes through a `github::GitHub` value: API base URL, raw-content base URL, the slopctl website base URL (`site_base`, where the starter archive lives; `starter::DefaultSource::uri` builds the archive URL from it), the `sleep` used for retries and throttling, the `now` clock, and the raw-download `throttle` state. Clones share the throttle; there is no process-wide static. The wait itself is the pure `throttle_delay(last, now)`. `TemplateManager` and `TemplateEngine` each own one; `GitHub::default()` targets the public hosts. Never hard-code a GitHub host outside `github.rs`, and never add test hooks or `#[cfg(test)]` switches to network code: tests use `test_support::mock_github(&server)` against a `mockito` server or `test_support::offline_github()`, which points at a closed local port so an accidental request fails immediately. Both test clients use a fixed clock and no waits
- Git template sources are cloned with the user's installed `git` (`src/git.rs`); authentication for private repositories is delegated to the user's SSH keys and credential helpers. slopctl never reads, stores, or passes credentials
- Template marker detection prevents accidental overwrites of user-customized files
- Dependency licenses: `accepted` in `about.toml` (MIT, Apache-2.0, BSD-3-Clause, Unicode-3.0, MPL-2.0) is the license policy for crates compiled into the binary, and the release fails on any other license. Adding a license there is a decision logged in `UPDATES.md`; never accept GPL, AGPL, or licenses with non-commercial or field-of-use limits. MPL-2.0 is accepted for unmodified crates only (`option-ext` via `dirs`)

### Testing

Tests never live in a production source file. Each module's tests are a child module in their own file: a source file declares `#[cfg(test)] mod tests;` as its last item, and the tests live in `src/<module>/tests.rs` (e.g. `src/file_tracker.rs` → `src/file_tracker/tests.rs`, `src/template_manager/remove.rs` → `src/template_manager/remove/tests.rs`, `src/template_manager/mod.rs` → `src/template_manager/tests.rs`). As child modules they keep access to private items through `use super::*;`, so nothing becomes public for testing. The crate root `lib.rs` would resolve `mod tests;` to `src/tests.rs`, so it uses `#[path = "lib/tests.rs"]`; `main.rs` has no tests of its own (the binary smoke test covers it). `src/cli.rs` uses `#[path = "cli/tests.rs"]` because `build.rs` also includes it through `#[path]`, where a plain `mod tests;` resolves to `src/tests.rs` and breaks `cargo fmt` (rustfmt resolves modules regardless of `cfg`)

- Unit tests: `src/<module>/tests.rs`, named `test_<scenario>_<expected_outcome>`
- Integration tests: cross-command scenarios live in `src/template_manager/tests/integration.rs`; the only top-level `tests/` file allowed is a small end-to-end smoke test that runs the compiled binary, because `main()` only executes there
- Test-only conveniences never live in production code: if only tests call a function, it moves to `src/test_support.rs` (e.g. the `RecordInstallation` extension trait for `FileTracker`) or is deleted with its tests
- Shared helpers for process-global state live in `src/test_support.rs` (`#[cfg(test)] mod test_support;` in `lib.rs`); never put test-only items (`#[cfg(test)]` functions, statics, or `#[cfg(test)]`/`#[cfg(not(test))]` switches) into production files
- The process working directory and home directory are read in exactly one place, `TemplateManager::new`. The working directory is stored as `TemplateManager.workspace`; every command, `TemplateEngine` (built with `TemplateEngine::new(&manager)`), and `app.rs` use that field. The home directory is used there only to derive the cache and config directories and is not stored. Never call `std::env::current_dir` or `dirs::home_dir` anywhere else
- The environment and the clock are injected the same way. `TemplateManager::new` is the only code that reads environment variables: it passes `XDG_CACHE_HOME` and `XDG_CONFIG_HOME` to `utils::global_cache_dir` and `Config::get_global_dir`, and keeps no lookup for later (the API-key lookup went with the LLM client in v27.0.0). `TemplateManager.now: fn() -> String` returns RFC 3339 timestamps for `FileTracker` (`installed_date`) and `fetch_catalog` (the manifest's `fetched`). Never call `std::env::var` or `chrono::Utc::now` anywhere else; `GitHub::default` holds `Instant::now`
- Tests never change the process working directory: they build the manager with `test_support::manager_in(config_dir, workspace)` (or `manager(config_dir)`, whose workspace is `<config_dir>/workspace`), and the fixtures (`IntegrationFixture`, `LayeredFixture`) own a temp workspace exposed by `workspace()`. Only the tests of `TemplateManager::new` itself touch the real cwd, under `crate::test_support::cwd_test_guard()`
- Output in tests: `manager_in` uses `test_support::silent_ui()`, so tests keep the terminal clean. To assert messages, `test_support::capture(&mut manager)` swaps in a recording sink and returns `Captured { out, err }`; `capturing_ui()` gives a bare sink for free functions and `app::run_with_manager`. `SharedBuffer::text()` returns the output without ANSI codes, `raw()` with them, and `take()` empties the buffer between commands
- Tests never set or remove environment variables: `TemplateManager::new` is the only reader, and its one test compares against the real environment without a lock. The test clock is `test_support::fixed_now`, which returns `FIXED_NOW`; tests that build a `FileTracker` directly pass it as the clock
- CI runs `cargo test --verbose` on Linux, macOS, and Windows (nightly toolchain)
- Coverage target: strict 100% of production code on all four metrics (functions, lines, regions, branches). Coverage suppressions (`#[coverage(off)]`, excluded lines or files other than test files) are never used; make code testable instead (inject dependencies; use mocks, stubs, and spies; test network code against a local mock HTTP server). 100% coverage is a hard quality gate: `scripts/coverage-gate.sh` runs `cargo llvm-cov --branch --summary-only --ignore-filename-regex '(/tests\.rs|/tests/|/test_support\.rs)$'` (the filter excludes test files only) and fails when any metric misses a single item. Every change must pass it before it is committed; the `Coverage Gate` job in `build.yml` and `release.yml` runs it on Linux, and pre-releases and releases depend on it. Never lower the gate, exclude files, or add suppressions to make it pass; add tests or restructure the code instead. Branchy code must not be generic over closures: every closure type creates its own monomorphized copy whose branches are counted separately, so take callbacks as `&mut dyn FnMut(..)` or `&dyn Fn(..)` (as `parts::Document::anchor` does); the same holds for generic types such as `LinePrompt`, which holds `Box<dyn BufRead>`/`Box<dyn Write>`. When an operation cannot fail in practice (serializing a map, listing directory entries after the directory opened), chain it with the next fallible step into one `io::Result` (`serde_yaml::to_string(..).map_err(io::Error::other).and_then(|yaml| fs::write(..))`, `utils::read_dir_entries`) so a single, testable failure covers the shared error path instead of leaving an unreachable one. Every `?` is a coverage region of its own that needs a failing test: chain the fallible steps of a function (`and_then`, `map`, `map_err(anyhow::Error::from)`) so they share one `?`, as `agents_md::plan_main` and `diff::collect_changes` do. Conditions that can never vary are removed, not tested around. A match guard on an or-pattern (`A | B if cond`) is counted once per alternative, so an alternative that cannot occur there leaves an uncovered branch; move it to an unguarded arm. Error paths that only a read-only file system or a dangling symlink can reach are tested on Unix only (`#[cfg(unix)]`, permissions restored before asserting); those tests do not hold when run as root
- Testing framework: Built-in Rust test harness with `assert!`, `assert_eq!`, `assert_ne!`
- Rust source tests must not use real-world coding-agent or programming-language fixture names. Use artificial agents `bogus` and `fake`; use artificial languages `Rust++` and `CppScript`. Real supported names belong only in shipped template/catalog data, not source fixtures.

### Documentation

- Code comments: `///` doc comments on all public APIs; `//` for non-obvious implementation details only
- API documentation: Generated via `cargo doc`; doc comment structure uses `# Arguments`, `# Errors`, `# Examples` sections
- README updates: Required when adding or changing CLI commands, flags, or user-visible behavior
- Behavioral spec: `docs/SPEC.md` is the reference for what every command and concept does. A change to behavior must update the spec in the same change. Known problems are tracked there as `SPEC-NN` issues with a severity and a proposed fix; mark an issue resolved in the spec when its fix ships, and never reuse an ID
- Terminology: the word "adopt" is retired because it meant three different things. Use **registration** for recording a file that already exists on disk in the tracker (today only `init` recording an untracked file that is byte-identical to its template), and **placement** for deciding which skill directories receive a copy of a skill (see the glossary in `docs/SPEC.md`)
- Changelog: Maintained in `UPDATES.md` at the repository root (append-only; see the `recent-updates` skill)
- Roadmap: `docs/ROADMAP.md` is the single list of planned and open work (open `SPEC-NN` issues grouped by track, feature decisions), each item pointing at the file that holds its detail. It never duplicates `UPDATES.md`; when an item ships, remove it from the roadmap. Track and item numbers stay fixed when an item is removed, because the changelog and this file refer to them. The finished refactoring (all seven phases, merged by v23.6.0) is documented in `docs/REFACTOR-PLAN.md`
- Retirement (decided 2026-12-22, shipped in v27.0.0): `merge`, `doctor --smart` and the model catalog (`model-defaults.yml`, `models`, `llm.rs`) are gone, replaced by deterministic AGENTS.md and changelog-header sync in `update` and a read-only `slopctl diff`. Through 27.x hidden `merge`/`models` subcommands and a hidden `doctor --smart` flag exit with `app::retired`, and retired config sections warn; phase 6 of `docs/MERGE-RETIREMENT-PLAN.md` (v28.0.0) removes both. slopctl calls no LLM and reads no API key; do not bring either back without a decision with the user

<!-- {languages} -->

## Rust Coding Standards

Load the `rust-coding-conventions` skill before writing, reviewing, or refactoring Rust code.
Load the `rust-build-commands` skill when building or running the project.

### Rust Coding Conventions

**General Principles:**

- Follow standard Rust conventions (use `rustfmt` and `clippy`)
- Use idiomatic Rust patterns throughout
- Prefer `Result<T, E>` for error handling over panics
- Apply RAII principles through Rust's ownership system
- Use const-correctness via immutable references (`&`)
- Write self-documenting code with clear naming and structure
- Leverage the type system for compile-time safety
- Keep functions focused and modular
- **DRY (Don't Repeat Yourself)**: Extract shared logic into functions, traits, or structs. When the same pattern appears in 2+ places, factor it out. Use parameter structs (e.g. `UpdateOptions`) to aggregate related arguments rather than passing many individual parameters. Prefer a single source of truth for data (e.g. `agent_defaults.rs` for agent path conventions rather than duplicating paths in config and code).

**Error Handling:**

- Use `Result<T, E>` for all fallible operations
- Use `anyhow` crate for error handling; re-export from `lib.rs`:

  ```rust
  pub use anyhow::Result;
  ```

- Use `anyhow!()` macro for constructing errors:

  ```rust
  Err(anyhow!("Config file not found"))
  Err(anyhow!("Failed to download {}: {}", url, e))
  ```

- Use `?` operator for error propagation
- Avoid `.unwrap()` in library code; only use in application entry points after proper error handling
- Use `.ok_or_else()` or `.ok_or()` to convert `Option` to `Result` with meaningful error messages
- Never panic in library code unless documenting preconditions with `#[panic]` doc comments
- Use the `require!` macro for precondition checks with early return:

  ```rust
  require!(config_file.exists() == true, Err(anyhow!("Config not found")));
  require!(name.is_empty() == false, None);
  require!(count > 0, Ok(()));
  ```

  - Syntax: `require!(condition, return_expression)`
  - Returns the expression when the condition is **false**
  - Works with any return type: `Result`, `Option`, or bare values
  - Use `require!` only for precondition checks at the **top of a function** (before any real work), mimicking design-by-contract
  - Do NOT use `require!` for conditional logic deep inside function bodies; those should remain as regular `if` blocks

**Comparison and Conditional Expressions:**

- Always use explicit boolean comparisons for clarity and consistency
- Use `== true` and `== false` instead of bare conditionals or negation
- Examples:
  - ✅ Correct: `if condition == true`, `if value == false`
  - ❌ Incorrect: `if condition`, `if !value`
- Exception: Direct variable tests in control flow are allowed when clearly intentional
- Apply to all boolean comparisons including `Option` and `Result` checks
- Use explicit comparisons with `None`: `if option_value.is_none() == true` or `if option_value == None`
- Allow clippy warnings for explicit boolean comparisons with project-level configuration

**Loop Flow Control:**

- Avoid `if condition { continue; }` guards at the top of loop bodies; they add visual noise especially with `AlwaysNextLine` brace style
- Instead, combine guard conditions with the subsequent logic using `&&`, `if/else if/else` chains, or let-chains
- Examples:
  - ❌ Incorrect:

    ```rust
    for entry in &files
    {
        if entry.is_skippable() == true
        {
            continue;
        }
        if let Some(value) = entry.process()
        {
            handle(value);
        }
    }
    ```

  - ✅ Correct:

    ```rust
    for entry in &files
    {
        if entry.is_skippable() == false &&
            let Some(value) = entry.process()
        {
            handle(value);
        }
    }
    ```

- For multi-branch dispatch, use `if/else if/else` instead of `continue` to skip to the next branch
- Exception: `continue` inside `match` error arms (log-and-skip) is acceptable since it serves as early return from an error handler, not a guard

**Module Organization:**

- Use module structure to organize code by functionality
- One public struct or major component per file
- Related utility functions in dedicated `utils.rs`
- Module declaration order in `lib.rs`:
  1. Private module declarations (`mod`)
  2. Public re-exports (`pub use`)
  3. Type aliases
- Example:

  ```rust
  mod template_manager;
  mod utils;

  pub use anyhow::Result;
  pub use template_manager::TemplateManager;
  pub use utils::copy_dir_all;
  ```

**Functions and Methods:**

- Document all public APIs with doc comments (`///`)
- Use doc comment structure:
  - Brief one-line description (no explicit `# Description` header)
  - Longer explanation if needed (separated by blank line)
  - `# Arguments` section for parameters
  - `# Returns` section for return values (when non-obvious)
  - `# Errors` section for fallible functions
  - `# Examples` section when helpful
  - `# Panics` section if function can panic
- Example:

  ```rust
  /// Creates a new TemplateManager instance
  ///
  /// Initializes paths to local data and cache directories using the `dirs` crate.
  /// Templates are stored in the local data directory and backups in the cache directory.
  ///
  /// # Errors
  ///
  /// Returns an error if the local data directory cannot be determined
  pub fn new() -> Result<Self>
  ```

- Pass by reference (`&`) for complex types, by value for `Copy` types
- Use immutable references (`&`) unless mutation is required (`&mut`)
- Keep function signatures on one line when under max width (187 chars)
- Private helper functions should have single-line doc comments when logic is non-trivial

**Structs and Types:**

- Use clear, descriptive names for all types
- Define fields in logical grouping order
- Document struct purpose and usage with doc comments
- Example:

  ```rust
  /// Manages template files for coding agent instructions
  ///
  /// The `TemplateManager` handles all operations related to template storage,
  /// verification, backup, and synchronization. Templates are stored in the
  /// local data directory and backed up to the cache directory before modifications.
  pub struct TemplateManager
  {
      config_dir: PathBuf,
      cache_dir:  PathBuf
  }
  ```

- Use `#[derive]` for common traits when appropriate
- Implement `Default` for structs with sensible defaults
- Group related structs together in the same file when tightly coupled
- Never wrap collection types in `Option`; use empty collections instead:
  - ❌ `Option<Vec<T>>`, `Option<HashMap<K,V>>` — creates redundant states (`None` vs empty)
  - ✅ `Vec<T>`, `HashMap<K,V>` — empty collection represents absence
  - For serde: use `#[serde(default, skip_serializing_if = "Vec::is_empty")]` or `"HashMap::is_empty"`
  - `Option` is appropriate for non-collection types where the default/zero value differs from absence (e.g., `Option<Config>`)
- When exposing an internal `Vec<T>` via a getter, return `&[T]` (slice) not `&Vec<T>`

**Naming Conventions:**

- Types (structs, enums, traits): Upper PascalCase (e.g., `TemplateManager`, `FileMapping`, `Result`)
- Functions/methods: snake_case (e.g., `download_file`, `create_backup`, `load_template_config`)
- Variables and function parameters: snake_case (e.g., `config_dir`, `source_path`, `file_name`)
- Constants: UPPER_SNAKE_CASE (e.g., `MAX_WIDTH`, `DEFAULT_TIMEOUT`)
- Type parameters: Single uppercase letter or PascalCase (e.g., `T`, `E`, `Error`)
- Lifetimes: Short lowercase names (e.g., `'a`, `'static`)
- Module names: snake_case (e.g., `template_manager`, `utils`)

**Enums and Pattern Matching:**

- Use descriptive variant names in PascalCase
- Derive common traits when appropriate
- Use `#[derive(Debug)]` for all types when possible for better error messages
- Use exhaustive pattern matching; avoid `_ =>` catch-alls when possible
- Use `if let` for single-pattern matching
- Use `match` for multiple patterns or when you need exhaustiveness checking
- Use `let...else` for early returns with single pattern:

  ```rust
  let Some(value) = option else {
      return Err("Missing value".into());
  };
  ```

- Prefer `Option<T>` over sentinel enum variants. Do not add `Invalid`, `Unknown`, or `None` variants to an enum solely to avoid wrapping it in `Option`. `Option<T>` is niche-optimized (zero runtime cost for most enums) and forces callers to handle absence at compile time, whereas sentinel variants move that guarantee to a runtime convention and pollute every match site with a defensive arm.
  - ❌ Incorrect: `enum Color { Invalid, Red, Green, Blue }` returned from a parser
  - ✅ Correct: `enum Color { Red, Green, Blue }` with `Option<Color>` at the boundary
  - Exception: when "unknown" is a meaningful domain state — e.g. forward-compatible protocol parsing where unrecognized variants must round-trip — model it explicitly (`HttpVersion::Unknown(String)`). This is "modeling the domain accurately," not "avoiding `Option`."

**CLI Design with clap:**

- Use clap's derive API for argument parsing
- Define main CLI struct with `#[derive(Parser)]`
- Use `#[derive(Subcommand)]` for command structure
- Add helpful descriptions with `#[command]` attributes
- Example:

  ```rust
  #[derive(Parser)]
  #[command(name = "my-app")]
  #[command(about = "A manager for coding agent instruction files", long_about = None)]
  struct Cli
  {
      #[command(subcommand)]
      command: Commands
  }
  ```

- Use clear, descriptive field names that match CLI conventions
- Provide defaults with `#[arg(default_value = "...")]`
- Add documentation comments to show in `--help` output

**Formatting Configuration (.rustfmt.toml):**

- This repo's root `.rustfmt.toml` is dogfooded from `starter/templates/rust-format-instructions.toml` — the same file slopctl installs as `.rustfmt.toml` into every downstream workspace that adds Rust language support. The two must stay byte-identical, so this repo's `cargo fmt --check` exercises exactly the config users receive. Editing only the local copy makes the tracker report it as `Modified`: `slopctl update` keeps it and points to `slopctl diff`, and the change never reaches users; editing only the template ships a config this codebase never formatted with. Change both in the same commit and check by hand (nothing enforces it)
- Do NOT add `required_version` (or other CI-environment-specific settings) to either copy — a hardcoded version pin breaks `cargo fmt` for any downstream user whose local rustfmt doesn't match exactly, since they don't get this repo's `rust-toolchain.toml`. Version consistency for this repo's own CI is handled entirely by the toolchain pin (see "Toolchain Pinning" above)
- Key formatting rules:
  - `max_width = 187` - Allow longer lines for readability
  - `brace_style = "AlwaysNextLine"` - Opening braces on new line
  - `control_brace_style = "AlwaysNextLine"` - Consistent brace placement
  - `trailing_comma = "Never"` - No trailing commas
  - `edition = "2024"` - Use latest Rust edition
  - `tab_spaces = 4` - Standard indentation
  - `imports_granularity = "Crate"` - Group imports by crate
  - `group_imports = "StdExternalCrate"` - Organize imports logically
- Run `cargo fmt` before committing code
- Configure editor to format on save

**Imports and Dependencies:**

- Group imports in order:
  1. Standard library (`std::`)
  2. External crates (alphabetically)
  3. Project modules (`crate::`)
- Use explicit imports over glob imports
- Example:

  ```rust
  use std::{
      fs,
      io::{self, Write},
      path::{Path, PathBuf}
  };

  use chrono::{DateTime, Utc};
  use owo_colors::OwoColorize;
  use serde::{Deserialize, Serialize};

  use crate::{Result, utils::copy_dir_all};
  ```

- Re-export commonly used items from `lib.rs` for convenience

**Conditional Compilation and Features:**

- Use feature flags for optional functionality
- Document feature requirements in doc comments
- Use `#[cfg(feature = "...")]` for conditional code
- Specify features in `Cargo.toml` dependencies when needed:

  ```toml
  reqwest = { version = "0.12", features = ["blocking", "json"] }
  ```

**Testing:**

- Put unit tests in a child module in its own file: declare `#[cfg(test)] mod tests;` in the source file and write the tests in `src/<module>/tests.rs` (see "Testing" above)
- Name test functions descriptively: `test_<scenario>_<expected_outcome>`
- Use `assert!`, `assert_eq!`, `assert_ne!` macros
- Test both success and error cases
- Example:

  ```rust
  // src/github.rs (last item)
  #[cfg(test)]
  mod tests;
  ```

  ```rust
  // src/github/tests.rs
  use super::*;

  #[test]
  fn test_parse_github_url_valid()
  {
      // Test implementation
  }
  ```

**Comments and Documentation:**

- Use `///` for public API documentation (appears in generated docs)
- Use `//!` for module-level documentation at file top
- Use `//` for implementation comments and explanations
- Document the "why" not the "what" in implementation comments
- Keep comments up-to-date with code changes
- Use full sentences with proper punctuation in doc comments
- Example:

  ```rust
  //! Template management functionality for my-app

  /// Creates a timestamped backup of a directory
  ///
  /// Backups are stored in the cache directory with timestamp: `backups/YYYY-MM-DD_HH_MM_SS/`
  fn create_backup(&self, source_dir: &Path) -> Result<()>
  {
      // Skip backup if source doesn't exist
      if source_dir.exists() == false
      {
          return Ok(());
      }
      // ... rest of implementation
  }
  ```

**Linting Configuration:**

- Allow specific clippy lints when project style differs from defaults
- Prefer crate-level attributes when project style intentionally differs from clippy defaults:

  ```rust
  #![allow(clippy::bool_comparison)]
  ```

- Avoid package-level `[lints.clippy]` in `Cargo.toml` for now because the editor TOML schema flags it even though Cargo accepts it
- Document reasoning for lint exceptions

**File Organization:**

- Entry point: `src/main.rs` (minimal, delegates to library)
- Library API: `src/lib.rs` (public interface)
- Implementation: Feature modules in `src/`
- Keep `main.rs` focused on CLI handling and error reporting
- Put business logic in library modules for reusability
- Example structure:

  ```text
  src/
  ├── main.rs              # CLI entry point
  ├── lib.rs               # Public API
  ├── template_manager.rs  # Core functionality
  └── utils.rs             # Shared utilities
  ```

**Best Practices:**

- Use `std::env::current_dir()` over hardcoding paths
- Use `Path` and `PathBuf` for filesystem paths
- Use `Path::starts_with()` for path prefix/subpath checks; avoid string-based path comparison (e.g. `path.starts_with("foo/")`) to ensure cross-platform behavior (Windows uses `\`, Unix uses `/`)
- When resolving placeholders in paths (e.g. `$workspace/AGENTS.md`), use `Path::join()` with the suffix instead of string replace; string replace can produce mixed separators on Windows
- Leverage `std::io::Write` trait for flushing output buffers
- Use `owo-colors` or similar crate for terminal output styling
- Use platform-appropriate paths via `dirs` crate (prefer over `$HOME` env var)
- Implement `flush()` when printing without newline for immediate output:

  ```rust
  print!("{} Processing... ", "→".blue());
  io::stdout().flush()?;
  ```

- Use early returns to reduce nesting depth
- Prefer iterators and functional patterns over loops when clear

**Error Messages:**

- In this repository, print through `ui::Ui` (see Development Guidelines); the `println!` examples below show the message format only

- Use colored output for user-facing messages (owo-colors)
- Format: `"{} {}", symbol.color(), message.color()`
- Symbols: `✓` (success/green), `✗` (error/red), `→` (info/blue), `!` (warning/yellow), `?` (prompt/yellow)
- Provide actionable error messages
- Include file paths and operation details in errors
- Example:

  ```rust
  println!("{} Creating backup in {}", "→".blue(), backup_dir.display().to_string().yellow());
  eprintln!("{} Failed to download {}: {}", "✗".red(), url, error.to_string().red());
  ```

**Version and Edition:**

- Use Rust 2024 edition for latest language features
- Specify in `Cargo.toml`:

  ```toml
  [package]
  edition = "2024"
  ```

- Keep dependencies up-to-date but specify versions explicitly
- Use semantic versioning in package version

**Code Review Checklist:**

- [ ] All public APIs have doc comments
- [ ] Error handling uses `Result` consistently
- [ ] No `.unwrap()` calls in library code
- [ ] Explicit boolean comparisons used throughout
- [ ] Code formatted with `cargo fmt`
- [ ] No clippy warnings (or explicitly allowed with reasoning)
- [ ] Tests pass with `cargo test`
- [ ] Code builds in both debug and release modes
- [ ] Imports organized and minimal
- [ ] Functions are focused and modular

## Build Commands

### Setup

```bash
# Install Rust toolchain (if not already installed)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Update Rust to latest stable version
rustup update

# Install additional components (optional)
rustup component add rustfmt clippy
```

### Development

```bash
# Build the project (debug - use during development)
cargo build

# Run the application
cargo run

# Run with arguments
cargo run -- [args]

# Check code without building (faster than build)
cargo check

# Run tests
cargo test

# Run tests with output
cargo test -- --nocapture

# Run specific test
cargo test test_name

# Format code
cargo fmt

# Run clippy linter
cargo clippy

# Run clippy with all warnings
cargo clippy -- -W clippy::all

# Coverage quality gate: fails unless functions, lines, regions and branches are all at 100%
scripts/coverage-gate.sh
```

### Build & Deploy

```bash
# Build for release (optimized - use for final testing/deployment only)
cargo build --release

# Run release build
cargo run --release

# Build with verbose output
cargo build --verbose

# Clean build artifacts
cargo clean
```

### Documentation

```bash
# Generate and open project documentation
cargo doc --open

# Generate documentation for dependencies too
cargo doc --no-deps --open
```

### Dependency Management

```bash
# Update dependencies to latest compatible versions
cargo update

# Add a new dependency
cargo add <crate_name>

# Check for outdated dependencies (requires cargo-outdated)
cargo outdated

# Audit dependencies for security vulnerabilities (requires cargo-audit)
cargo audit
```

**Important**: Always use debug builds (`cargo build`) during development. Debug builds compile faster and include debugging symbols. Only use release builds (`cargo build --release`) for final testing or deployment.

<!-- {integration} -->

## Semantic Versioning Protocol

**AUTOMATICALLY track version changes using semantic versioning (SemVer) in Cargo.toml.**

Automatically bump the project version after every code change and include it in the same commit. Load the `semantic-versioning` skill for the full PATCH/MINOR/MAJOR decision rules.

The current version is defined in `Cargo.toml` under `[package]` section as `version = "X.Y.Z"`.

### Version Format: MAJOR.MINOR.PATCH

**When to increment:**

1. **PATCH version** (X.Y.Z → X.Y.Z+1)
   - Bug fixes and minor corrections
   - Performance improvements without API changes
   - Documentation updates
   - Internal refactoring that doesn't affect public API
   - Example: `1.0.0` → `1.0.1`

2. **MINOR version** (X.Y.Z → X.Y+1.0)
   - New features added
   - New CLI commands or options
   - New functionality that maintains backward compatibility
   - Example: `1.0.1` → `1.1.0`

3. **MAJOR version** (X.Y.Z → X+1.0.0)
   - Breaking changes to public API
   - Removal of features or commands
   - Changes that require user action or code updates
   - Incompatible CLI changes
   - Example: `1.1.0` → `2.0.0`

### Process

After making ANY code changes:

1. Determine the type of change (fix, feature, or breaking change)
2. Update the version in `Cargo.toml` accordingly
3. Include the version change in the same commit as the code change
4. Mention version bump in commit message footer if significant
5. Load the `semantic-versioning` skill for the full PATCH/MINOR/MAJOR decision rules

**Note:** Version changes should be included in the commit with the actual code changes, not as a separate commit.

## Commit Protocol (CRITICAL)

- **NEVER commit automatically** — always wait for explicit user confirmation
- Stage changes, write a conventional commits message (max 50-char subject, 72-char body lines), then commit
- Load the `git-workflow` skill for the full message format, character limits, and examples before committing
- **No co-authorship by coding agents**: never add `Co-Authored-By` trailers, `Generated with` footers, or any other attribution naming an AI coding agent to commit messages

Whenever asked to commit changes:

- Stage the changes
- Write a detailed but concise commit message using conventional commits format
- Commit the changes

This is **CRITICAL**!

## **Commit Message Guidelines - CRITICAL**

Follow these rules to prevent VSCode terminal crashes and ensure clean git history:

**Message Format (Conventional Commits):**

```text
<type>(<scope>): <subject>

<body>

<footer>
```

**Character Limits:**

- **Subject line**: Maximum 50 characters (strict limit)
- **Body lines**: Wrap at 72 characters maximum
- **Total message**: Keep under 500 characters total
- **Blank line**: Always add blank line between subject and body

**Subject Line Rules:**

- Use conventional commit types: `feat`, `fix`, `docs`, `style`, `refactor`, `test`, `chore`, `build`, `ci`, `perf`
- Scope is optional but recommended: `feat(api):`, `fix(build):`, `docs(readme):`
- Use imperative mood: "add feature" not "added feature"
- No period at end of subject line
- Keep concise and descriptive

**Body Rules (if needed):**

- Add blank line after subject before body
- Wrap each line at 72 characters maximum
- Explain what and why, not how
- Use bullet points (`-`) for all body items with lowercase text after bullet
- Keep it concise

**Special Character Safety:**

- Avoid nested quotes or complex quoting
- Avoid special shell characters: `$`, `` ` ``, `!`, `\`, `|`, `&`, `;`
- Use simple punctuation only
- No emoji or unicode characters

**Best Practices:**

- **Break up large commits**: Split into smaller, focused commits with shorter messages
- **One concern per commit**: Each commit should address one specific change
- **Test before committing**: Ensure code builds and works
- **Reference issues**: Use `#123` format in footer if applicable

**Examples:**

Good:

```text
feat(api): add KStringTrim function

- add trimming function to remove whitespace from
  both ends of string
- supports all encodings
```

Good (short):

```text
fix(build): correct static library output name
```

Bad (too long):

```text
feat(api): add a new comprehensive string trimming function that handles all edge cases including UTF-8, UTF-16LE, UTF-16BE, and ANSI encodings with proper boundary checking and memory management
```

Bad (special characters):

```text
fix: update `KString` with "nested 'quotes'" & $special chars!
```

## GitHub Workflow

Load the `github-workflow` skill before any GitHub interaction or when setting
up or reviewing GitHub Actions builds and releases. Use the GitHub CLI (`gh`)
exclusively for GitHub operations, including `gh api` when needed. Use Git
for local repository work. Derive checks, build steps and release files
from each project's own requirements.

## Shell & Platform Guidelines

Development happens on **macOS, Linux, and Windows**. AI agents must detect the current platform and use the shell native to it:

- **macOS / Linux:** zsh or bash (POSIX syntax)
- **Windows:** PowerShell

Never emit syntax for the wrong shell; the sections below define the rules per platform.

### macOS / Linux Shell Syntax (zsh / bash)

- Standard POSIX constructs are available: `&&` chaining, `$(command)` substitution, heredocs
- For multi-line git commit bodies, put the subject in the first `-m` and the entire body in a second `-m` using ANSI-C quoting (`$'- bullet one\n- bullet two'`), or write the message to a file and use `git commit -F <file>`
- Escape character is backslash (`\`); prefer single quotes for literal strings
- Prefer platform-appropriate paths via the `dirs` crate in Rust code rather than assuming `$HOME` layout

### Windows Shell Syntax (PowerShell)

- **Never use bash-specific constructs**: heredocs (`<<'EOF'`), `$(command)` substitution, `&&` chaining (PowerShell 7+ supports `&&` but avoid for safety)
- **Use PowerShell here-strings** for multi-line text:

  ```powershell
  @"
  multi-line
  string
  "@
  ```

- **Single `-m` flag for the body of git commits**: each `-m` creates a separate paragraph with a blank line between it and the next, which breaks bullet lists. Put the subject in the first `-m` and the entire body (with embedded newlines) in a second `-m` using a PowerShell here-string, or write the message to a file and use `git commit -F <file>`:

  ```powershell
  git commit -m "subject line" -m @"
  - body point one
  - body point two
  "@
  ```

- **Use semicolons** (`;`) to chain commands, not `&&`
- **Escape rules differ**: PowerShell uses backtick (`` ` ``) as escape character, not backslash

### Cross-Platform Path Handling

- Windows uses backslash (`\`) as path separator; forward slash (`/`) works in most contexts but not all
- Absolute paths require a drive letter (`C:\path`); a bare `/path` is relative to the current drive root, not an absolute path
- Use `Path::join()` and `Path::is_absolute()` in Rust code; never assume `/` prefixed paths are absolute
- In tests, use `#[cfg(windows)]` / `#[cfg(not(windows))]` when asserting platform-specific path behavior

### Line Endings

- Repository uses `.gitattributes` to enforce LF for Rust source files (`*.rs`)
- Be aware of CRLF vs LF differences when comparing file content or hashes
