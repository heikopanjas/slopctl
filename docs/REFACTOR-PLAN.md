# Refactor plan: testability, DRY, and compactness

**Status:** completed 2026-11-26 (v23.6.0); proposed 2026-11-19 (v23.4.8). Each phase was ticked when its branch merged into `develop`; items a phase skipped on purpose are listed in its `UPDATES.md` entry.

## Context

A full read of the ~11.6k production lines (32 files) found three kinds of debt:

- **Duplication.** The same logic is written out by hand in several places: `Config` keeps five parallel tables over the same ten keys; every `(lang, agent, category, origin)` provenance quartet is declared and copied field by field in four types; `FileTracker` implements every owner operation twice (lang/agent); `TemplateEngine::resolve_placeholder` is a copy of `agent_defaults::resolve_placeholder_path`; skill-list/file-mapping walks over `TemplateConfig` are hand-written 7+ times; ~370 inline `"→".blue()`-style print statements with no helpers; "Dry run complete" appears 8 times; `load_effective_catalogs(&self.config_dir, self.global_dir.as_deref(), ws)` 25 times; `try_migrate_tracker` + `FileTracker::new` preamble 9 times.
- **Testability.** Output goes straight to stdout, so the 728 tests can only assert side effects, never messages. Env vars are read inside `llm.rs`, `config.rs`, `utils.rs` (54 `unsafe env::set_var/remove_var` in tests plus a global `ENV_LOCK`). The GitHub throttle uses a process-wide static and the wall clock. Decision logic (which file gets copied/skipped/refreshed) is inlined inside I/O loops in `preflight_installation` (120 lines), `update_full` (250), `update_partial` (178), `merge` (270), `resolve_all_files_with` (198), so every branch needs a filesystem fixture.
- **Structure.** `template_engine.rs` (1477 lines) mixes resolution, skill placement, marker handling and the init executor. `update.rs` is the `init` command and `partial_update.rs` is the `update` command. `agents.rs`/`models.rs`/`catalog_file.rs` are one component split in three. `smart.rs` has one consumer (`doctor`). `lib.rs` re-exports ~25 items nothing in production uses through the crate root, which hides dead code (`github::repo_relative_template_path`, `TemplateManager::verify(&str)`, `TemplateEngine::config_dir()` are test-only).

Decisions taken: do all three areas, phased; inject an output writer plus a `ui` helper module; shrink the public API to `pub(crate)`.

Hard constraints (AGENTS.md): 100% coverage on all four metrics, no suppressions, `scripts/coverage-gate.sh` must pass before every commit; branchy code never generic over closures; `cargo fmt`/`clippy`/`test` clean; version bump in `Cargo.toml` per change; `docs/SPEC.md` + README only when behavior changes (these phases are behavior-preserving except where noted); AGENTS.md + `UPDATES.md` entries for every convention change; no automatic commits.

## Phasing

Each phase is one `feature/<name>` branch off `develop`, merged with `--no-ff` once the gate passes. Phases are ordered so later ones touch code that is already smaller and testable. Each phase is a PATCH bump (internal refactor) unless noted.

| Done | # | Branch | Theme | Est. net lines |
| --- | --- | --- | --- | --- |
| [x] | 1 | `feature/output-sink` | `Ui` sink + helpers, warnings as data | −150 |
| [x] | 2 | `feature/env-and-clock-injection` | env/clock/throttle injection | −60 test lines, +small |
| [x] | 3 | `feature/dry-core` | Config tables, Provenance, Owner enum, placeholder, utils helpers | −400 |
| [x] | 4 | `feature/dry-commands` | catalog walks, scope/session helpers, skip reports, remove/verify/doctor dedup | −300 |
| [x] | 5 | `feature/pure-decisions` | pure plan/classify tables for init, update, merge, remove | neutral, +tests |
| [x] | 6 | `feature/engine-split` | `template_engine/` submodules, init executor to `template_manager/init.rs` | neutral |
| [x] | 7 | `feature/module-compaction` | defaults module, smart→doctor, download_manager→fetch, rename update/partial_update, pub(crate) API | −100 |

Line references below are against v23.4.8 (`develop` at `82c8b45`) and drift as phases land.

---

## Phase 1 — Output sink and `ui` helpers (`feature/output-sink`)

Goal: every user-facing line goes through one injectable sink; tests can assert messages.

Design:

- New `src/ui.rs` (+ `src/ui/tests.rs`), `pub mod ui` until Phase 7 scopes it:

  ```rust
  #[derive(Clone)] pub struct Ui { out: Rc<RefCell<Box<dyn Write>>>, err: Rc<RefCell<Box<dyn Write>>> }
  #[derive(Clone, Copy)] pub enum Mark { Info, Ok, Warn, Fail, Skip, Create, Overwrite, Delete }
  // render(): Info "→".blue(), Ok "✓".green(), Warn "!".yellow(), Fail "✗".red(), Skip "○".yellow(),
  //           Create "●".green(), Overwrite "●".yellow(), Delete "●".red()
  ```

  - Constructors: `Ui::new(out, err)`, `Ui::stdio()` (called only from `app::run_from_args`).
  - stdout, one line each, all `&self`, all take `&str` (formatting and content colors stay at the call site): `line`, `blank`, `info` (→), `ok` (✓), `warn` (!), `fail` (✗), `item(Mark, &str)` (two-space indented list entry), `dry_run_complete()` (8 sites), `cancelled()` (3 sites, unified on `✗` red).
  - one-line progress: `progress(&str)` (no newline, flushed), `done(bool)` (✓/✗ + newline), `write(&str)` (raw, for merge's `\r` streaming).
  - stderr: `error` (✗), `hint` (→), `warnings(&[String])` (! per entry).
  - `stdout() -> RefMut<Box<dyn Write>>` only for `clap_complete::generate`; never hold it across another `ui` call (RefCell).
  - One private `emit(stream, text, flush)` is the single place that swallows `io::Error` (`let _ =`); call sites have no `Result`, no branches. Fixes the broken-pipe panic on `slopctl status | head` as a side effect.
  - Icons used fewer than three times (`"○".blue()`, `"•".blue()`, `"→".yellow()`, `"!".red()`) stay inline via `ui.line`.
- `TemplateManager` gains `pub(crate) ui: Ui`; `TemplateManager::new(ui: Ui)`. `TemplateEngine` and `DownloadManager` carry a `ui: Ui` clone, exactly as they carry a `GitHub` clone (no lifetimes; `Box<dyn Write>` is `'static`, do not copy `LinePrompt<'a>`'s `+ 'a`).
- Free functions that print progress mid-work take `ui: &Ui`: `fetch_catalog`, `fetch_catalog_into`, `copy_validated_catalog`, `CatalogFile::{install,verify,check}`, `DownloadManager::new(config_dir, github, ui)`.
- Loader warnings become data (text unchanged): `TemplateSystems.warnings: Vec<String>` (`template_layer.rs:222`; `..Default::default()` at :195 covers the field), `EffectiveCatalogs.warnings` (`agent_overlay.rs:116` `unwrap_or_else` becomes a `match` yielding `(layers, warnings)`; the four lenient callers `list.rs:25`, `agents.rs:46`, `remove.rs:190,576` add `self.ui.warnings(&catalogs.warnings)`), `FileTracker.warnings` filled at `file_tracker.rs:255` plus `FileTracker::open(workspace, ui: &Ui)` = `new` + `ui.warnings(..)` used at the 12 `FileTracker::new` sites (including the lenient read at `template_engine.rs:812`). `save()` at `file_tracker.rs:566` drops the "Backed up unreadable tracker" line; the load warning already names the backup. **This is the one intentional output change; note it in SPEC/UPDATES.**
- `app.rs`: `run_from_args` → `run_with_manager(args, make_manager: &dyn Fn(Ui) -> Result<TemplateManager>, ui: Ui)`; `report(result, &Ui)` prints via `ui.error`; `run(cli, manager, prompt)` drops `completions_out` (`generate(.., &mut *manager.ui.stdout())`); usage errors use `manager.ui.error`/`hint` then `Err(Reported.into())` as now. Clap's `e.print()` stays on clap's streams. `main.rs` unchanged.
- `LinePrompt` keeps its own `Box::new(io::stdout())` (both share Rust's global `Stdout` buffer and flush before reading, so ordering holds). Tests that want the question in the transcript pass `captured.out.clone()` as the prompt's writer.
- `test_support.rs`: `SharedBuffer(Rc<RefCell<Vec<u8>>>)` (`Clone + Write`, `text()` strips ANSI), `Captured { out, err }`, `capturing_ui() -> (Ui, Captured)`, `capture(&mut manager) -> Captured` (swaps in a capturing `Ui`), `silent_ui()` (`io::sink()` both streams; `manager_in` uses it so libtest's terminal stays clean, since libtest only captures the print macros), `strip_ansi`. `app/tests.rs` factory closures become `&|ui| Ok(TemplateManager { ui, ..temp_manager(&dir) })`; `template_manager/tests.rs:154,176` pass `silent_ui()`.
- Color: owo-colors 4.1 with no `supports-colors` feature emits ANSI unconditionally; keep it that way (the `if_supports_color` closure form is generic per site, against the coverage rule). `Mark::render` is the single place a future `NO_COLOR` switch would plug in.
- `Rc<RefCell>` makes the manager `!Send`; nothing in `src/` spawns threads. `Arc<Mutex>` is the drop-in if that changes.

Migration order (tree compiles and gate passes at every step; `println!` and `ui` coexist in different files until step 8):

1. `ui.rs` + tests (every method; `Mark::render` over all variants; `done(true/false)`; a `FailingWriter` proving `emit` swallows errors; `stdout()` round trip), `ui` field + `new(ui)`, `test_support` helpers, `app.rs` wiring (`run_with_manager`, `report`, usage errors, completions). New tests: `test_report_prints_unreported_errors_to_stderr`, `test_usage_error_hints_go_to_stderr`, `test_completions_write_to_the_ui_stdout`.
2. Fetch path: `template_manager/mod.rs`, `catalog_file.rs`, `download_manager.rs`, `agents.rs`, `models.rs`, `update.rs`. Assertion: `templates --update` from a local dir prints "Copied N template file(s)".
3. Loaders as data: `template_layer.rs`, `agent_overlay.rs`, `file_tracker.rs` (+ `open`, drop the save line), the four lenient sites, the 12 tracker sites. Existing lenient/broken-tracker tests assert the warning vectors directly.
4. `template_engine.rs` (33 sites; `.map(|()| println!(..))` at :1107 becomes `.map(|()| self.ui.item(Mark::Ok, ..))`; :536-549 becomes `progress`/`done`). Assertion: `init --lang Rust++` prints "Templates updated successfully".
5. `partial_update.rs`, `remove.rs` (`report_*` free functions take `ui: &Ui`). Assertions: `update --dry-run` "Files that would be refreshed"; `remove --purge --dry-run` "Dry run complete"; `remove` answered `false` prints "Operation cancelled".
6. `merge.rs` (`print_outgoing_messages`/`print_incoming_footer` take `ui`; streaming via `ui.write`), `smart.rs`, `verify.rs`. Assertions: `merge --dry-run` "Dry run: previewing merge candidates"; `templates --verify` "All checks passed".
7. `doctor.rs`, `list.rs` (tables via `ui.line`). Assertions on the `status` and `doctor` headers.
8. `app.rs` remainder (`handle_config`, init/templates arms), then `#![deny(clippy::print_stdout, clippy::print_stderr)]` in `lib.rs` as the permanent guard (`ui.rs` uses `write!`; `tests/cli.rs` is a separate crate).
9. `UPDATES.md` entry; AGENTS.md: extend the "Commands never read the terminal directly" paragraph to output (`Ui` sink, `Mark`, the deny lint, `test_support::capture`), add `src/ui.rs` to the layout, and note that `FileTracker::open` replaces `FileTracker::new` in command code.

Verification: `grep -rn 'println!\|eprintln!\|print!\|io::stdout()' src` outside `src/ui.rs` and test files is empty; `scripts/coverage-gate.sh` green; the saved `status`/`doctor`/`templates --list`/`config --list` outputs diff clean against the new build (ANSI included) except for the dropped "Backed up unreadable tracker" save line.

## Phase 2 — Environment, clock, throttle injection (`feature/env-and-clock-injection`)

- `utils::global_cache_dir(home, xdg_cache: Option<OsString>)` and `Config::get_global_dir(home, xdg_config: Option<OsString>)`; `TemplateManager::new` reads `env::var_os` once. (Rule in AGENTS.md "Never call `Config::get_global_dir` anywhere else" extends to env.)
- `TemplateManager.env: fn(&str) -> Option<String>` (production `|k| env::var(k).ok()`), following the `GitHub.sleep` pattern. `LlmClient::new(provider, model, catalog, env: &dyn Fn(&str) -> Option<String>)` and `Provider::detect_from_env(catalog, env)`; `merge::llm_client`/`resolve_provider_and_model` pass `self.env`.
- `github.rs`: pure `fn throttle_delay(last: Option<Instant>, now: Instant) -> Option<Duration>`; `GitHub` gains `now: fn() -> Instant` and `throttle: Arc<Mutex<Option<Instant>>>` replacing the `static RAW_DOWNLOAD_THROTTLE`. `test_support::offline_github`/`mock_github` get a fixed clock.
- `chrono::Utc::now()` at `file_tracker.rs:328` and `template_manager/mod.rs:370`: `FileTracker` and `fetch_catalog` take the timestamp from `TemplateManager.now: fn() -> String` (RFC 3339); tests assert `installed_date`/`fetched`.
- Delete all 54 `unsafe { env::set_var/remove_var }` from tests and `ENV_LOCK` once no test touches env; AGENTS.md "Env var serialization" paragraph is replaced by "environment is injected; tests never touch `std::env`".
- `git.rs`: leave `Command::new("git")` as is (sanctioned wrapper; tests already use real git).

Verification: `grep -rn 'env::var\|Utc::now\|Instant::now' src` hits only `template_manager/mod.rs::new`, `github.rs` defaults, and `merge.rs:273` (display-only elapsed, keep or route through `now`); gate green; `cargo test` runs without `ENV_LOCK`.

## Phase 3 — Core DRY (`feature/dry-core`)

1. **`config.rs` key tables** (`config.rs:232-514`): `const SCALAR_KEYS: [&str; 10]`, `fn scalar(&self, key) -> Option<&Option<String>>`, `fn scalar_mut(&mut self, key) -> Option<&mut Option<String>>`. `get`/`set`/`unset`/`list`/`valid_keys` collapse onto them; layer keys keep `parse_layer_key`. Merge `AgentsConfig` and `ModelsConfig` into one `CatalogSourceConfig { uri, fallback_uri }` (serde names unchanged, so `config.yml` is unaffected).
2. **`Provenance { lang: Vec<String>, agent: Vec<String>, category: String, origin: Option<String> }`** in `file_tracker.rs`, embedded in `ResolvedFile`, `ResolvedContent`, `FileClass::{New,Diverged}` (`merge.rs:38-71`), and taken by one `FileTracker::record(path, sha, template_sha: Option<&str>, version, &Provenance)` that also sets origin, replacing the record-then-`set_origin` pairs at `template_engine.rs:1302-1311`, `partial_update.rs:570-571`, `merge.rs:202-203,334-335`. `ResolvedFile::new(source, target, lang, agent, category)` replaces the three `owner_list(..)` constructions; `UpdateOptions::owners()` replaces the two inline owner derivations.
3. **Owner dedup in `file_tracker.rs`**: `enum Owner { Lang, Agent }` with `FileMetadata::owners_mut(Owner) -> &mut Vec<String>` and `sentinel(Owner)`; `add_*`, `release_*`, `has_*`, `clear_*_owner`, `get_installed_*` become one method each with thin lang/agent wrappers where the public name is used widely. `record_installation_with_template` uses `entry().or_insert_with(FileMetadata::empty)` with one add-owners path; takes an `Installation` struct (drops the `too_many_arguments` allow).
4. **Delete `TemplateEngine::resolve_placeholder`** (`template_engine.rs:313`); call `agent_defaults::resolve_placeholder_path(raw, &self.workspace, &self.home)` via a private `self.resolve(raw)`. Replace hardcoded `"$userprofile/.agents/skills"` at `template_engine.rs:364` with `get_effective_userprofile_skill_dir_from_catalog`. Drop the always-`self.*` `workspace`/`userprofile` parameters from `resolve_skill_target`, `group_skills_by_target`, `non_agent_skill_target_dirs`, `install_non_agent_skills`, `hydrate_language_skills_for_native_agent`; bundle `(agent_catalog, temp_path, local_cache_only, files_to_copy)` into `struct Resolution<'a>` so the three `too_many_arguments` allows in `template_engine.rs` go away.
5. **`utils.rs` additions**: `read_yaml<T>(path)`, `write_yaml(path, &T)`, `write_file_with_mkdir(path, bytes)`, `read_dir_lenient(dir)`, `normalize_path` (moved from `template_engine.rs:1472`), `display_path(target, workspace)` (moved from `partial_update.rs:713`), `sorted_keys(&HashMap<String,_>) -> Vec<&str>`. Replace the inline copies (YAML: `config.rs:211-225`, `template_layer.rs:72-91`, `template_engine.rs:188-196`, `file_tracker.rs:247-251,570`; canonicalize: `remove.rs:693,694,744,746`, `list.rs:201`, `file_tracker.rs:213,214,614`; display: `doctor.rs:105,162`, `merge.rs:247,318,327,440`; sorted names: `partial_update::sorted_keys`, `verify::sorted_by_name`, `EffectiveCatalogs::available_agents`, inline at `template_engine.rs:645-650`, `list.rs:112,117,263,300`). Use `utils::plural` at the 17 hardcoded `"(s)"` sites.
6. `#[derive(Default)]` on `UpdateOptions` (32 test literals shrink); `ChatMessage::system/user` constructors (`merge.rs:594`, `smart.rs:102-112`); `AGENTS_MD` constant for the five `"AGENTS.md"` literals.
7. `agent_defaults`/`model_defaults` loaders: generic `fn load_catalog<T: DeserializeOwned>(dir, file, validate: fn(&T) -> Result<()>)` + `parse_catalog`, and one `validate_named_entries(version, names, kind)`. (Generic only over the deserialized type, with no branches of its own beyond the shared error path.)

Verification: gate green; `grep -c too_many_arguments src -r` = 1 (`resolve_workspace_sets`, removed in Phase 4); config tests unchanged and passing.

## Phase 4 — Command-level DRY (`feature/dry-commands`)

1. **`TemplateConfig` walks** (`bom.rs`): `skill_lists()`, `skill_lists_mut()`, `shared_skill_lists_mut()`, `file_mappings()`, `file_mappings_mut()`, `url_skill_sources()`. Replace `download_manager.rs:65-86`, `verify.rs:397-408` (identical), `template_layer.rs:272-292,399-411`, `bom.rs:314-325`, `verify.rs:161-187,474-515`. Move `load_template_config` from `template_engine.rs:188` to `TemplateConfig::load(config_dir)` so `template_layer`/`agent_overlay` stop depending on the engine.
2. **Session helpers on `TemplateManager`**: `catalogs() -> Result<EffectiveCatalogs>` / `catalogs_lenient()` (25 call sites), `require_global_templates()` (4 copies: `update.rs:28`, `partial_update.rs:47,247`, `template_engine.rs:609`), `open_tracker(apply_migration: bool) -> Result<FileTracker>` wrapping the `try_migrate_tracker` + `FileTracker::new` preamble (9 sites; `try_migrate_tracker` loses its always-`self.workspace` parameter), `effective_config()` (8 `EffectiveConfig::load(..).ok()` sites). `EffectiveCatalogs::require_known_language` mirroring `require_known_agent` (3 copies). `FileTracker::absolute_entries()`/`absolute_entries_by_category()` + `existing()` (10 rebuilds). `FileTracker::is_current(path, template_sha)` and `FileStatus::has_local_changes()`.
3. **`partial_update.rs`**: `struct SkipReport { modified, merged, changelog, agent }` with `print(&Ui)`/`total()` replacing the four reporters and the three pasted call blocks; `fn target_set(&[ResolvedFiles]) -> BTreeSet<PathBuf>` (3 sites incl. `doctor.rs:278`); `resolve_workspace_sets` drops `force`, `dry_run`, `workspace` (unused) and gains `partial: Option<&PartialSelectors>` so `update_partial` reuses it; hoist `describe_origin_switch` above the match; delete `skill_name_of` alias. Note: `update_partial` uses `get_installed_language()` (first only) while `resolve_workspace_sets` uses all installed languages — unify on all installed languages and record it in `docs/SPEC.md` (behavior change; MINOR bump for this phase).
4. **`remove.rs`**: `print_preview(ui, files, changelog_kept, kept)`, `confirm_or_cancel(prompt, ui, force, question) -> Result<bool>` with one cancel style (`✗` red; SPEC note), `all_bom_files(&BillOfMaterials)`, `scan_all_skill_dirs(&self, catalogs, dirs, files)`, `agent_defaults::all_workspace_marker_dirs(catalog, workspace)` (also used at `remove.rs:624`).
5. **`verify.rs`**: `fn fail(ui, issues, msg)` and `fn report_section(ui, ok_msg, msgs, issues)` for the ~10 push-and-print sites.
6. **`doctor.rs`**: `IssueKind::{icon, label, note}`, `SmartIssueKind::style()`, partition issues once.
7. **`merge.rs`**: `FileClass::display()`, `with_suffix(path, ext)` for sidecar/partial, move `split_at_changelog`/`reassemble` next to the marker functions; make `split_at_changelog` use the standalone-line rule (`is_changelog_protected`) instead of raw `find` (behavior fix; SPEC entry).
8. **`github.rs`**: `discover_skills_at(repo_root, &GitHubUrl, ui) -> Vec<(String, PathBuf)>` replacing the two copies in `download_manager.rs:97-111` and `template_engine.rs:1362-1376`; `download_github_file` uses `raw_file_url`.
9. **`llm.rs`**: `check_status(response, provider)` and `for_each_sse_json(reader: &mut dyn BufRead, on_json: &mut dyn FnMut(Value) -> ControlFlow<()>)`; split `stream_*` into HTTP shell + `parse_ollama_stream`/`parse_openai_sse`/`parse_anthropic_sse(reader: &mut dyn BufRead, on_chunk: &mut dyn FnMut(&str)) -> Result<ChatResponse>` tested from byte slices.
10. **`app.rs`**: one `CatalogCommand` table covering `templates`, `agents`, `models` (shared `SourceChoice { uri, git_ref, path, is_configured, fallback }`, `with_fallback(..)`, `post_update` hook for bootstrap + `fetch_layers`); `usage_error(ui, msg, examples)`; `run_init`/`run_templates` extracted from `run`; `handle_config` moves to `config.rs` as `Config::run_command(manager, ConfigAction)` with a pure `ConfigAction::from_flags`; mission resolution shared by Init and Merge; drop the duplicated `--lang/--agent` check in `update.rs:32`.

Verification: gate green; `docs/SPEC.md` updated for the two behavior changes (update --file language set, changelog split rule) and cancel message; README unchanged unless a message changed.

## Phase 5 — Pure decision functions (`feature/pure-decisions`)

Introduce one `FileFacts { exists, is_dir, changelog_protected, status: FileStatus, current: bool, adds_new_owners: bool, identical: bool }` (built once per target by a helper that does the hashing) and pure classifiers, unit-tested as tables with no filesystem:

- `fn plan_install(facts: &FileFacts, force: bool) -> Result<PlannedFileActionKind, Conflict>` replacing the inline matrix in `preflight_installation` (`template_engine.rs:971-1035`).
- `fn classify_refresh(facts: &FileFacts, force: bool, may_create: bool) -> RefreshBucket { Refresh, UpToDate, SkipModified, SkipMerged, SkipChangelog, SkipAgent }` replacing `update_full` (`partial_update.rs:312-373`) and the smaller matrix in `update_partial` (`:189-202`).
- `fn removal_decision(..) -> Plan::{Delete, Keep(KeepReason)}` so `split_user_owned` and the `should_remove` check at `remove.rs:288-290` share the `FileStatus` rule.
- `merge.rs`: `plan_diverged(target, preview, exists: &dyn Fn(&Path) -> bool) -> DivergedPlan`, `finish_merge(response, user_changelog) -> MergeOutcome`, leaving `merge` as a thin loop; `migrate_from_global` gets `partition_legacy(entries, workspace) -> (..)`; `resolve_all_files_with` takes `installed_languages: &[String]` from the caller instead of opening a tracker (`template_engine.rs:812`), and URL-skill fetching is split into "collect needed downloads" + "fetch" so resolution against the cache runs offline.
- `list.rs`: `list_workspace`/`list_global` build `StatusReport`/`CatalogListing` structs, rendered by one `render(&Ui)`; rows become assertable.

Verification: each classifier has a table test enumerating every `FileStatus` × flag combination; existing integration tests unchanged; gate green.

## Phase 6 — Split `template_engine.rs` (`feature/engine-split`)

`src/template_engine/`:

- `mod.rs` (~80): `TemplateEngine`, `UpdateOptions`, `PartialSelectors`, re-exports.
- `resolve.rs` (~400): `ResolvedFile`/`ResolvedFiles`/`ResolvedContent`, `merge_identical_entries`, `resolve_all_files_with`, `build_target_content_map`, source lookup (`resolve_source_to_path`, `source_file`, `cached_skill_dir`, `skill_pairs`, `target_matches_partial_files`), `tracker_category_for_section`.
- `skills.rs` (~330): `resolve_skill_target`, `group_skills_by_target`, `skill_uses_smart_distribution`, `non_agent_skill_target_dirs`, `install_non_agent_skills`, `hydrate_language_skills_for_native_agent`, `install_skills`, `collect_local_skill_files`, and a `SkillPlacement` type with `targets_for(..)`/`dirs_owned_by(agent)` that `remove.rs::agent_workspace_dirs` and `agent_defaults::get_workspace_skill_search_dirs_from_catalog` reuse (today the forward and inverse rules disagree; SPEC entry).
- `markers.rs` (~110): `TEMPLATE_MARKER`, `CHANGELOG_MARKER`, `is_file_customized`, `file_contains_changelog_marker`, `is_changelog_protected`, `generate_fresh_main`, `split_at_changelog`, `reassemble`.
- Install half (`preflight_installation`, `update`, `show_dry_run_files`, `handle_main_template`, `copy_files_with_tracking`, `PreflightPlan`/`PlannedFileAction*`) moves to `src/template_manager/init.rs` together with today's `update.rs` content (`TemplateManager::init`).
- Tests move with their functions into `src/template_engine/<file>/tests.rs` per the AGENTS.md rule.

Verification: no function body changes (pure moves, verified by `git diff --stat` and `cargo test`); gate green.

## Phase 7 — Module compaction and API surface (`feature/module-compaction`)

- `template_manager/defaults.rs` = `agents.rs` + `models.rs` + `catalog_file.rs` + the `DefaultsCommand` table from `app.rs:120-156`.
- `smart.rs` folded into `doctor.rs` (only consumer).
- `download_manager.rs` becomes `fn cache_url_skills(..)` next to `fetch_catalog` in `template_manager/mod.rs`, sharing one URL-skill fetch with `install_skills` (from Phase 4 item 8).
- Rename `partial_update.rs` → `update.rs` (after `update.rs` → `init.rs` in Phase 6); move `resolve_workspace_sets`/`effective_agent_scope` to `template_manager/scope.rs`; `configured_layers` from `agent_overlay.rs` to `config.rs` as `EffectiveConfig::configured_layers`.
- `list.rs::status` inlined into `list_workspace` (or vice versa).
- `lib.rs`: all `pub mod` → `mod` except `app`; all re-exports `pub(crate)` except `Result` and `app::run_from_args`; `copy_dir_all` doctest becomes a unit test; delete `github::repo_relative_template_path`, `TemplateManager::verify(&str)`, `TemplateEngine::config_dir()` (test-only) or move them to `test_support.rs`; move `git::tests::make_repo` to `test_support.rs` and make `git::tests` private. Fix whatever `dead_code` then reports.
- `http.rs` stays (named in AGENTS.md as the single client).
- AGENTS.md: update the Testing/Architecture paragraphs that name moved files (`src/template_manager/update.rs` → `init.rs`, `partial_update.rs` → `update.rs`, `template_engine.rs` → `template_engine/`), the "one public struct per file" rule (reword to "one component per file"), the pub API rule. `UPDATES.md` entry. MINOR bump (file layout + API surface).

Verification: `cargo doc` clean; `cargo clippy -- -W dead-code` clean; gate green; `tests/cli` smoke test passes.

## Cross-phase verification

- Every phase: `cargo fmt --check`, `cargo clippy`, `cargo test`, `scripts/coverage-gate.sh` before the commit request; CI matrix (Linux/macOS/Windows) on push.
- Behavior guard: before Phase 1, save `cargo run -- status`, `doctor`, `templates --list`, `config --list` output in this repo's own workspace to a scratch directory; diff after each phase (ANSI included). Differences are allowed only where the SPEC entry says so (cancel message style, changelog split rule, `update --file` language set, dropped tracker-backup save line).
- AGENTS.md "Last updated" + version per phase; one `UPDATES.md` entry per phase describing the convention introduced (Ui sink, env injection, Provenance/Owner, pure decision tables, module layout, pub(crate) API).

## Files touched most

`src/ui.rs` (new), `src/template_manager/mod.rs`, `src/app.rs`, `src/template_engine.rs` → `src/template_engine/`, `src/template_manager/{partial_update,remove,merge,verify,doctor,list,update}.rs`, `src/file_tracker.rs`, `src/config.rs`, `src/bom.rs`, `src/utils.rs`, `src/github.rs`, `src/llm.rs`, `src/agent_defaults.rs`, `src/model_defaults.rs`, `src/test_support.rs`, `src/lib.rs`, `AGENTS.md`, `UPDATES.md`, `docs/SPEC.md`, `Cargo.toml`.
