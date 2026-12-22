# slopctl specification

**Spec version:** 1 (describes slopctl v23.4.8)
**Last reviewed:** 2026-11-18

This document defines what slopctl does, command by command and concept by concept. It describes the current behavior of the code and marks every place where that behavior is wrong, inconsistent, or undefined. Each such place has an issue box with a proposed solution. Section 11 collects all issues in one register.

## Contents

1. [Conventions](#1-conventions)
2. [Glossary](#2-glossary)
3. [Configuration](#3-configuration)
4. [Catalog model](#4-catalog-model)
5. [Workspace state](#5-workspace-state)
6. [AGENTS.md and protected files](#6-agentsmd-and-protected-files)
7. [Skills](#7-skills)
8. [Commands](#8-commands)
9. [Cross-cutting behavior](#9-cross-cutting-behavior)
10. [Target model](#10-target-model)
11. [Issue register](#11-issue-register)

---

## 1. Conventions

- **MUST**, **MUST NOT**, **SHOULD** and **MAY** follow RFC 2119. They appear only in rules that the code is meant to satisfy.
- Each subsection first states the **current behavior**. References like `template_engine.rs:1190` point at the code as of v23.3.3 and drift as the code changes. The function name next to a reference is the stable anchor.
- Issue boxes look like this:

  > **SPEC-00** · P1 · area
  > **Problem.** What is wrong and how it shows up.
  > **Proposal.** What slopctl should do instead.

- Severity:
  - **P0** loses or deletes user data without warning.
  - **P1** produces wrong results, contradicts a documented rule, or makes a command unusable in a common case.
  - **P2** is an inconsistency, a confusing message, missing validation, or stale documentation.
- Every issue was traced through the code. Issues marked *verified* were re-read line by line during this review. The rest were traced by reading the call chain and are very likely correct, but deserve a test before a fix.
- Issue IDs are stable and never reused. Gaps in the numbering are allowed.
- Section 10 describes the proposed target model that most fixes converge on. The issue boxes refer to it.

---

## 2. Glossary

These terms are normative. Code, docs and messages SHOULD use them with exactly this meaning.

| Term | Meaning |
|---|---|
| **Workspace** | The current working directory when slopctl runs. slopctl does not search upward for a workspace root. |
| **Global config dir** | `$XDG_CONFIG_HOME/slopctl`, else `~/.config/slopctl`. Holds `config.yml` and global agent overlays. |
| **Cache** | `$XDG_CACHE_HOME/slopctl/templates`, else `~/.cache/slopctl/templates`. Holds the fetched baseline, `agent-defaults.yml` and the legacy tracker (a `model-defaults.yml` an older slopctl left is dropped on the next fetch since v27.0.0). Layers are cached in `layers/<id>/` beside it. |
| **Template system** | A complete catalog: `templates.yml`, the files and skills it references, and optionally `agent-defaults.yml`. |
| **Baseline** | The template system configured by `templates.uri`. Default: the built-in starter catalog (`starter/` in the slopctl repository, served from slopctl.me since v25.3.0). |
| **Layer** | An extra template system configured under `templates.layers`, merged over the baseline in order. |
| **Overlay** | A user-defined agent in `agents/<name>/agent.yml`, in the global config dir or in `.slopctl/agents/`. |
| **Effective catalog** | The result of merging baseline, layers and overlays (`agent_overlay::load_effective_catalogs`). Every command that needs the catalog MUST load it this way. |
| **Agent** | A coding assistant listed in the effective agent catalog (`agent-defaults.yml` plus overlays). |
| **Marker** | A workspace-relative directory listed in an agent's `markers` (for example `.claude`). Its presence means the agent's tool has been used here. It does not mean slopctl installed anything. |
| **Installed** | A language or agent is installed when it owns at least one tracker entry (`FileTracker::installed_owners`, wrapped as `get_installed_languages` and `get_installed_agents`). See [SPEC-19](#spec-19). |
| **Detected agent** | An agent whose marker exists in the workspace. |
| **Skill** | A directory containing `SKILL.md` and optional supporting files, per agentskills.io. Its name is the directory name, which MUST equal the `name` frontmatter. |
| **Skill directory** | A directory that holds skills: the cross-client `.agents/skills/`, or an agent's own `skill_dir`. |
| **Cross-client reader** | An agent with `reads_cross_client_skills: true`. It reads `.agents/skills/` and its own `skill_dir`. |
| **Native-only agent** | An agent with `reads_cross_client_skills: false`. It reads only its own `skill_dir`. |
| **Skill copy** | One skill installed into one skill directory. A skill can have several copies. |
| **Placement** | The rule that decides which skill directories receive a copy of a skill. Replaces the older words "adoption" and "distribution". |
| **Hydration** | Current code's name for back-filling an agent's skill directory when that agent is added later. The target model folds it into placement. |
| **Registration** | Recording a file that already exists on disk in the tracker. Since v23.3.6 the only case is `init` recording an untracked file that is byte-identical to its template ([SPEC-11](#spec-11)). Older code called this "adoption" ([SPEC-18](#spec-18)). |
| **Fragment** | A catalog entry whose target starts with `$instructions`. Its content is inserted into AGENTS.md instead of being written as a file. |
| **Main file** | `AGENTS.md`, assembled from the `main` template and fragments. |
| **Part** | A fenced fragment inside AGENTS.md: a begin line `<!-- {fragment <key>} -->`, the fragment text, and an end line `<!-- {/fragment} -->` (since v26.2.0). The key is the fragment's catalog source, relative to its template system; a custom mission is keyed `mission`. The tracker records the SHA of each part's text. |
| **Changelog-protected file** | A file containing the line `<!-- {changelog} -->` on its own (for example `UPDATES.md`). Everything below the marker belongs to the user; the part above it, the header, is the part `head` of the file (since v26.4.0). |
| **Owner** | A language or agent recorded in a tracker entry's `lang` or `agent` array. |
| **Origin** | The id of the template system that provided a tracked file. |
| **Base** | The SHA recorded for a tracked file, AGENTS.md part or changelog header: the template slopctl last wrote, or the one the user last resolved (`slopctl resolve`, since v27.1.0). An edit whose template still has the base SHA has nothing new to review ([SPEC-53](#spec-53)). |
| **Pristine / modified** | A tracked file is pristine when its content equals what slopctl last wrote and modified otherwise. See [SPEC-10](#spec-10) for why "what slopctl last wrote" is not enough. |

---

## 3. Configuration

### 3.1 Files and scopes

| Scope | File | Notes |
|---|---|---|
| Global | `<global config dir>/config.yml` | Personal settings and private layers. |
| Workspace | `<workspace>/.slopctl/config.yml` | Usually committed, so it MUST only reference sources the whole team can reach. |

`slopctl config` without `-g` writes the workspace file and reads the effective view. With `-g` it reads and writes only the global file.

### 3.2 Keys

| Key | Meaning |
|---|---|
| `templates.uri` | Baseline source: local folder, GitHub tree URL, git URL, or `.tar.gz`/`.tgz` archive URL (since v25.2.0). |
| `templates.ref`, `templates.path` | Git ref and sub-path of the baseline (`path` also below a local folder or inside an archive). Read only from the scope that set `templates.uri`. |
| `templates.fallbackUri` | Source tried when the primary fetch fails. Used with no ref or path. |
| `templates.layers.<id>.uri` / `.ref` / `.path` | One layer. A bare `templates.layers.<id>` gets or deletes the whole layer. Setting ref or path requires an existing uri. |
| `agents.uri`, `agents.fallbackUri` | Source of `agent-defaults.yml`: local file or folder, GitHub tree URL, git URL (since v25.0.0, [SPEC-07](#spec-07)), or archive URL (since v25.2.0). |
| `agents.ref`, `agents.path` | Git ref, and the folder holding the file (or the file itself). Read only from the scope that set `agents.uri` (since v25.0.0). |
| `mission` | Mission statement for AGENTS.md. Read from the workspace configuration only; `init` stores a given `--mission` there (since v25.0.0, [SPEC-16](#spec-16)); change it with `config --set mission` and run `update`. |

Retired in v27.0.0 with `merge`, `doctor --smart` and the model catalog: the `models` section (`models.uri`, `.fallbackUri`, `.ref`, `.path`) and the `merge` section (`merge.provider`, `merge.model`). Through 27.x a file that still sets something in them loads; every command warns once per file on stderr (`app::warn_retired_config`), the values are ignored and dropped the next time `config --set` or `--delete` saves the file, and `config --set`/`--delete` on such a key fails naming the retirement. Empty sections (`merge: {}`), which older versions wrote for every file, are dropped quietly. From v28.0.0 they are unknown keys, a hard error ([SPEC-02](#spec-02)).

`Config::set` rejects unknown keys (`config.rs:363`). Since v25.0.0 the loader rejects unknown fields too, and a configuration file that exists but does not parse is an error in every command, naming the file ([SPEC-01](#spec-01), [SPEC-02](#spec-02)). `config --set` checks values first (`Config::check_value`, `check_provider`): a layer id must not exist in the other scope, Every source key takes git URLs since v25.0.0. `config --list` marks a `ref` or `path` of `templates`, `agents` or `models` as inactive when it comes from a scope that does not set that section's `uri` (`EffectiveConfig::inactive_keys`).

### 3.3 Precedence

- Every key: workspace beats global (`EffectiveConfig::get`).
- A `ref` and `path` of `templates` or `agents` come from the scope that set that section's uri (`EffectiveConfig::configured_source`).
- Layers concatenate: global layers first, then workspace layers. The same id in both scopes is an error.
- Template source for a fetch: `--from` (uri only), then the effective config, then the built-in default. The fallback is tried only after the primary fails.
- Agent catalog source: `--from`, then `<section>.uri`, then the file the baseline catalog ships (fetched from the baseline's source), then the built-in default (since v25.0.0, [SPEC-07](#spec-07)).
- Built-in default (`src/starter.rs`, since v25.3.0): the archive `https://slopctl.me/starter/slopctl-starter.tar.gz` with `path: templates` for the template catalog and `path: defaults` for both defaults catalogs. Its fallback is the same folder on GitHub (`https://github.com/heikopanjas/slopctl/tree/main/starter/templates`, `.../starter/defaults`) unless `<section>.fallbackUri` is set; a configured `uri` gets no built-in fallback. The site host is `GitHub::site_base`, so tests point it at a mock server like every other host.
- Publishing: the `starter` job of `release.yml` checks `starter/` with `templates --verify --strict` (and the defaults catalogs) and packs it reproducibly; the release on `main` attaches `slopctl-starter.tar.gz` and sends a `slopctl-release` dispatch to `slopctl-site`, whose Pages build copies the latest release's archive to `/starter/`. A missing archive only warns there, and clients fall back to GitHub.

> <a id="spec-01"></a>**SPEC-01** · P1 · config
>
> **Problem.** Source resolution and provider resolution call `EffectiveConfig::load(..).ok()` (`main.rs:66`, `:86`, `:216`, `merge.rs:429`). A config file with a YAML error is ignored. `templates --update` then fetches the default catalog, and `merge` falls back to whichever API key is in the environment. The user gets no hint.
>
> **Proposal.** A config file that exists but does not parse MUST be a hard error in every command, naming the file and the parse error.
>
> **Resolved in v25.0.0.** `Config::load_from` names the file in its parse error, and `TemplateManager::effective_config` returns that error instead of `None`; `templates`, `agents`, `models` and `merge` stop with it. `test_a_broken_config_file_stops_every_source_resolution`, `test_resolve_provider_reports_a_broken_config_file`.

> <a id="spec-02"></a>**SPEC-02** · P2 · config
>
> **Problem.** The config file accepts unknown fields, so a typo is ignored. Values are not checked: a git URL for `agents.uri` is accepted and fails later. `templates.ref` set in the workspace has no effect when `templates.uri` is global, but `config --list` shows it as if it were active. `config -g --set templates.layers.X.uri` succeeds when the workspace already defines layer X, and from then on every command fails on the duplicate id.
>
> **Proposal.** Deserialize with `deny_unknown_fields`. Validate values on `--set` (URI form per key, provider name against `model-defaults.yml`). `config --list` marks inactive keys. `--set` refuses a layer id that the other scope already defines.
>
> **Resolved in v25.0.0.** The config structs deny unknown fields (decision with user: a hard error, not a warning). `config --set` checks values with `Config::check_value` and `check_provider`; without a model catalog the provider name is accepted, because the catalog may not be fetched yet. `config --list` marks inactive `templates.ref`/`templates.path` values. `test_config_files_reject_unknown_keys`, `test_config_set_checks_values_before_storing_them`, `test_config_list_marks_values_that_have_no_effect`.

> <a id="spec-03"></a>**SPEC-03** · P2 · config CLI
>
> **Problem.** `config` takes a key, `--set`, `--list` and `--delete` with no clap conflicts. It evaluates them in a fixed order and silently ignores the rest. `--set a b --set c d` produces four values, so nothing is set and help is printed (`main.rs:387`).
>
> **Proposal.** Make the four modes mutually exclusive in clap and allow `--set` once.
>
> **Resolved in v25.0.0.** The key, `--set`, `--list` and `--delete` conflict in clap, and `--set` is accepted once. `test_config_modes_are_mutually_exclusive`.

---

## 4. Catalog model

### 4.1 `templates.yml`

Parsed into `bom::TemplateConfig`. Unknown keys are ignored ([SPEC-04](#spec-04)).

| Field | Type | Meaning |
|---|---|---|
| `version` | integer, default 5 | Schema version. `init` accepts 2 to 5. |
| `id` | `[a-z0-9_-]+`, optional | Template system id. Required for layers. A baseline without one is `baseline`. |
| `main` | `{source, target}` | Template for AGENTS.md. |
| `preamble`, `principles`, `mission` | list of `{source, target}` | Usually fragments (`$instructions`). An entry with a real target is installed as a file. |
| `languages.<name>` | `{includes, files, skills}` | Language support. `includes` names shared groups or other languages. Included files and skills come first, depth-first. |
| `shared.<name>` | `{files, skills}` | Reusable groups referenced through `includes`. |
| `integration.<name>` | `{files}` | Always installed, independent of language and agent. Kept in name order. |
| `agents.<name>` | `{instructions, prompts, skills, directories}` | Agent-specific files, skills, and directories to create. |
| `skills` | list of skill definitions | Top-level skills, installed for every workspace. |

A skill definition is `{source, target?}`. Its name is the last path component of `source` (`SkillDefinition::derive_name`). For URL skills the installed name is whatever directory the fetch discovers, which can differ ([SPEC-06](#spec-06)).

Target placeholders:

| Placeholder | Resolves to |
|---|---|
| `$workspace` | The workspace root. As the whole skill `target`, it means "use placement" (same as omitting it). |
| `$instructions` | Marks a fragment. The section the entry comes from (`mission`, `languages`, ...) selects the AGENTS.md marker it fills. |

Every other target starts with `$workspace`. Since v24.0.0 a `$userprofile` target in `templates.yml`, a layer or an overlay is a load error ([SPEC-25](#spec-25)).

Include resolution tracks the current include path as a stack, so a diamond is not a cycle. Identical entries reached twice are deduplicated; two different sources for one target are an error.

One source per skill name: top-level, language and shared skills install into the same directories, so the strict loader rejects a name with two sources (`bom::require_unique_skill_sources`). Agent skill lists may carry their own variant; `templates --verify` only warns about those.

> <a id="spec-04"></a>**SPEC-04** · P2 · catalog
>
> **Problem.** `TemplateConfig` and its sections accept unknown keys. A typo such as `skill:` instead of `skills:` silently drops the skills. An include name that is both a shared group and a language resolves files from the group but skills from the language when the group has none (`bom.rs:217-225` against `:280-289`).
>
> **Proposal.** Reject unknown keys in `templates.yml` (layers and baseline alike). Make a name that is both a shared group and a language a load error.
>
> **Resolved in v25.0.0.** Every `templates.yml` struct denies unknown fields; agent sections go through a strict `AgentSection`, because agent overlays flatten `AgentConfig`. A name that is both a shared group and a language is a strict load error and a `templates --verify` issue (`bom::name_conflicts`). `test_templates_yml_rejects_unknown_keys_everywhere`, `test_name_conflicts_reports_ambiguous_and_reserved_names`.

### 4.2 `agent-defaults.yml`

Parsed into `AgentCatalog { version: 2, agents: [...] }`. Agent order is the detection order. Version 2 (v24.0.0) made `prompt_dir` optional and dropped `userprofile_skill_dir`; any other version is rejected with a hint to run `slopctl agents --update`.

| Field | Required | Meaning |
|---|---|---|
| `name` | yes | Unique agent id. |
| `markers` | yes, at least one | Workspace-relative directories that indicate the agent. No `$`, no `..`, no file extension. |
| `prompt_dir` | no | Where the agent reads prompts or commands. Used by `agents --list` and removal location checks. Installs use the catalog's own targets, not this field. |
| `skill_dir` | yes | The agent's own skill directory. |
| `userprofile_skill_dir` | rejected | Removed in version 2. A catalog or overlay that still sets it fails to load. |
| `reads_cross_client_skills` | yes | Whether the agent also reads `.agents/skills/`. |

The cross-client directory is fixed: `$workspace/.agents/skills` (`agent_defaults::CROSS_CLIENT_SKILL_DIR`).

Shipped agents (starter catalog):

| Kind | Agents |
|---|---|
| Cross-client reader with own dir | cursor, codex, copilot, vibe, opencode, pi, goose |
| Native-only | claude, kiro, cline |
| Cross-client only (`skill_dir` is `.agents/skills`) | none shipped; possible through layers or overlays |

An agent missing from the agent catalog counts as a cross-client reader (`reads_cross_client_skills_from_catalog` defaults to true). The effective catalogs MUST agree: an agent in `templates.yml` MUST also be in the agent catalog (`EffectiveCatalogs::require_known_agent`). `init`, `update` and `merge` hard-error on a mismatch; `remove` only warns.

### 4.3 `model-defaults.yml`

Retired in v27.0.0 together with `merge` and `doctor --smart`, its only users: slopctl calls no LLM. The `models` command is gone, `templates --update` no longer fetches the file, and a fetch drops the cached copy and its `.model-defaults-source.yml`. A template source that ships the file is not recorded as shipping it. The starter archive keeps `starter/defaults/model-defaults.yml` until v28.0.0, because slopctl v26 and older fetch it with `templates --update`.

### 4.4 Layers

- Order: baseline, then global layers, then workspace layers. Later wins.
- `template_layer::apply_layers` is the only merge path. Rules:
  - `main` is replaced.
  - Fragments are keyed by source path relative to their system.
  - Other files are keyed by target.
  - Keyed sections merge field by field.
  - Top-level, language and shared skills are settled globally by name, so one name has one source.
  - Agent skill lists merge per agent, by name.
  - Layer `agent-defaults.yml` entries replace baseline entries whole, by name.
- Every replacement is recorded in `TemplateSystems.overrides` and shown by `templates --list` and `--verify`.
- Layer sources are rebased to absolute paths inside the layer cache. URL skills in a layer are rewritten to one definition per discovered skill using the manifest's `url_skills`. The baseline does not get this rewrite ([SPEC-05](#spec-05)).
- The strict loader refuses a layer that is not fetched or whose manifest no longer matches its config. The lenient loader warns and skips it.

### 4.5 Overlays

- `agents/<name>/agent.yml` combines the agent-defaults fields and the `templates.yml` agent sections. Unknown keys are rejected.
- Overlays are add-only. A name that clashes with a shipped agent is an error. Workspace overlays win over global ones on a name clash.
- Sources MUST be relative to the agent directory (no absolute paths, no `..`, no URLs) and are rewritten to absolute paths with `std::path::absolute`.
- Workspace overlays MUST use `$workspace` targets and directories only. `skill_dir: $workspace/.agents/skills` is allowed, which creates a cross-client-only agent ([SPEC-23](#spec-23)).

### 4.6 Fetching and the cache

- `fetch_catalog(&CatalogSource, dest)` is the only way a catalog enters a cache directory. It stages into a sibling directory and swaps it in after success, so files dropped upstream disappear and a failed fetch keeps the old cache.
- Source kinds (`SourceKind::of`, decided by the URI alone): git URLs (`git::is_git_url`) are cloned with the user's `git`; `http(s)` URLs ending in `.tar.gz` or `.tgz` are archives, downloaded and extracted (one top-level directory, symlinks and `..` entries skipped; since v25.2.0); other `http(s)` URLs are treated as GitHub tree URLs and fetched as one repository tarball; anything else is a local folder. All four copy the catalog directory the same way, without `.git` and `.DS_Store`.
- `CatalogSource::checked_kind` rejects a `ref` on anything but a git source and a `path` on a GitHub tree URL (which names its folder itself); `path` selects a folder below a git checkout, an extracted archive or a local folder. The template catalog, both defaults catalogs and `--verify` use this one check.
- URL skills are downloaded at fetch time and cached under `skills/<discovered name>`.
- Each fetch writes `.slopctl-source.yml` (uri, ref, path, commit for git and GitHub sources, content hash for local and archive sources, fetch time, URL skills).
- `agent-defaults.yml` and the legacy tracker survive a fetch; a leftover `model-defaults.yml` does not (since v27.0.0).

> <a id="spec-05"></a>**SPEC-05** · P1 · URL skills
>
> **Problem.** For baseline URL skills, `init` and `merge` download from GitHub live (`template_engine.rs:1800-1828`) even though the cache holds them. `update` reads the cache at `skills/<derive_name>` (`:1789-1798`). Three things follow:
> - `init` can install a newer revision than the cache, and the next `update` reverts it.
> - A URL that yields several skills, or a skill whose directory name differs from `derive_name`, makes bare `update` fail with "not found in local template cache".
> - `init` needs the network although the cache is complete.
>
>
> **Proposal.** Apply the manifest-based URL rewrite (`template_layer.rs:285-311`) to the baseline too. After a fetch, every URL skill is a local cached skill with its discovered name. `init`, `update` and `merge` MUST read only the cache.
>
> **Resolved in v25.0.0.** `template_layer::resolve_url_skills` rewrites the URL skills of the baseline as well as of layers to their cached copies (`skills/<name>`, from the manifest's `url_skills`) when the catalogs load. `init`, `update` and `merge` read only the cache; the engine's download path for skills is gone. A URL skill the cache does not hold fails a strict load with a `templates --update` hint and is skipped with a warning by a lenient one. `test_init_downloads_url_files_but_installs_url_skills_from_the_cache`.

> <a id="spec-06"></a>**SPEC-06** · P2 · skill identity
>
> **Problem.** The uniqueness check and layer settling compare `derive_name` (`bom.rs:334`, `template_layer.rs:409`). The installed name is the discovered directory name. A URL skill whose discovered name differs can collide with a local skill undetected, and in the cache it overwrites the bundled `skills/<name>` because URL skills are cached after local ones (`download_manager.rs:162-168`). A `SKILL.md` at a repository root is named after the tarball's top-level directory (`owner-repo-<sha>`), so its name changes with every commit.
>
> **Proposal.** A skill's identity is its discovered directory name, resolved at fetch time and stored in the manifest. Uniqueness and layer settling use that name. A cache collision between a URL skill and a local skill is a fetch error. A root-level `SKILL.md` is named from its `name` frontmatter.
>
> **Resolved in v25.0.0.** The rewrite runs before the uniqueness check and layer settling, so both see discovered names (`test_apply_layers_checks_layer_skill_names_after_resolving_urls`). `cache_url_skill` fails the fetch when a discovered name already exists in the cache. A root-level `SKILL.md` is named from its `name` frontmatter, or after the repository.

> <a id="spec-07"></a>**SPEC-07** · P2 · agent and model catalogs
>
> **Problem.** `agents.uri` and `models.uri` accept only local paths and GitHub tree URLs; a git URL is treated as a local path. `templates --update` downloads `agent-defaults.yml` and `model-defaults.yml` only if they are missing and never refreshes them. If a template system ships its own `agent-defaults.yml`, `fetch_catalog` takes it and `agents.uri` is ignored (`mod.rs:299-307`).
>
> **Proposal.** Use the `CatalogSource` fetch path for all three catalogs, so git URLs work everywhere. Define one precedence: `agents.uri` when set, else the template system's own file, else the default. `templates --update` reports when the agent or model catalog is older than its source.
>
> **Resolved in v25.0.0.** `CatalogFile::fetch` takes a `CatalogSource`, so `agents.uri` and `models.uri` accept git URLs with the new `agents.ref`/`agents.path` and `models.ref`/`models.path` keys (decision with user). `resolve_defaults_source` applies the precedence; the baseline manifest records which defaults files the baseline ships (`SourceManifest::ships`). Instead of only reporting, `templates --update` refreshes both catalogs from their source (`refresh_defaults`, decision with user); a failed refresh keeps a cached copy with a warning. The baseline fetch never replaces the cached defaults files, so a baseline's copy cannot override `agents.uri`; a layer's own `agent-defaults.yml` still replaces its cached one. `test_templates_update_refreshes_the_defaults_catalogs_by_precedence`, `test_fetch_takes_git_sources_with_ref_and_path`, `test_fetch_catalog_keeps_the_baselines_defaults_and_takes_a_layers_own`.

---

## 5. Workspace state

### 5.1 Tracker file

`.slopctl/tracker.yml` maps a workspace-relative, forward-slash path to `FileMetadata`. Since v25.0.0 it is written as `format: 2` with the entries under `files`, sorted by path; the bare map older versions wrote (format 1) is still read and rewritten on the next save ([SPEC-13](#spec-13)):

| Field | Meaning |
|---|---|
| `original_sha` | SHA-256 of what slopctl wrote. For copied files: the source's SHA. For AGENTS.md: the assembled content's SHA. A sync of AGENTS.md parts or a changelog header leaves it alone, so an edited file stays edited. |
| `template_sha` | Written by `merge` until v27.0.0 for a merged file: the template SHA it was based on. Read, never written: loading moves it into `original_sha`, so the merged content reads as `Modified` against its template and is kept like any edit. |
| `template_version` | Catalog `version` at install. Entries with `0` and no owners and no origin came from the removed registration and are dropped on load. |
| `installed_date` | RFC 3339 timestamp. |
| `lang`, `agent` | Owner arrays, sorted and unique. |
| `ref_count` | Always `lang.len() + agent.len()`, recomputed on load and on every change (`normalize_ownership`). |
| `category` | Catalog section the file came from. |
| `origin` | Template system id. None for AGENTS.md, overlay files and migrated entries. |
| `parts` | AGENTS.md (since v26.2.0): the SHA-256 of the text of each fenced part slopctl wrote, by part key ([section 6.1](#61-assembly)). Changelog-protected files (since v26.4.0): the SHA-256 of the header slopctl wrote or found matching its template, under `head` (CRLF read as LF). Omitted when empty. Older slopctl versions ignore it. |

Paths outside the workspace are stored as absolute keys (`FileTracker::to_relative_key`). Only an older slopctl wrote such entries, through `$userprofile` targets; v24.0.0 installs nothing outside the workspace.

A single entry that does not parse is skipped with a warning. A tracker that declares a newer format is an error and is never overwritten. An unreadable tracker loads as empty with a warning that names the backup. The next save moves it to `tracker.yml.bak` instead of overwriting it. The save prints nothing; until v23.4.10 it also printed "Backed up unreadable tracker".

Categories written today: `main`, `agent`, `language`, `skill`, `integration`, `preamble`, `principles`, `mission` (section entries with real targets, `tracker_category_for_section`), and, in trackers written before v23.3.6, `command` from the removed registration (such entries are dropped on load). Categories MUST come from the catalog section, never from path substrings.

### 5.2 File status

`FileTracker::check_modification`:

| Status | Condition |
|---|---|
| `NotTracked` | No entry. |
| `Deleted` | Entry exists, file does not. |
| `Unmodified` | File SHA equals `original_sha`. |
| `Modified` | File SHA differs. |

> <a id="spec-10"></a>**SPEC-10** · P0 · tracker · *verified*
>
> **Problem.** `original_sha` means "what slopctl last wrote". It does not record which template content that write was based on. After `merge` writes a merged file it records the merged SHA (`merge.rs:361`), so the file reads as `Unmodified`. The next bare `update` sees source SHA ≠ file SHA and refreshes it (`partial_update.rs:361-369`). `init` does the same (`template_engine.rs:1416`, plan `Copy`). The merged customizations are replaced by the plain template with no warning. Only changelog-protected files escape, because they are checked by marker.
>
> **Proposal.** Store two hashes per entry:
> - `template_sha`: SHA of the template source used for the last write or merge.
> - `installed_sha`: SHA of what slopctl wrote.
>
> The status then answers two separate questions: did the user edit the file (`disk ≠ installed_sha`), and is the file a plain copy of its template (`installed_sha == template_sha`). Automatic refresh (`init`, bare `update`) MUST only replace a file that is unedited **and** a plain copy. A merged file whose template moved on is reported as "merged, template changed, run `slopctl merge`". Old entries load with `template_sha = original_sha`.
>
> **Resolved in v23.3.4.** `original_sha` keeps its role as the installed hash, and an optional `template_sha` is stored only for merged files, so existing trackers load unchanged. `check_modification` reports the new `FileStatus::Merged`.
> - `init`: a merged file with an unchanged template gets `RefreshTracker`, which records owners and keeps both hashes. With a changed template it is treated like a modified file (`SkipModified`, `Copy` with `--force`, error when owners would be added).
> - Bare `update`: up to date while the template is unchanged; skipped with a `merge` hint when it changed; `--force` refreshes. Stale merged skill files are kept like modified ones.
> - Partial `update`: a selected merged file needs `--force`.
> - `merge`: records `template_sha` and skips unedited merges of the current template instead of calling the LLM again (`settle_current_merges`).
> - `doctor`: reports merged files as OK.
>
> **Superseded in v27.0.0**: `merge` and `template_sha` are retired; a file `merge` wrote loads as edited ([section 5.1](#51-tracker-file)).

### 5.3 Ownership

- `init` records owners from its flags. Language files get `[lang]`, agent files get `[agent]`. Integration and section files get no owners. Skills: see section 7.
- A file shared by two owners is only valid when the content is identical. If the incoming template SHA differs from the tracked one and the write would add a new owner, `init` fails preflight and points to `merge`.
- `remove --lang` / `--agent` release that owner on every tracker entry (`FileTracker::clear_owner`), not only on deleted files.

> <a id="spec-12"></a>**SPEC-12** · P1 · ownership
>
> **Problem.** `ref_count == 0` has two unrelated meanings. Integration and section files (`UPDATES.md`, workspace-target mission files) are installed with no owners because they belong to the workspace as a whole. Until v23.3.6 registered files also had no owners, so sweeps treated shared infrastructure and user files the same. Registration is gone ([SPEC-11](#spec-11)), but "no owners" still cannot tell a workspace-wide file from one that nothing needs. `--all` and `--agent` never collect `integration` or `command` entries; only `--purge` removes them.
>
> **Proposal.** Make the owner explicit. Add a `workspace` owner for files installed for every workspace (integration, sections, top-level skills). `ref_count == 0` then means only "nothing needs this file", and `remove` can rely on it.
>
> **Closed in v25.0.0 as superseded** (decision with user). Since tracks 2.1 to 2.4 no command decides by "no owners": skill copies follow the placement and their owners are informational ([section 10.2](#102-skill-placement-as-reconciliation)), `remove --lang`/`--agent` collect only files their owner owns, and `update` resolves integration and section files in every scope. "No owners" only marks registration leftovers when the tracker loads. No `workspace` owner was added. The `doctor` check that stayed on the roadmap shipped in v25.1.0 in a narrower form: an owner on an entry is installed by definition (10.1), integration and section files have no owners by design, and ownerless orphans were already `Unowned`, so doctor reports only a provided language or agent file whose entry lacks an owner the catalog provides it for (`Owners`), which `update` never repairs because it does not record owners for an up-to-date file. `test_doctor_records_owners_the_tracker_lacks_for_provided_files`.

> <a id="spec-13"></a>**SPEC-13** · P2 · tracker format
>
> **Problem.** The tracker is a `HashMap`, so key order changes between saves and committed trackers produce noisy diffs. The file has no format version. One malformed entry discards the whole file to `.bak`. A language or agent named `none` or `all` silently disappears from owner arrays because those are legacy sentinels.
>
> **Proposal.** Use a `BTreeMap`. Add `format: 2` at the top. Skip and report a malformed entry instead of the whole file. Reject `none` and `all` as language or agent names at catalog load.
>
> **Resolved in v25.0.0.** The tracker is a `BTreeMap` written as `format: 2` with `files`; format 1 still loads. A malformed entry is skipped with a warning (`parse_tracker`), a newer format is refused, and `none` and `all` are rejected as language or agent names by the strict loader and `templates --verify`. `test_tracker_is_saved_sorted_with_a_format_and_reads_the_old_layout`, `test_tracker_skips_a_malformed_entry_and_refuses_a_newer_format`.

### 5.4 Migration and registration

`TemplateManager::try_migrate_tracker` runs when `.slopctl/tracker.yml` does not exist and the legacy global `installed_files.json` does. Callers ignore its result. It is called from `status`, `doctor` (also `--smart`), `remove` (except `--source`), `update`, `merge` and `init`. Only commands that write files apply it: `init`, `update`, `merge` and `remove` outside a dry run, and `doctor --fix` without `--dry-run`. Dry runs and read-only commands only report how many entries are pending ([SPEC-48](#spec-48), since v23.3.9). It converts the legacy entries whose workspace equals the current directory. Agent owners are never set.

A file without a tracker entry belongs to the user. Nothing records it automatically. The only registration is in `init`: an untracked file at a catalog target that is byte-identical to its template is planned as `RefreshTracker` and recorded with owners, because "slopctl installed this" is then true.

Until v23.3.6 `try_migrate_tracker` also ran `FileTracker::adopt_untracked_files_from_catalog`, which recorded every file in every workspace skill and prompt directory, `AGENTS.md`, and file markers with their current SHA, `template_version: 0` and no owners. `FileTracker::new` drops such entries (`is_registration_leftover`: version 0, no owners, no origin), so those files are untracked again.

> <a id="spec-11"></a>**SPEC-11** · P0 · registration · *verified*
>
> **Problem.** Registered files look exactly like pristine slopctl installs with no owners. The consequences:
> - A bare `update` refreshes `Unmodified` files without `--force`. A user-written skill or prompt whose path matches a catalog target is overwritten.
> - `remove --purge` deletes every tracked file, including registered user prompts in `.claude/commands/` or `.github/prompts/`.
> - `remove --lang` deletes registered files in skill directories because they are "tracked".
> - `init` reports the misleading conflict "already owned by another language or agent".
> - `doctor` reports user files as `Orphaned`.
> - Registration runs from read-only commands. `slopctl status` in any directory writes `.slopctl/tracker.yml`. In `$HOME`, it registers `~/.claude/skills/*`.
> - The code comment at `file_tracker.rs:559` says agent instruction files are registered. `CLAUDE.md`, `.cursorrules` and `.github/copilot-instructions.md` are not markers, so they never are.
>
>
> **Proposal.**
> - Registration MUST NOT run implicitly. It becomes an explicit step (`slopctl doctor --fix`, or `init` when it finds no tracker, after printing what it will register).
> - Registered files get `origin: user`, which marks them as never being a plain template copy, even though they have no `template_sha` ([SPEC-10](#spec-10)). `update` and `init` treat them as modified. `remove` never deletes them.
> - Only files that match a catalog target are registered. Everything else in skill and prompt directories stays untracked and therefore untouchable.
>
> **Resolved in v23.3.6**, more strictly than proposed. There is no explicit registration step and no `origin: user`, because a registered user file would behave exactly like an untracked one, which every command already respects ([SPEC-39](#spec-39)).
> - `adopt_untracked_files_from_catalog` is deleted. `try_migrate_tracker` only converts the legacy global tracker, so read-only commands no longer create `.slopctl/tracker.yml`.
> - `init` records an untracked file only when it is byte-identical to its template. A differing one is still a preflight error, now with a hint to use `merge` or move the file aside.
> - Entries an earlier version registered are dropped when the tracker loads (`FileMetadata::is_registration_leftover`), so `update` and `remove` treat those files as the user's again.
> - Migration of the legacy JSON stays automatic but MUST NOT run in dry-run mode.

> <a id="spec-14"></a>**SPEC-14** · P1 · atomicity
>
> **Problem.** `init` writes AGENTS.md, then directories, then files, and saves the tracker once at the end (`template_engine.rs:1517-1527`). `update` does the same. If a write fails halfway, the files already written are on disk but untracked. The next `init` fails preflight with "exists but is not tracked", which `--force` cannot override. `remove` calls `remove_entry` before the delete (`remove.rs:497`), so a failed delete leaves a file on disk that is no longer tracked.
>
> Since v23.3.5 `remove` drops a tracker entry only after the file was deleted.
>
> **Proposal.** Write a file, then record it. Delete a file, then unrecord it. Save the tracker after each step, or keep a journal and save once in a `Drop` guard. A failed run then leaves a tracker that matches the disk.
>
> **Resolved in v25.0.0.** `init` and every refresh (`apply_refresh`, used by `update`, `init` and `remove`) record each file right after writing or deleting it and save the tracker even when a step fails. `test_a_failed_init_still_records_what_it_wrote`.

---

## 6. AGENTS.md and protected files

### 6.1 Assembly

Since v25.0.0 AGENTS.md is assembled from the full installed state ([SPEC-16](#spec-16)): the fragments of every installed language and agent still in the catalog, plus the run's own `--lang`/`--agent`, go in; the other files of a language or agent are resolved only for the run's own. Duplicate fragments (two languages including one shared group) are taken once. The mission is `--mission` when given, else the stored `mission` key.

`generate_fresh_main` (`template_engine/markers.rs`):

1. Read the `main` template and drop every line that is `TEMPLATE_MARKER`, whatever its line ending.
2. Insert a `languages` group, so its marker is always filled, possibly empty.
3. A mission replaces the `mission` fragments with `## Mission Statement\n\n<text>`.
4. Fence every fragment (`parts::fence`): a begin line `<!-- {fragment <key>} -->`, the trimmed fragment text, and the end line `<!-- {/fragment} -->` (since v26.2.0). The key is the fragment's source relative to its template system (`template_layer::relative_source`), so a layer fragment that replaces a baseline fragment keeps its key; a custom mission is keyed `mission`. Overlays cannot define fragments, because their targets must start with `$workspace`.
5. For each category, replace every `<!-- {category} -->` with itself, a blank line, and the fenced fragments joined by blank lines. Categories without a marker in the template are dropped silently.

`parts::parse` finds the parts again: fence lines are compared trimmed, CRLF is read as LF, and a part's SHA covers the lines between its fences. A begin line inside an open part, an end line without an open part, an unclosed part and a repeated key are reported as problems; only complete parts count, and of two with one key only the first. `init` records the SHA of every part it wrote in the tracker's `parts`.

Categories are the section names: `preamble`, `principles`, `mission`, `languages`, `integration`, `agent`.

`handle_main_template` writes the result when there are fragments or a mission. Without them it copies the template as is, marker included. AGENTS.md is recorded as `main` with owners from the command's flags; a kept AGENTS.md gains them without being written (`FileTracker::add_owners`). It has no origin, because it combines every system.

### 6.2 Customized

Since v25.0.0 AGENTS.md uses the tracker status like every other file ([SPEC-15](#spec-15)):

| Where | Definition |
|---|---|
| `init` | Regenerates AGENTS.md while it is `Unmodified`; syncs the parts of a modified one (since v26.3.0, [section 6.4](#64-part-sync)); keeps an untracked or unreadable one. `--force` overwrites every case. |
| `status` | `from template` (unmodified), `customized` (modified), `not installed by slopctl` (untracked). |
| `remove --purge` | Keeps every AGENTS.md that is not `Unmodified` unless `--force`. |
| `doctor` | `Unmerged` when the file is `Unmodified` and still has the marker on a line of its own (`has_template_marker`). |
| `update` | Since v26.3.0 ([SPEC-52](#spec-52)): regenerates a missing, deleted or `Unmodified` AGENTS.md whose assembly changed, syncs the parts of a modified one, and skips an untracked one, a symbolic link and a changelog-protected one like any other file (`classify_refresh`, never forced for the whole file). Since v27.0.1 such a skip has its own line (`agents_md::MainSkip`): an untracked AGENTS.md is the user's file, so neither `diff` nor `update --force` touches it; only `init --force` replaces it. Before v26.3.0 it never touched AGENTS.md. |
| `remove --lang`/`--agent`/`--all` | Since v26.3.0: removes the parts of the released owners ([section 6.4](#64-part-sync)); an unedited file stays `Unmodified`. AGENTS.md itself goes only with `--purge`. |

A file that cannot be read counts as customized.

> <a id="spec-15"></a>**SPEC-15** · P1 · AGENTS.md
>
> **Problem.** Three definitions of "customized" disagree. An AGENTS.md the user edited but whose marker is still present shows as "(from template)" in `status`, passes `doctor`, and is deleted by `remove --purge` without `--force`. Marker stripping matches `\n` only, so a template with CRLF line endings keeps its marker and is never considered customized.
>
> **Proposal.** AGENTS.md uses the same two-hash status as every other file ([SPEC-10](#spec-10)). The template marker keeps one job: signalling to humans and `doctor` that a raw template was never assembled. Marker detection is line-based and accepts CRLF.
>
> **Resolved in v25.0.0.** `init`, `status` and `remove --purge` judge AGENTS.md by its tracker status ([section 6.2](#62-customized)); `is_file_customized` is gone. `has_template_marker` and the assembly compare whole lines, trimmed, so CRLF templates work. `test_init_keeps_an_edited_agents_md_and_points_to_merge`, `test_status_reports_where_agents_md_comes_from`, `test_assembly_drops_a_crlf_template_marker`.

> <a id="spec-16"></a>**SPEC-16** · P1 · AGENTS.md
>
> **Problem.** AGENTS.md is assembled only from the current command's flags.
> - `init --agent X --force` wipes the languages section because no `--lang` was given.
> - `init --lang B --force` drops language A's fragment.
> - Leaving out `--mission` restores the template's mission.
> - Without `--force`, AGENTS.md is skipped as customized, so a second language's fragment never arrives.
> - `merge` without `--lang` assembles AGENTS.md with an empty languages section and asks the LLM to merge against that ([SPEC-36](#spec-36)).
>
> There is no way to regenerate AGENTS.md for a workspace with two languages.
>
> **Proposal.** AGENTS.md is always assembled from the full installed state: every installed language's fragments, every installed agent's fragments, and the stored mission. `--mission` is stored in `.slopctl/config.yml` (or the tracker) when given. `init --lang B` on a workspace with language A adds B's fragment through `merge` when AGENTS.md is modified, or by regenerating it when AGENTS.md is still a plain assembly.
>
> **Resolved in v25.0.0.** Resolution collects the fragments of every installed language and agent plus the run's own ([section 6.1](#61-assembly)). The mission is stored in the workspace `config.yml` (`mission` key). `init` regenerates an unedited AGENTS.md and keeps an edited one with a `merge` hint, recording the new owners (decision with user: no LLM call from `init`). `test_agents_md_is_assembled_from_every_installed_language_and_the_stored_mission`.

### 6.3 Changelog-protected files

- A file is protected when a trimmed line equals `<!-- {changelog} -->` (`template_engine::is_changelog_protected`).
- No command writes below the marker, under any flag; `remove --purge --force` deletes the whole file.
- `init` never writes a protected file.
- Since v26.4.0 `update` (full and `--file`, also a file selected through `--skill`) keeps the header, the part above the marker, in sync with the template's header (`template_manager/changelog.rs`); a template without a marker is all header. The header is the part `head` and goes through the AGENTS.md part table ([section 6.4](#64-part-sync), the fenced and provided rows): refreshed while unedited, recorded when it equals the template, kept when edited, and reported only while the template's header differs from the recorded one (since v27.1.0, [SPEC-53](#spec-53)). `--force` replaces an edited header; partial `update` on an edited header without `--force` fails like any customized target. Before v26.4.0, `update --file` on a protected file was an error and only `merge` refreshed the header.
- Without a recorded header, a file whose whole content is still what slopctl wrote has an unedited header; any other file counts as edited until its header equals the template and is recorded. A symbolic link is never written, as everywhere ([SPEC-49](#spec-49)).
- `remove` and `remove --purge` keep the whole file; `--purge --force` deletes it.

> <a id="spec-17"></a>**SPEC-17** · P1 · changelog protection
>
> **Problem.** The checks are not uniform.
> - `merge` splits on a raw substring (`merge.rs:463-470`). A document that mentions the marker as example text, like the `recent-updates` skill, is cut at the first mention, and template changes below it are never merged.
> - `update --file` checks the source for the marker (`partial_update.rs:138`); every other path checks the target.
> - `update --skill` refreshes skip the check entirely.
>
>
> **Proposal.** One function decides protection, line-based, on the target. `merge` splits with the same function. Skill files go through the same check.
>
> **Partly resolved in v23.5.0.** `merge` splits with `template_engine::split_at_changelog`, which cuts at the first line whose trimmed text is the marker, the rule `file_contains_changelog_marker` uses. A mention of the marker in running text no longer cuts the document. The `update --file` source check and the unchecked `update --skill` path are still open.
>
> **Resolved in v25.0.0.** Partial update checks the selected targets, files and skill files alike, with `is_changelog_protected`; the source check is gone, so a missing changelog file can be created again. `test_update_file_updates_md_is_rejected`.

> <a id="spec-52"></a>**SPEC-52** · P1 · AGENTS.md
>
> **Problem.** Template changes reach a customized AGENTS.md, and the part of a changelog file above the marker, only through `merge`, which needs an LLM and an API key. `update` never touches either file, and AGENTS.md is `Modified` soon after install because the template tells agents to edit it. A skill added to the catalog (v26.1.0, `github-workflow`) reaches existing workspaces through `update`, but its AGENTS.md fragment does not.
>
> **Proposal.** `update` keeps the parts of these files that slopctl wrote in sync: fenced fragments with a SHA per part in the tracker, a pure decision table, the user's text never written. A read-only `diff` shows what a kept part would change. `merge`, `doctor --smart` and the model catalog are retired (decision with user, 2026-12-22). Plan: [MERGE-RETIREMENT-PLAN.md](MERGE-RETIREMENT-PLAN.md).
>
> **Partly resolved in v26.3.0.** AGENTS.md: `update`, `init` and `remove` sync its parts ([section 6.4](#64-part-sync)); a workspace from before the fences registers its unfenced fragments on the first `update`. The changelog header is still open (plan phase 3).
>
> **Resolved in v26.4.0.** `update` keeps the header of a changelog file in sync ([section 6.3](#63-changelog-protected-files)), full and `--file`, with the same part table. `test_update_refreshes_the_changelog_header_and_never_the_log`, `test_update_file_updates_md_refreshes_only_the_part_above_the_marker`. `test_update_brings_new_and_changed_sections_into_an_edited_agents_md`, `test_update_registers_the_sections_of_an_agents_md_written_before_fences`, `test_remove_lang_takes_its_sections_out_of_an_edited_agents_md`.

### 6.4 Part sync

Since v26.3.0 an edited AGENTS.md is kept in sync part by part (`template_manager/agents_md.rs`). The file's recorded SHA does not change, so the file stays `Modified` and `init` never regenerates it whole; only the recorded `parts` change. A file with a broken fence ([section 6.1](#61-assembly)) is not synced and is listed as skipped.

The fragments come from `template_engine::main_fragments`: a mission (given, or the stored `mission` key) first, replacing the catalog's mission fragments, then the catalog's fragments in order. Every key the catalog provides, the file fences or the tracker records gets one decision (`decision::plan_part`, pure, table-tested over every combination):

| Provided | Fenced | Facts | Action |
|---|---|---|---|
| yes | yes | unedited, equals the catalog text | nothing |
| yes | yes | edited, equals the catalog text | record its SHA |
| yes | yes | unedited, catalog text changed; or edited and `--force` | replace the part |
| yes | yes | edited, catalog text differs from the recorded SHA | keep, report |
| yes | yes | edited, catalog text equals the recorded SHA | keep, no report |
| yes | no | recorded (the user deleted it), catalog text differs from the recorded SHA | keep deleted, report; `--force` inserts it |
| yes | no | recorded, catalog text equals the recorded SHA | keep deleted, no report; `--force` inserts it |
| yes | no | not recorded, its text is in the file verbatim | fence the text and record it (registration) |
| yes | no | not recorded, a heading outside every part starts with the words of its first heading | keep the unfenced copy, report, under any flag |
| yes | no | not recorded, not in the file | insert |
| no | yes | edited, without `--force` | keep, report |
| no | yes | otherwise | remove the part and the blank line above it |
| no | no | recorded | drop the record |

"Edited" means the part's SHA differs from the recorded one, or nothing is recorded. Headings are compared by words (`parts::heading_words`): lowercase, without `#` marks, emphasis and punctuation, and a heading in the file counts when its words begin with the fragment heading's words, so `## **Commit Protocol (CRITICAL)**` is a copy of `## Commit Protocol` but `## GitHub` is none of `## Git` (since v27.0.1; v27.0.0 compared the trimmed line exactly and inserted an extended section a second time). A new part goes after the last part of its section that stays, else right after the section marker; without the marker it is reported and left out. `parts::Document` changes only the lines of the parts it replaces, removes or inserts, and keeps CRLF line endings.

`remove` runs the same table in removal mode: parts the remaining installed set still provides are left alone, so only the parts of released owners go. It reads the stored mission, so the `mission` part is never taken for a dropped one.

The recorded SHA of a kept part stays the catalog text slopctl last wrote (or the user last resolved), never the user's text: it is the part's base. Since v27.1.0 a kept edit or deletion is reported, and shown by `diff`, only while the catalog text differs from the base ([SPEC-53](#spec-53)); a part the catalog dropped is always a template change. `slopctl resolve` records the catalog text as the new base ([section 8.12](#812-resolve)).

> <a id="spec-53"></a>**SPEC-53** · P2 · review
>
> **Problem.** A fragment with placeholders (`[Describe your project here]`) is meant to be filled in on project init. Once it is, `diff` shows the section on every run, reverting the user's text to the placeholders, and `update` reports it as kept on every run, though the template has nothing new for it. The same holds for every edited file whose template never changed: `diff` compared the workspace with the template, so it played the user's own edits back.
>
> **Proposal.** Use the base the tracker already keeps. An edit is reported and shown only while the template differs from the base; `diff --all` keeps the full comparison. A new `slopctl resolve` records the template as the base after the user reviewed a change, without writing the user's text. Rejected: a catalog flag for fill-once fragments, because `templates.yml` rejects unknown keys and an older slopctl fetching the newest starter would fail to load it; and detecting placeholders by pattern, which is fragile.
>
> **Resolved in v27.1.0** (decision with user, 2026-12-22). `decision::plan_part` has `KeepCustomized` and `StayDeleted` for edits and deletions whose catalog text equals the base, `decision::classify_refresh` has `RefreshBucket::Customized` for modified files whose template SHA equals `original_sha`; none is reported, and `update` counts the files as up to date. `diff` shows what `update` writes and reports, `diff --all` what `update --force` writes; `resolve` records what `diff` shows for edits. `test_filled_in_placeholders_stay_out_of_diff_and_update_until_their_template_changes`, `test_resolve_records_reviewed_changes_and_keeps_the_users_text`, `test_resolve_hands_a_dropped_edited_section_to_the_user`.

---

## 7. Skills

This section answers the question this spec was started for: which skill copies exist, where, and why.

### 7.1 Sources of skills

| List | Purpose |
|---|---|
| `skills` (top level) | Skills every workspace gets. |
| `languages.<L>.skills`, including skills from included shared groups and languages | Skills for a language. |
| `agents.<A>.skills` | Skills one agent needs, for example `init-session` for agents without a prompt workflow. |

### 7.2 Placement

Since v25.0.0 placement is a pure function of the catalog and the installed set ([section 10.2](#102-skill-placement-as-reconciliation), `src/placement.rs`). The installed set is the tracker's installed languages and agents, plus the `--lang`/`--agent` of an `init` run. `target` omitted or the bare string `$workspace` means "use placement"; any other target is used as is.

The **shared directory set** of a skill `S`:

1. `.agents/skills/` if no agent is installed, or an installed cross-client reader uses the shared copy of `S`.
2. The `skill_dir` of every installed native-only agent that uses the shared copy of `S`.

An agent **uses** the shared copy unless its own skill list has a skill named `S`: then it overrides `S` and gets its variant instead ([SPEC-27](#spec-27)). If no installed agent uses the shared copy and agents are installed, the shared copy is not placed.

| Skill list | Target | Copies go to | Owners on each copy |
|---|---|---|---|
| top level | placement | the shared directory set | `agent`: the installed agents that read the directory |
| language `L` (incl. includes), for every installed `L` the catalog still has | placement | the shared directory set | `lang: [L, ...]` (every requiring language), `agent`: the readers |
| agent `A`, for every installed `A` | placement | A's `skill_dir` | `agent: [A]` |
| any | full path | that path | as for the list |

Owners are informational: they record who needs the copy and are replaced on every reconciliation (`FileTracker::assign_owners`). Deletion never looks at them. A skill copy owned by an agent keeps that agent installed, so an agent that ships only skills, or reads only shared copies, counts as installed. Copies with the same source and directory are merged; a different source for the same directory is a duplicate-target error in `init`'s preflight.

### 7.3 Lifecycle

`init`, `remove` and bare `update` reconcile the tracked copies of every **catalog** skill against the placement of the installed set after the command (`stale_skill_copies`, `plan_refresh`):

| Copy | In the placement | Not in the placement |
|---|---|---|
| missing | created | nothing |
| tracked, unedited | refreshed when the template changed | deleted |
| tracked, modified | kept, reported | kept, reported; deleted with `--force` |
| untracked | kept, reported; replaced with `--force` | never touched |

| Event | Behavior |
|---|---|
| `init --lang L` / `init --agent A` | Reconciles against the installed set plus L or A. Adding a native-only agent moves every shared skill into its directory, adding a cross-client reader places the shared copies; there is no separate hydration step. |
| bare `update` | Reconciles against the installed set, whatever the `--lang`/`--agent` narrowing. |
| `update --skill S` | Refreshes S's copies in the placement and deletes its copies outside it. Blocks on modified or untracked targets without `--force`. |
| `remove --agent A` / `--lang L` / `--all` | Reconciles against the installed set without A, L, or any agent. Copies are created when the remaining set needs them, for example in `.agents/skills/` after the last agent is removed. The preview and the confirmation list these changes. |
| skill removed upstream | An orphan: not reconciled. `doctor` reports it as `Orphaned`; `remove` cleans it up by owners and location as before. |
| user-added skill | Every command treats it as the user's: never registered, never deleted ([SPEC-11](#spec-11)). |

### 7.4 Problems

> <a id="spec-18"></a>**SPEC-18** · P1 · terminology · *verified*
>
> **Problem.** "Adopt" means three things:
> 1. `FileTracker::adopt_untracked_files_from_catalog`: recording files that already exist on disk.
> 2. The old copy from `.agents/skills/` into a native directory, replaced in v22.1.0 by placement and hydration. It survives in a comment (`template_engine.rs:1207`) and in test names (`test_init_cross_client_then_native_adopts_skills`, `test_remove_lang_removes_adopted_native_agent_skill_copies`).
> 3. "Workspace adoption" for `prompt_dir` targeting in an old UPDATES.md entry.
>
> Nobody reading the code can tell which one a message or a test refers to. The skill model built on top of them has no single rule for who owns a copy.
>
> **Proposal.** Retire the word. Use **registration** for (1) and **placement** for (2). Rename the function, the console message ("Adopted N existing file(s)") and the two tests.
>
> **Resolved in v23.3.6.** The registration function and its console message are gone ([SPEC-11](#spec-11)). The comment and the two tests now say placement (`test_init_cross_client_then_native_places_skills`, `test_remove_lang_removes_native_agent_skill_copies`). The word no longer appears in the code or the README; old UPDATES.md entries keep it, since the log is append-only.

> <a id="spec-19"></a>**SPEC-19** · P1 · installed agents · *verified*
>
> **Problem.** Two definitions of "which agents are here" are in use.
> - Markers decide placement, the agent scope of `update` and `merge`, the last-reader check in `remove`, and `status`.
> - Tracker ownership decides the `init` no-op guard and `update`'s gate on creating agent files.
>
> The split leaks. Bare `update` creates missing skill files for every detected agent, because the creation gate only checks `category == "agent"` (`partial_update.rs:589-592`) and skills are `skill`. The top-level copies it writes record the detected agent as an owner (`template_engine.rs:1201`, `partial_update.rs:464`). That makes the agent installed, so the **next** `update` creates its `CLAUDE.md` and prompts. A user who once opened Claude Code in the repository gets Claude's files after two updates. The existing test runs `update` once and misses this. `merge` without `--agent` creates instruction and prompt files for any detected agent outright.
>
> **Proposal.** One definition: installed means "owns a tracker entry" ([section 10.1](#101-one-definition-of-installed)). Placement, `update`, `merge`, `remove` and `status` use the installed set. Markers are hints only: `status` shows "detected, not installed: claude (run `slopctl init --agent claude`)".
>
> **Resolved in v25.0.0.** Installed means owning a tracker entry, everywhere. `effective_agent_scope` takes the installed agents, so bare and partial `update`, `doctor`'s orphan check and `merge` scope over them; `--agent` must be installed in all of them (`Owner::require_installed`). Placement uses `UpdateOptions.installed_agents` plus `--agent` instead of markers. `remove`'s last cross-client reader check reads the tracker, and its skill-directory search covers every catalog agent. With marker-scoped agents gone, `update`'s per-agent creation gate (`may_create_missing`, `RefreshBucket::SkipAgent`) could never trigger and was removed. Markers remain hints in `status` only ([SPEC-46](#spec-46)). `test_a_marker_directory_never_installs_an_agent` reproduces the two-update scenario.

> <a id="spec-20"></a>**SPEC-20** · P1 · skill ownership · *verified*
>
> **Problem.** Top-level skill copies take their owners from the running command's flags, on every copy in every directory (`template_engine.rs:1190-1204`). In this repository `.claude/skills/git-workflow` has `lang: [rust], agent: [claude]` and `.claude/skills/rust-coding-conventions` has `lang: [rust], agent: []`. As a result:
> - Whether `remove --lang L` deletes a top-level skill depends on whether `init` was called with `--agent`. The next `update` puts it back.
> - With one copy locally modified, `init --agent cursor` or `init --lang swift` fails preflight, because the write would add an owner to the modified copy.
>
>
> **Proposal.** Top-level skills are owned by the workspace ([SPEC-12](#spec-12)), never by a language or agent. They exist as long as the workspace has any slopctl install.
>
> **Resolved in v25.0.0.** Owners of skill copies come from the placement: requiring languages and agents plus the installed agents that read the directory, never the running command's flags. Reconciliation replaces them on every copy it keeps, including copies stamped by older versions, and a skill copy never causes an owner conflict in `init`'s preflight. `test_update_replaces_skill_owners_stamped_by_older_versions`, `test_skills_follow_the_installed_agents`.

> <a id="spec-21"></a>**SPEC-21** · P1 · skill ownership
>
> **Problem.** Language-skill copies in a native-only agent's directory carry `lang: [L]` and no agent owner. Removing the agent does not release anything, so v22.0.1 added "delete everything physically inside the agent's directories" (`in_agent_dir` in `remove.rs`). Until v23.3.5 that rule also deleted untracked files and modified copies ([SPEC-39](#spec-39)); it now applies to tracked, unedited files only, but deletion is still decided by location instead of need. The ownership arrays cannot express "this copy exists because language L needs the skill **and** agent A reads this directory".
>
> **Proposal.** Derive the need for a copy instead of storing it ([section 10.2](#102-skill-placement-as-reconciliation)). A copy is needed when at least one requirer (language, agent, workspace) needs the skill **and** at least one installed agent reads the directory (or no agent is installed and the directory is `.agents/skills/`).
>
> **Resolved in v25.0.0.** Whether a copy exists is derived from the placement ([section 10.2](#102-skill-placement-as-reconciliation)); the by-location rule for skills is gone. Copies of orphaned skills (no longer in the catalog) keep the old owner and location rules.

> <a id="spec-22"></a>**SPEC-22** · P0 · update · *verified*
>
> **Problem.** With `--agent X`, bare `update` resolves only X. It then collects the names of resolved skills and treats every tracked copy of those names outside the new set as stale (`partial_update.rs:316-319`, `collect_stale_skill_files` at `:634`). codex, vibe, goose and cline all ship an `init-session` skill, so `update --agent codex` deletes `.vibe/skills/init-session`, `.goose/skills/init-session` and `.cline/skills/init-session`. `update --agent codex --skill init-session` does the same. Reproduced: after `init --agent codex` and `init --agent vibe`, `update --agent codex --dry-run` lists `.vibe/skills/init-session/SKILL.md` as stale.
>
> **Proposal.** Staleness is decided per directory against the full desired state, never against a narrowed candidate set. `--agent` and `--lang` narrow what gets written, not what is compared. With [section 10.2](#102-skill-placement-as-reconciliation) a copy is stale only when the full placement no longer contains it.
>
> **Resolved in v23.3.7.** `collect_stale_skill_files` treats a tracked skill file as stale only when neither the selected set nor the complete workspace resolution (`desired_targets`, no `--lang`/`--agent` narrowing) produces it. When `--agent` or `--lang` narrows the run, pruning is also limited to the skill directories the selected set writes to, so `update --agent codex` prunes a file dropped upstream from `.codex/skills/init-session/` but leaves `.vibe/skills/init-session/` to the next bare `update`. Both bare and partial update use the rule. The original reproduction (`init --agent codex`, `init --agent vibe`, `update --agent codex --dry-run`) no longer lists the vibe copy.
>
> **Changed in v25.0.0.** Skills are reconciled against the full placement in every run ([section 7.3](#73-lifecycle)), so a narrowed `update` prunes a file dropped upstream from every copy, never another agent's still-placed copy.

> <a id="spec-23"></a>**SPEC-23** · P1 · remove
>
> **Problem.** For an agent whose `skill_dir` is `.agents/skills` (possible through overlays and layers), `remove --agent` deletes the shared directory's contents by location. That includes every language and top-level skill, even while other cross-client readers remain installed. Since v23.3.5 untracked and modified files survive ([SPEC-39](#spec-39)), but slopctl's own unedited copies are still wiped. The message "Keeping .agents/skills (still in use by ...)" is printed anyway.
>
> **Proposal.** Covered by [section 10.2](#102-skill-placement-as-reconciliation): `remove` deletes only copies that are no longer desired and are unedited. Until then, `remove --agent` MUST skip the location sweep when `skill_dir` equals the cross-client directory.
>
> **Resolved in v25.0.0.** `remove --agent` no longer sweeps `.agents/skills/`; reconciliation keeps every copy another installed reader still needs. `test_removing_an_agent_that_owns_the_shared_directory_keeps_other_readers_copies`.

> <a id="spec-24"></a>**SPEC-24** · P1 · hydration
>
> **Problem.** Hydration covers one case out of four (section 7.3). It also iterates the installed languages without checking the catalog still has them, so `init --agent claude` fails once an installed language has been dropped upstream (`template_engine.rs:613-615`). Bare `update` filters correctly (`partial_update.rs:517`).
>
> **Proposal.** Remove hydration as a separate step. Placement after every `init` covers all agent and language changes ([section 10.2](#102-skill-placement-as-reconciliation)). Installed languages missing from the catalog are reported and skipped.
>
> **Resolved in v25.0.0.** Hydration is gone; every `init` reconciles against the full placement, which covers all four cases. Placement skips an installed language the catalog no longer has (best-effort hydration already did since the v23.5 refactor). `test_adding_an_agent_skips_a_language_that_left_the_catalog`.

> <a id="spec-25"></a>**SPEC-25** · P0 · `$userprofile`
>
> **Problem.** Skills with a `$userprofile` target live outside the workspace but are tracked by each workspace's tracker with an absolute key. `remove --lang`, `--all` and `--purge` delete tracked files, so removing a language in one repository deletes a global skill every other repository and the user's own setup depend on. A language skill with `target: '$userprofile'` also lands in a different directory depending on the `--agent` of the command, and bare `update` writes one copy per detected agent.
>
> **Proposal.** Workspaces do not own files outside the workspace. `$userprofile` targets are installed and refreshed, recorded with `scope: user` for reporting, and never deleted by `remove`, which lists them instead. For language and top-level skills, `$userprofile` resolves to `~/.agents/skills` plus each installed native-only agent's `userprofile_skill_dir`, independent of the command's flags.
>
> **Deletion resolved in v23.3.8.** `FileTracker::is_outside_workspace` recognizes such files by their absolute tracker key, so no extra `scope` field is needed. `split_user_owned` keeps them in every `remove` mode, also with `--force`, and lists them as "outside the workspace and possibly used by other projects; delete it yourself if unused". `update`'s stale-skill pruning skips them too. They are still installed and refreshed. **Still open (P1):** the flag-dependent routing of `$userprofile` language and top-level skills described above, which belongs to the placement model ([section 10.2](#102-skill-placement-as-reconciliation)). Before fixing it, check the roadmap item on whether `$userprofile` installs are still needed (`docs/ROADMAP.md`); removing the feature would close this part too.
>
> **Closed in v24.0.0 by removal.** slopctl installs only into the workspace. A `$userprofile` target or a `userprofile_skill_dir` is a load error, so the flag-dependent routing no longer exists. Files an older slopctl installed into the home directory keep the v23.3.8 protection and are never deleted.

> <a id="spec-26"></a>**SPEC-26** · P1 · update --skill
>
> **Problem.** In partial mode a URL skill definition matches any requested name that exists anywhere in `<cache>/skills/` (`skill_definition_matches_partial`, `template_engine.rs:687-707`). In a Swift workspace with a URL skill in Swift's list, `update --skill git-workflow` also resolves through Swift and records `lang: swift` on `git-workflow`. `remove --lang swift` can then delete it.
>
> **Proposal.** Fixed by [SPEC-05](#spec-05): once URL skills are rewritten to named local skills at fetch time, matching is by name only.
>
> **Resolved in v25.0.0** with [SPEC-05](#spec-05): `skill_pairs` matches requested skills by name only.

> <a id="spec-27"></a>**SPEC-27** · P2 · skill variants
>
> **Problem.** A cross-client reader with its own directory sees both `.agents/skills/S` and `<own dir>/S` when a top-level or language skill and an agent skill share the name S. `templates --verify` only warns. Which copy the agent uses is up to the agent.
>
> **Proposal.** Treat an agent-list skill with the same name as a top-level or language skill as an **override for that agent**: when the agent is installed, placement puts the variant into the agent's directory and the agent no longer counts as a reader of `.agents/skills/S`. If no other reader needs it, the shared copy is not created. `verify` explains the override instead of warning.
>
> **Resolved in v25.0.0.** Placement treats an agent-list skill named like a shared skill as that agent's override: the agent gets its variant and stops counting as a reader of the shared copy, which is not placed when no other installed agent needs it. `templates --verify` explains variants instead of warning. If an overriding agent's `skill_dir` is the shared directory and another reader still needs the shared copy, both resolve to one target and `init` reports a duplicate target. `test_an_agent_skill_overrides_the_shared_skill_of_the_same_name`.

---

## 8. Commands

Commands work on the workspace: the nearest directory at or above the current one that holds `.slopctl/`, searching no higher than the git root or the home directory, else the current directory (since v25.0.0, [SPEC-50](#spec-50)). `update`, `merge`, `remove` and `doctor` refuse to run outside a workspace; `init` creates one in the current directory; `status` reports that none was found. Exit code 0 means success; any error exits 1.

### 8.1 `templates`

```text
slopctl templates [-u|--update] [-l|--list] [-V|--verify] [--strict] [-f|--from <FROM>] [-n|--dry-run]
```

| Flag | Meaning |
|---|---|
| `-u`, `--update` | Fetch the baseline into the cache, refresh the agent catalog from its source, refetch every layer. |
| `-l`, `--list` | Show template systems, agents (with installed flag), languages with includes, skills, contributing layers, overrides. |
| `-V`, `--verify` | Validate the cache and compare it with its source. |
| `--strict` | With `--verify` only. An unreachable source is an issue instead of a warning (since v25.0.0, [SPEC-08](#spec-08)). |
| `-f`, `--from` | Source for `--update` and `--verify` (uri only). The source of every fetch is recorded in the cache manifest. |
| `-n`, `--dry-run` | With `--update` only (clap `requires`). Prints the sources of the catalogs and layers. |

At least one of `--update`, `--list`, `--verify` is required. When several are given they run in the order update, verify, list.

`--update` fetches with `fetch_catalog`. On failure it retries `templates.fallbackUri`.

`--verify` checks, in order:
1. YAML structure: version 2 to 5, `main.source` present, duplicate targets, skill-source conflicts.
2. File integrity: every referenced source exists.
3. Each layer: manifest matches config, id matches, version equals the baseline's, URL skills cached, integrity, freshness. Prints the override report.
4. Agent catalogs: mismatches between `templates.yml` and the agent catalog, overlays.
5. Baseline freshness, against `--from` or else the source recorded in the manifest; a recorded source that is not the configured one is noted. Git sources compare commits with `git ls-remote`, GitHub tree URLs the recorded commit with the newest commit of the catalog folder, local sources the recorded hash with a hash over every file (since v25.0.0), and archive sources the same hash after downloading and extracting the archive again (since v25.2.0). An unreachable source is a warning, an issue with `--strict`.

Any issue makes the exit code non-zero.

> <a id="spec-08"></a>**SPEC-08** · P2 · verify
>
> **Problem.** An unreachable source is a warning in `templates --verify` (`verify.rs:452`) and an error in `agents --verify` and `models --verify` (`catalog_file.rs:99`). Freshness for non-git sources compares only `templates.yml`, so changed skill files go unnoticed. `--from` is not remembered, so a `--verify` after `--update --from X` reports the cache as stale against the configured source.
>
> **Proposal.** Unreachable is a warning everywhere, with a non-zero exit only under a `--strict` flag. Non-git freshness compares a hash over every referenced file. The manifest records the uri actually fetched, and `--verify` without `--from` compares against that.
>
> **Resolved in v25.0.0.** An unreachable source is a warning in all three `--verify` commands; `--strict` makes it an issue (decision with user). A local source is compared by `utils::hash_tree` over every file, recorded at fetch time as `SourceManifest::content_hash`. A GitHub tree URL records the newest commit touching its folder (`GitHub::latest_commit`, one API call) instead of hashing a tarball (decision with user). Without `--from`, `--verify` uses the recorded source (`verification_source`); the defaults catalogs record theirs in `.agent-defaults-source.yml` and `.model-defaults-source.yml`. `test_freshness_of_a_github_source_compares_the_newest_commit_of_its_directory`, `test_verify_without_from_uses_the_recorded_source_and_notes_another_configured_one`, `test_verify_reports_the_first_issue`.

> <a id="spec-09"></a>**SPEC-09** · P2 · list
>
> **Problem.** `templates --list` treats only top-level skills as template skills (`list.rs:365-375`), so installed language and agent skills appear again as extra "(installed)" entries.
>
> **Proposal.** Group skills by the list that defines them and mark which ones are installed.
>
> **Resolved in v25.0.0.** `templates --list` lists each skill under the list that defines it, marks installed ones, and shows only skills no list defines any more under "Installed Skills Not in the Catalog". `test_templates_list_shows_each_skill_once_and_marks_installed_ones`.

### 8.2 `agents`

```text
slopctl agents [-u] [-l] [-V] [--strict] [-f <FROM>] [-n]
```

Same flags and rules as `templates`. `models`, which managed `model-defaults.yml` the same way, was retired in v27.0.0 ([section 4.3](#43-model-defaultsyml)); through 27.x a hidden `models` command exits with the retirement note.

- `--update` copies `agent-defaults.yml` from a local file, a local folder, a GitHub tree URL, a git URL (with `ref` and `path`), or an archive URL (with `path`, since v25.2.0), chosen by the precedence in section 3.3, falling back to `agents.fallbackUri`. The source is recorded next to the file.
- `--list` prints the merged agent catalog including overlays (lenient loader).
- `--verify` parses the local file and compares it byte for byte with `--from` or else the recorded source. An unreachable source is a warning, an issue with `--strict`.

> <a id="spec-47"></a>**SPEC-47** · P2 · models
>
> **Problem.** `models --list` fails when `model-defaults.yml` is missing (`models.rs:71`), so its embedded-fallback branch never runs. LLM error messages tell the user to run `slopctl templates --update`, which does not refresh an existing model catalog ([SPEC-07](#spec-07)). `LlmClient::list_models` exists but no command calls it.
>
> **Proposal.** Fall back to the embedded catalog in `--list`. Point error messages to `slopctl models --update`. Either expose `list_models` (for example `models --list --remote`) or delete it.
>
> **`list_models` removed in v23.3.15.** `LlmClient::list_models` and its provider variants had no caller and were deleted together with the client's models endpoint. The `models_endpoint` catalog field stays, because `model-defaults.yml` is shared with slopctl-starter and `models --list` shows it. The `--list` fallback and the error hints are still open.
>
> **Resolved in v25.0.0.** No embedded catalog exists by design, so `models --list` without a catalog stays an error; it and every model-catalog error now point to `slopctl models --update`.
>
> **Superseded in v27.0.0** by the retirement of the model catalog ([section 4.3](#43-model-defaultsyml)).

### 8.3 `init`

```text
slopctl init [-l|--lang <LANG>] [-a|--agent <AGENT>] [-m|--mission <MISSION>] [-f|--force] [-n|--dry-run]
```

| Flag | Meaning |
|---|---|
| `-l`, `--lang` | One language to install. |
| `-a`, `--agent` | One agent to install. At least one of `--lang` and `--agent` is required. |
| `-m`, `--mission` | Mission text, or `@file` read relative to the current directory. Affects AGENTS.md only. Stored as the workspace `mission` (not in a dry run) and used by later runs without `--mission`. |
| `-f`, `--force` | Skip the no-op guard, overwrite a customized AGENTS.md, turn `SkipModified` into `Copy`, and replace untracked files at template targets (since v25.0.0, [SPEC-41](#spec-41)). Does not override owner-expanding conflicts, changelog protection or symbolic links. |
| `-n`, `--dry-run` | Show the plan, write nothing (see [SPEC-48](#spec-48)). |

Pipeline:
1. If the cache has no baseline, fetch it (with fallback) and fetch the agent catalog. With `--dry-run`, fail with a hint to run `templates --update` first: a dry run never fetches, so it has nothing to preview against (since v25.0.0, [SPEC-29](#spec-29)).
2. Fetch layers that are configured but not cached. With `--dry-run`, such a layer is an error with the same hint.
3. Migrate the legacy global tracker if no tracker exists (with `--dry-run`, only report pending entries).
4. **No-op guard.** Unless `--force`, fail when every requested language and agent is already installed.
5. The strict loader checks the baseline `version` (2 to 5), for every command since v25.0.0; a layer must match it.
6. Resolve files (`resolve_all_files`): sections, language files, integration files, agent directories, instructions and prompts, then agent, language and top-level skills. A local source missing from the cache is an error (since v25.0.0); a URL file that cannot be downloaded is a warning.
7. Preflight. Every hard error is collected; one error aborts the run before anything is written.

| Situation | Plan |
|---|---|
| Same target from two sources | error |
| Target is a symbolic link | `SkipSymlink`, under any flag (since v25.0.0, [SPEC-49](#spec-49)) |
| Target is a directory | error |
| Target missing | `Copy` |
| Target changelog-protected | `SkipChangelog` |
| Unmodified, tracked SHA equals source SHA | `RefreshTracker` (record owners only) |
| Unmodified, SHA differs, adds owners | error naming the current owners: the catalog gives the target two templates (since v27.0.0 without a `merge` hint) |
| Unmodified, SHA differs, no new owners | `Copy` |
| Deleted (tracked, missing) | `Copy` |
| Not tracked, identical to the source | `RefreshTracker` (records the file as installed) |
| Not tracked, differs, `--force` | `Copy` (since v25.0.0) |
| Not tracked, differs | error |
| Modified, `--force` | `Copy` |
| Modified | `SkipModified`: kept with a `slopctl diff` hint, new owners recorded (`FileTracker::add_owners`; decision with user, v27.0.0; before, gaining an owner was an error pointing to `merge`) |

8. With `--dry-run`, print the plan and stop.
9. Write AGENTS.md, assembled from the full installed state (an edited one gets only its parts synced, an untracked one is kept, unless `--force`; [section 6.2](#62-customized)), create directories, copy files, save the tracker.

> <a id="spec-28"></a>**SPEC-28** · P2 · init
>
> **Problem.** The `--lang` help says "use merge to add another", but `init --lang` is the documented way to add a language. The `--force` help says "without confirmation", but `init` never prompts. `--force` overwrites modified files but not untracked ones, while `update --force` overwrites both.
>
> **Proposal.** Help text: "--lang: language to install (repeat init to add another)", "--force: overwrite modified files and a customized AGENTS.md". Unify `--force` semantics ([SPEC-41](#spec-41)).
>
> **Resolved in v25.0.0.** The help reads "Programming language or framework to install (repeat init to add another)" and "Reinstall what is already installed, and replace files you modified, files slopctl did not install, and a customized AGENTS.md". `--force` was unified with [SPEC-41](#spec-41).

> <a id="spec-29"></a>**SPEC-29** · P2 · init
>
> **Problem.** `init --dry-run` with no cached baseline exits 0 without a preview (`main.rs:567-571`). With a newly configured layer it does not fetch the layer, and the strict loader then refuses it, so the dry run fails. Only `init` checks the catalog version, and only the baseline's. Only `init` creates agent `directories`. A missing source is silently dropped in full resolution and a hard error in partial resolution.
>
> **Proposal.** Dry runs fetch into a temporary cache when the real one is missing, so they can preview. Version checks happen in the loader for every system. `update` creates missing agent directories for installed agents. A missing source is an error in both modes, with `templates --verify` as the place to find it first.
>
> **Resolved in v25.0.0.** A dry run never fetches (decision with user, instead of a temporary cache): `init --dry-run` without a cache, or with a layer that is not fetched or whose configuration changed, fails with a hint to run `templates --update` first. `bom::require_supported_version` runs in the strict loader, so every command checks the baseline version and layers must match it. `update` creates the missing agent directories of its scope (`create_missing_directories`). A local source missing from the cache is an error in full and partial resolution; URL files keep warning in a full run. `test_update_creates_agent_directories_and_fails_on_missing_sources`, `test_init_merges_identical_file_entries_and_fails_on_missing_sources`, `test_fetch_layers_skips_cached_layers_previews_dry_runs_and_reports_failures`.

### 8.4 `update`

```text
slopctl update [--file <FILE>]... [-s|--skill <SKILL>]... [-l|--lang <LANG>] [-a|--agent <AGENT>] [-f|--force] [-n|--dry-run]
```

| Flag | Meaning |
|---|---|
| `--file` | Workspace path to refresh. Repeatable. Selects partial mode. |
| `-s`, `--skill` | Skill name to refresh. Repeatable. Selects partial mode. |
| `-l`, `--lang` | Replaces the installed languages, in bare and partial mode. Must exist in the catalog and be installed, else error with a `slopctl init --lang` hint (since v24.0.1, [SPEC-31](#spec-31)). |
| `-a`, `--agent` | Must exist in the catalog and be installed, else error with a `slopctl init --agent` hint, in bare and partial mode (partial since v25.0.0, [SPEC-19](#spec-19)). |
| `-f`, `--force` | Bare: overwrite modified and untracked files, delete modified stale skill files. Partial: allow modified and untracked targets. Replaces an edited changelog header, never the log below it. |
| `-n`, `--dry-run` | Show the plan, write nothing. |

`update` never fetches and reads only the local cache. Since v26.3.0 bare `update` keeps AGENTS.md current ([section 6.2](#62-customized), [section 6.4](#64-part-sync)), whatever `--lang`/`--agent` narrow: it is assembled from the full installed state and the stored mission. Its changes are listed per part, the parts it keeps as skipped lines that do not count as files; from v25.3.1 to v26.2.0 it listed AGENTS.md as a skipped file. Partial `update --file AGENTS.md` is an error that points to bare `update`.

**Bare update** (`update_full`, `partial_update.rs:282`):
1. Require the cache, migrate the legacy tracker, load the strict catalogs.
2. `resolve_workspace_sets`: every installed language (or `--lang`) crossed with every installed agent (or `--agent`).
3. Collect candidates keyed by normalized target (`candidates_of`). Identical sources collapse; two different sources for one target are an error naming both and their owners (since v25.0.0, [SPEC-34](#spec-34)).
4. Compute stale skill copies against the whole workspace ([SPEC-22](#spec-22)).
5. Classify each candidate:
   - Missing: create it. Only installed agents are resolved, so every candidate belongs to something `init` installed (until v25.0.0 an agent-category file needed an installed owner, a gate that marker-detected scope made necessary).
   - Changelog-protected: skip.
   - Unmodified or Deleted: refresh when the source SHA differs.
   - Modified or not tracked: refresh only with `--force`. Since v27.1.0 a modified file whose template SHA equals its recorded `original_sha` (`RefreshBucket::Customized`) is not reported and counts as up to date: its template has nothing new ([SPEC-53](#spec-53)).
6. Create the missing agent directories of the scope (since v25.0.0; a dry run lists them), write, prune stale copies (modified ones only with `--force`), save the tracker. A local source missing from the cache fails the run; a URL file only warns, since `update` never downloads.

Step 5 is `decision::classify_refresh`; `init`'s preflight uses `decision::plan_install` over the same target facts. A directory at a target fails both with "target '...' exists as a directory" (until v23.5.1 `update` failed on hashing it instead).

**Partial update** (`update_partial`, `partial_update.rs:45`):
1. Same setup. `resolve_workspace_sets` with the selectors: every installed language (or `--lang`) crossed with every installed agent (or `--agent`), as in bare update. Until v23.5.0 only the alphabetically first installed language was used ([SPEC-32](#spec-32)).
2. `--file` matches language files, integration files, agent instructions and prompts. `--skill` matches agent, language and top-level skills. A missing cached source is a hard error.
3. Errors: AGENTS.md selected; a file inside a skill directory (use `--skill`); no match (lists what exists). A selected target that holds the changelog marker, file or skill file, gets only its header refreshed (since v26.4.0, [section 6.3](#63-changelog-protected-files); from v25.0.0 it was an error, and the target decides since then, [SPEC-17](#spec-17)).
4. Any modified or untracked target without `--force` fails the whole run; an edited changelog header too.
5. Write, prune, save.

> <a id="spec-31"></a>**SPEC-31** · P1 · update
>
> **Problem.** `update --lang go` in a Rust workspace installs Go's files and records `go` as owner (`partial_update.rs:507-513`), without Go's AGENTS.md fragment. `--agent` is checked against the installed set; `--lang` is not. This breaks the rule "init installs, update refreshes".
>
> **Proposal.** `update --lang L` MUST fail when L is not installed, with the hint `slopctl init --lang L`.
>
> **Resolved in v24.0.1.** `resolve_workspace_sets` calls `FileTracker::require_installed(Owner::Lang, L)` after the catalog check, so bare and partial update both fail with "Language 'L' is not installed in this workspace. Use 'slopctl init --lang L' to install it." Bare update's `--agent` check uses the same method. `test_update_commands_never_install_a_language_or_agent` covers both modes.

> <a id="spec-32"></a>**SPEC-32** · P1 · update · *verified*
>
> **Problem.** Partial update uses `get_installed_language()`, which returns the alphabetically first installed language (`file_tracker.rs:411`). In a Rust and Swift workspace `update --skill swift-coding-conventions` fails with "No template match" unless `--lang swift` is given. Bare update iterates all languages.
>
> **Proposal.** Partial update resolves against every installed language, exactly like bare update, and filters by selector afterwards.
>
> **Resolved in v23.5.0.** `update_partial` calls `resolve_workspace_sets` with its selectors, the same resolution bare update uses, so every installed language takes part. `test_update_skill_resolves_every_installed_language` refreshes a Rust++ skill in a Rust++ and CppScript workspace without `--lang`.

> <a id="spec-33"></a>**SPEC-33** · P2 · update
>
> **Problem.** `update --file` searches only language, integration and agent entries (`template_engine.rs:881-952`). Preamble, principles and mission entries with real file targets can never be selected.
>
> **Proposal.** Search every non-fragment entry.
>
> **Resolved.** Partial update runs every section entry, preamble, principles and mission included, through the same selector filter (`resolve.rs`); `test_update_file_selects_section_files_with_real_targets` covers a principles file.

> <a id="spec-34"></a>**SPEC-34** · P1 · update
>
> **Problem.** Bare update keys candidates in a `BTreeMap` where the last insert wins (`partial_update.rs:307-314`). Two installed languages that provide different sources for one target never conflict; the one resolved last silently wins. `init` rejects the same situation.
>
> **Proposal.** Run the same duplicate-target check `init` runs. Identical sources merge owners; different sources are an error that names both owners.
>
> **Resolved in v25.0.0.** `candidates_of` (bare and partial `update`) collapses identical sources and rejects different ones with both sources and owners, `workspace` for files without owners. `test_update_rejects_two_languages_writing_one_target_differently`.

> <a id="spec-35"></a>**SPEC-35** · P2 · update
>
> **Problem.** Bare update reports untracked files at catalog targets as "local modifications preserved", which suggests slopctl installed them.
>
> **Proposal.** Report them separately: "exists but not installed by slopctl: <path> (use `--force` to replace it or `slopctl merge` to combine it)".
>
> **Resolved in v25.0.0.** `classify_refresh` puts untracked files in `RefreshBucket::SkipUntracked`, reported as "exists but not installed by slopctl; use --force to replace it or 'slopctl merge' to combine it". `test_update_reports_untracked_files_apart_from_modified_ones`.

### 8.5 `merge`

Retired in v27.0.0 (MERGE-RETIREMENT-PLAN phase 5, [SPEC-52](#spec-52)). It reconciled customized files with their templates through an LLM. Its jobs moved:

- AGENTS.md: `update`, `init` and `remove` sync the parts slopctl wrote ([section 6.4](#64-part-sync)).
- The header of a changelog file: `update` ([section 6.3](#63-changelog-protected-files)).
- Any other customized file: `slopctl diff` shows what the template would change, for the user or their coding agent to apply; `update --force` takes the template.

Through 27.x a hidden `merge` command accepts any arguments and exits non-zero with this note; from v28.0.0 it is an unknown command. Files `merge` wrote are recorded with a `template_sha`, which loading turns into an edited file ([section 5.1](#51-tracker-file)). The issues below describe the command as it was.

> <a id="spec-36"></a>**SPEC-36** · P1 · merge
>
> **Problem.** `MergeOptions.lang` is documented as "falls back to installed language from tracker" (`merge.rs:25`) but is passed through unchanged (`:114`). A plain `slopctl merge`:
> - assembles AGENTS.md with an empty languages section, so AGENTS.md is always "diverged" and the LLM merges against a template without language rules;
> - leaves out every language file and language skill.
>
>
> **Proposal.** Without `--lang`, merge covers every installed language. Without `--agent`, every installed (not detected) agent.
>
> **Resolved in v25.0.0.** `merge` loops over `effective_language_scope` (shared with `update`): every installed language, or an installed `--lang`. `test_merge_without_lang_covers_every_installed_language`.
>
> **Superseded in v27.0.0** by the retirement of `merge` ([section 8.5](#85-merge)).

> <a id="spec-37"></a>**SPEC-37** · P2 · merge
>
> **Problem.**
> - Every file that differs from its template goes to the LLM, including unedited files that a plain copy would refresh. That costs tokens and risks hallucinated changes. (Since v23.3.4, unedited merges of the current template are skipped.)
> - New files are created for agents that are only detected, bypassing the `update` gate ([SPEC-19](#spec-19)).
> - `Unchanged` never repairs a stale tracker SHA.
> - A truncated or failed merge still exits 0.
> - A leftover `.partial` blocks that file until the user deletes it by hand.
>
>
> **Proposal.** Merge only files that are modified ([SPEC-10](#spec-10)); refresh plain copies directly. Use the installed agent set. Record the SHA for `Unchanged`. Exit non-zero when any merge failed or was truncated. Offer `--resume` (use the partial) and `--discard-partial`.
>
> **Resolved in v25.0.0.** `settle_tracked` refreshes unedited copies without the LLM (`FileClass::Refresh`) and records the SHA of files that match their template again (`FileClass::Resync`). The agent set is the installed one ([SPEC-19](#spec-19)). Failed and truncated merges (`ChatResponse::is_truncated`) make `merge` exit non-zero after the tracker is saved. `--resume` and `--discard-partial` handle a leftover partial (`PartialHandling`). `test_merge_refreshes_unedited_files_without_an_llm`, `test_merge_records_the_sha_of_a_file_that_matches_its_template_again`, `test_merge_resumes_or_discards_a_leftover_partial`.
>
> **Superseded in v27.0.0** by the retirement of `merge` ([section 8.5](#85-merge)).

### 8.6 `remove`

```text
slopctl remove [-a|--agent <AGENT>] [-l|--lang <LANG>] [-s|--source <SOURCE>] [--all] [--purge] [-f|--force] [-y|--yes] [-n|--dry-run]
```

| Flag | Meaning |
|---|---|
| `-a`, `--agent` | Remove one agent. Conflicts with `--purge`. |
| `-l`, `--lang` | Remove one language. Conflicts with `--purge`. Combinable with `--agent`. |
| `-s`, `--source` | Remove every tracked file whose origin is this template system id. Conflicts with everything else. |
| `--all` | Remove every agent's files and every skill. Keeps AGENTS.md, without the agents' parts (since v26.3.0). |
| `--purge` | Remove everything slopctl installed, AGENTS.md included. Keeps a customized AGENTS.md and changelog-protected files. |
| `-f`, `--force` | Also delete modified tracked files. With `--purge`, also delete a customized AGENTS.md and changelog-protected files. Never deletes untracked files. Still asks for confirmation (since v25.0.0, [SPEC-41](#spec-41)). |
| `-y`, `--yes` | Answer the confirmation prompt with yes (since v25.0.0). |
| `-n`, `--dry-run` | Show what would be removed. |

Precedence: `--purge`, `--source`, `--all` (error with `--agent` or `--lang`), then `--agent`/`--lang` (at least one required).

What each mode collects:

Every mode passes its candidates through one gate before deleting (`split_user_owned`, since v23.3.5): untracked files and, since v23.3.8, files outside the workspace are kept, modified and merged files are kept unless `--force` is given, and kept files are listed with the reason.

| Mode | Candidates | Deleted when (after the gate) |
|---|---|---|
| `--agent A` | A's catalog instruction and prompt files on disk; tracked files owned only by A; files of orphaned skills in A's directories | inside A's directories, or no owners left |
| `--lang L` | L's catalog file targets; every tracked file owned by L except `main` and catalog skills | no owners left |
| `--all` | every agent's catalog files; every tracked `agent` entry; files of orphaned skills in every skill directory | always |
| `--source ID` | tracked files with `origin == ID` | always, except changelog-protected; entries for missing files are dropped |
| `--purge` | every agent's catalog files; every tracker entry; every skill directory; AGENTS.md | always, except customized AGENTS.md and changelog-protected files without `--force`; empty marker directories removed |

Copies of catalog skills are never candidates in these three modes: `remove` reconciles them against the placement of what stays installed ([section 7.3](#73-lifecycle), since v25.0.0). After `--agent` or `--lang`, the owner is released on every tracker entry; `--all` releases every installed agent. This also happens when no files are left to delete. `--purge` drops the entries of files that are gone and clears every owner of the files it kept. Dry runs and a declined prompt release nothing (since v24.0.2, [SPEC-38](#spec-38)).

> <a id="spec-39"></a>**SPEC-39** · P0 · remove · *verified*
>
> **Problem.** `remove` deletes files the user wrote.
> - `remove --agent A` deletes every file under A's `skill_dir`, tracked or not, modified or not (`remove.rs:133-162`, forced by `in_agent_dir` at `:492`).
> - The last-reader sweep counts untracked files in `.agents/skills/` as A's.
> - An untracked file at a catalog target (a `CLAUDE.md` or `.editorconfig` the user wrote) counts as unreferenced (`is_unreferenced` returns true for untracked paths, `file_tracker.rs:531`) and is deleted by `--agent` and `--lang`.
> - `--all` deletes every file in every skill directory.
>
> `remove --lang` keeps untracked files in skill directories, so the two modes follow opposite rules.
>
> **Proposal.** One rule for every mode except `--purge --force`: `remove` deletes only tracked files that are unedited. Modified tracked files are kept and listed with a `--force` hint. Untracked files are never deleted; they are listed as "left in place". `--purge` follows the same rule, and `--purge --force` deletes modified tracked files too, but still not untracked ones.
>
> **Resolved in v23.3.5.** `split_user_owned` runs on the candidates of every mode (`--agent`, `--lang`, `--all`, `--source`, `--purge`) after the changelog split and before the preview. Untracked files are kept with "not installed by slopctl", also under `--force`. Modified and merged files are kept with "modified, use --force to delete" unless `--force` is given, in every mode, so `--force` now also means "delete my edited copies" outside `--purge`. The `--lang` special case for catalog-shipped untracked files is gone. Until v23.3.6, workspaces without a tracker registered everything on disk before removal; [SPEC-11](#spec-11) removed that.

> <a id="spec-38"></a>**SPEC-38** · P1 · remove · *verified*
>
> **Problem.** Owners leak.
> - `remove --all` never releases owners (`remove.rs:524-533` runs only for `--agent` and `--lang`). AGENTS.md keeps its agent owners, so `init --agent X` afterwards fails the no-op guard and `update` still treats X as installed.
> - `remove --agent`/`--lang` returns early with "No files found" (`remove.rs:424-428`) before owners are released. If the user deleted the files by hand, the language or agent stays installed forever.
> - `--purge` leaves `.slopctl/tracker.yml` with entries for missing files and the owners of a kept AGENTS.md. The next `init` can hit the no-op guard.
>
>
> **Proposal.** Owner release runs in every mode, before the early return, and `--purge` deletes the tracker (or resets it to the kept files with no owners).
>
> **Resolved in v24.0.2.** `remove` builds its owner list before collecting files: the named agent and language, or with `--all` every installed agent (languages keep their files and stay installed). The "No files found" return releases them too and saves the tracker only when something changed, so a workspace without a tracker gets none. `--purge` resets the tracker to the kept files with no owners (`FileTracker::release_all`), also when nothing was left to purge. `FileTracker::clear_owner` now reports whether it released anything. Tests: `test_remove_all_releases_every_agent_owner`, `test_remove_releases_owners_when_the_files_are_already_gone`, `test_remove_purge_resets_the_tracker_to_the_kept_files`, `test_remove_purge_drops_entries_when_every_file_is_already_gone`.

> <a id="spec-40"></a>**SPEC-40** · P1 · remove
>
> **Problem.** The dry-run list and the confirmation prompt show every candidate as "will be deleted". The real run keeps some as "still referenced" (`remove.rs:513`), because owner release is not simulated.
>
> **Proposal.** Compute the final plan (deletions, kept files with reason, owner releases) once, then print it for dry run and confirmation, then execute exactly that plan.
>
> **Resolved in v25.0.0.** `remove` decides before its preview which candidates stay (`FileMetadata::remaining_owners` after the released owners, AGENTS.md only by `--purge`), lists them as "kept - still used by ..." in the dry run and the confirmation, and deletes exactly the rest. `test_remove_previews_exactly_what_it_deletes`.

> <a id="spec-42"></a>**SPEC-42** · P2 · remove
>
> **Problem.** Entries for files that are already missing are never pruned. Their owners are released and they stay with no owners. Because `update` recreates any target that is still tracked (`partial_update.rs:589-592`), a later `update` with the agent's marker present can bring back files of a removed agent.
>
> **Proposal.** `remove` drops entries for missing files it would have deleted. `update` never recreates an entry with no owners.
>
> **Resolved in v25.0.0.** `remove` drops the entries of missing files that only the removed owners had (`release_owners`). `update` resolves only installed languages and agents since [SPEC-19](#spec-19), so it never brings back a removed agent's file. `test_remove_drops_the_entries_of_files_that_are_already_gone`.

> <a id="spec-43"></a>**SPEC-43** · P2 · remove
>
> **Problem.** BoM paths are canonicalized and tracker paths are not (`remove.rs:99` against `:116`). With a symlinked directory in the workspace the same file can appear twice in the list.
>
> **Proposal.** Normalize every path through one helper that does not follow symlinks ([SPEC-49](#spec-49)).
>
> **Resolved in v25.0.0.** `remove` and `--purge` normalize every candidate and directory with one helper before deduplicating. Catalog paths are joined with the workspace; before, they were resolved against the process's working directory. `test_remove_lists_a_file_once_in_a_workspace_reached_through_a_symlink`. Whether `normalize_path` should follow symlinks stays with [SPEC-49](#spec-49).

### 8.7 `doctor`

```text
slopctl doctor [-f|--fix] [-n|--dry-run] [-v|--verbose]
```

| Flag | Meaning |
|---|---|
| `-f`, `--fix` | Restore `Missing` files from the template cache, strip the marker from `Unmerged` AGENTS.md, record the missing owners of `Owners` entries. |
| `-n`, `--dry-run` | Preview `--fix`. Requires `--fix` (since v25.0.0). |
| `-v`, `--verbose` | Print every checked file. |
| `--smart` | Retired in v27.0.0; through 27.x a hidden flag that exits with the retirement note. Until then it linted AGENTS.md with the LLM. |

| Issue | Condition | `--fix` |
|---|---|---|
| Missing | tracked, not on disk | restore from the cache; prune the entry when the catalog no longer provides the file; AGENTS.md is left to `update`, which recreates it; without a resolvable catalog the entry is kept |
| Unmerged | `main` file, unmodified, still has the template marker | strip the marker, keep line endings, record the new SHA; `update` then assembles the file |
| Owners | tracked, on disk, not `main` or `skill`, provided by the catalog for a language or agent its entry does not record (needs the cache; since v25.1.0) | add the missing owners (`FileTracker::add_owners`); the file is not touched |
| Modified | not `main`, not changelog-protected, SHA differs | none (`update --force` overwrites) |
| Orphaned | tracked, not `main`, not provided by the catalog for the installed set (needs the cache) | none |
| Unowned | an orphan no language or agent owns, so no `remove` reaches it | none |
| Outside | tracker key is an absolute path outside the workspace ([SPEC-25](#spec-25)) | none |
| Untracked | a file slopctl did not install sits at a provided target | none (`slopctl diff` shows how it differs, `update --force` replaces it) |
| Fence | a fragment fence in a `main` file that does not form a complete part ([section 6.1](#61-assembly); since v26.2.0) | none; repair the fence lines by hand |

Workspace-level findings (since v25.0.0, informational): a `tracker.yml.bak`; a configured layer that is not fetched or was fetched from another source; with the cache, an installed language or agent the catalog no longer has, and an agent whose marker directory exists but that is not installed; since v27.0.1 an AGENTS.md without a tracker entry, which `update` never syncs. The `--fix` hint is printed only when a fixable issue exists.


> <a id="spec-44"></a>**SPEC-44** · P2 · doctor
>
> **Problem.**
> - Two hints are wrong: "run `slopctl init --force` to overwrite" (`doctor.rs:250`), and "Run 'slopctl init' to re-merge..." (`:267`). `init` without flags exits with an error, and verb separation says `update --force` or `merge`.
> - `--fix` on `Missing` drops ownership instead of restoring the file.
> - `--dry-run` without `--fix` is silently ignored (no clap `requires`).
> - `fix_unmerged_template` rewrites with LF line endings and does not record a new SHA.
> - `doctor` does not check for: entries with no owners, absolute keys, a `.bak` tracker, stale or unfetched layers, catalog mismatches, untracked files at catalog targets, or detected-but-not-installed agents.
>
>
> **Proposal.** Correct the hints. `--fix` on `Missing` offers to restore the file with `update` and prunes only when the catalog no longer provides it. Add `requires = "fix"` to `--dry-run`. Preserve line endings and record the SHA. Add the missing checks.
>
> **Resolved in v25.0.0.** The hints point to `update --force` and `merge`. `--fix` restores a missing file from the cache (`plan_missing`), prunes it only when the catalog no longer provides it, leaves AGENTS.md to `merge`, and keeps the entry when no catalog resolves. `--dry-run` requires `--fix`. `fix_unmerged_template` keeps line endings and its SHA is recorded (`FileTracker::set_installed_sha`). New checks: unowned orphans, keys outside the workspace, untracked files at provided targets, a backed-up tracker, unfetched or stale layers, installed languages and agents the catalog lost, and detected agents that are not installed (`collect_catalog_issues`, `collect_notices`). `test_doctor_reports_workspace_level_findings`, `test_doctor_fix_prunes_files_the_catalog_dropped_and_leaves_agents_md_to_merge`, `test_doctor_reports_unfetched_and_stale_layers`.

> <a id="spec-45"></a>**SPEC-45** · P2 · doctor --smart
>
> **Problem.** The provider is resolved before checking that AGENTS.md exists. The response is not checked for truncation. A `[` in leading prose breaks the JSON slice. The `main` entry is picked in HashMap order. The module doc of `smart.rs` says it serves `init` too, which has no smart option.
>
> **Proposal.** Check the file first, request JSON with a schema or tool call, detect truncation, lint every `main` entry deterministically, fix the module doc.
>
> **Resolved in v25.0.0.** AGENTS.md is checked before the provider. A reply cut off at the token limit is an error. Instead of a schema or tool call, the parser is stricter: a fenced `json` block, or else the first complete top-level array of objects (`extract_issue_array`), so a `[1]` in leading prose no longer breaks it. The tracker is ordered since format 2 ([SPEC-13](#spec-13)), so the `main` entry is picked deterministically; `smart.rs` no longer exists and `doctor.rs`'s module doc names only `doctor`. `test_parse_smart_issues_finds_the_array_after_prose_and_in_fences`, `test_smart_doctor_lints_an_untracked_agents_md_and_reports_llm_errors`.
>
> **Superseded in v27.0.0** by the retirement of `doctor --smart`.

### 8.8 `status`

```text
slopctl status [-v|--verbose]
```

Prints the cache location, its version and the available agents and languages; whether AGENTS.md exists and is customized; installed agents (tracker owners); agents whose marker directory exists but that are not installed, as "Detected, not installed" with an `init --agent` hint; installed languages; installed skills grouped by name. `-v` adds a "Managed Files" list of every tracked file that exists (since v25.0.0; before, it also listed every agent catalog file on disk and AGENTS.md).

> <a id="spec-46"></a>**SPEC-46** · P1 · status · *verified*
>
> **Problem.** "Installed agents" comes from markers (`list.rs:172-179`), "installed languages" from the tracker. A repository where someone once ran Claude Code shows `claude` as installed. `status -v` lists the catalog files of every agent present on disk as managed, even files slopctl never wrote. Until v23.3.6 `status` also wrote a tracker through registration ([SPEC-11](#spec-11)); since v23.3.9 `status` writes nothing at all ([SPEC-48](#spec-48)).
>
> **Proposal.** Installed agents from the tracker. A separate line "Detected, not installed". Managed files from the tracker only. `status` is read-only.
>
> **Resolved in v25.0.0.** `status` takes installed agents from the tracker and prints "Detected, not installed: …" for marker-only agents (`detected_agent_names`). `status -v` lists only tracked files that exist. `templates --list` marks agents `(installed)` from the tracker as well.

### 8.9 `config`

```text
slopctl config [KEY] [-s|--set <KEY> <VALUE>] [-l|--list [-a|--all]] [-d|--delete <KEY>] [-g|--global]
```

Modes are checked in the order list, set, delete, get; with none of them, help is printed. See section 3 and [SPEC-03](#spec-03).

`--list` shows set keys only. `--all` (only with `--list`) adds every other key of the listed scope as `(not set)`: the single-value keys and the `uri`, `ref` and `path` of each configured template layer (`Config::keys`, and `EffectiveConfig::keys` for the merged view). Layer ids that are not configured have no keys to list.

### 8.10 `completions`

```text
slopctl completions <bash|fish|powershell|zsh>
```

Writes a clap_complete script to stdout.

### 8.11 `diff`

```text
slopctl diff [<PATH>]... [--name-only] [-a|--all]
```

| Flag | Meaning |
|---|---|
| `<PATH>` | Workspace paths to show; all of them when none is given. A path no template provides is an error naming it. |
| `--name-only` | Print one label per change instead of the diff. |
| `-a`, `--all` | Show everything `update --force` would write, edits whose template did not change included (the behavior before v27.1.0). |

Since v26.5.0 (MERGE-RETIREMENT-PLAN phase 4). Shows the template changes waiting for review, as unified diffs from the workspace (`a/`) to the template (`b/`), so a person or their coding agent can apply the changes they want instead of `--force` replacing their edits. Since v27.1.0 ([SPEC-53](#spec-53)) a target is classified as bare `update` classifies it, and with `--all` as `update --force` does; a change is shown when the run would write it or report it:

- every resolved target of the installed set (the candidates of bare `update`) whose content differs from its source: missing, deleted and unedited files whose template changed, untracked files, and modified files whose template differs from their recorded SHA (with `--all`, every modified file);
- for a changelog-protected target, only the part above the marker, labelled `(above the changelog marker)`, when `update` would refresh it or keeps an edit whose template header changed;
- for AGENTS.md, what `plan_main` plans (with `--all`, with `--force`): a whole-file diff when `update` would write the whole file, else one diff per part it would refresh, insert or remove, and per kept edit or deletion whose catalog text differs from the recorded SHA, labelled `AGENTS.md (section '<key>')`. A part kept because of an unfenced copy, or an insert without a section marker, is shown as all added, with a note in the label.

Without changes it says so, and without `--all` that `--all` also shows the user's own edits.

Symbolic links are left out. Stale skill copies `update` would delete are not shown. Line endings are compared as LF and invalid UTF-8 is replaced. The output is plain text without colors. `diff` needs a workspace and the template cache, fetches nothing and writes nothing (it is in `test_dry_runs_and_read_only_commands_write_nothing`). The hints of `update`, `init` and `doctor` for modified, merged and untracked files, kept AGENTS.md parts and kept changelog headers name `slopctl diff`.

---

### 8.12 `resolve`

```text
slopctl resolve [<PATH>]... [-n|--dry-run]
```

| Flag | Meaning |
|---|---|
| `<PATH>` | Workspace paths to resolve; all of them when none is given. A path no template provides is an error naming it. |
| `-n`, `--dry-run` | List what would be resolved, record nothing. |

Since v27.1.0 ([SPEC-53](#spec-53), `template_manager/resolve.rs`). Marks the changes `diff` (without `--all`) shows for edits as reviewed, keeping the user's text. It collects the same changes `diff` does (`TemplateManager::changes`), each with a `diff::Resolution`:

| Change | Resolution |
|---|---|
| modified file whose template changed | record the template's SHA as `original_sha` (the file stays modified) |
| edited or deleted AGENTS.md part, edited changelog header | record the catalog text's SHA in `parts` |
| edited AGENTS.md part the catalog dropped | drop its fence lines and its record; its text is the user's from then on |
| anything `update` takes itself, an untracked file, an unfenced copy, a part without its section marker | skipped, with the reason |

The tracker is saved even when a write fails ([SPEC-14](#spec-14)). A resolved change returns to `diff` and `update`'s report when its template changes again. Like `diff`, it needs a workspace and the template cache and fetches nothing; its dry run is in `test_dry_runs_and_read_only_commands_write_nothing`.

---

## 9. Cross-cutting behavior

### 9.1 Dry run

> <a id="spec-48"></a>**SPEC-48** · P1 · dry run
>
> **Problem.** `--dry-run` writes to disk.
> - Migration runs before every dry-run branch (`update.rs:33`, `partial_update.rs:53`, `:290`, `merge.rs:124`, `smart.rs:93`) and saves `tracker.yml` when it finds anything. (Until v23.3.6 registration did the same, much more often.) Migration also rewrites the legacy global `installed_files.json`.
> - `merge -n` always calls `file_tracker.save()` (`merge.rs:378`). That creates `.slopctl/tracker.yml` and can rename an unreadable tracker to `.bak`.
>
> **Proposal.** A dry run MUST NOT write any file, in the workspace or outside it. Migration computes an in-memory tracker in dry-run mode and reports what it would record.
>
> **Resolved in v23.3.9.** `try_migrate_tracker` and `FileTracker::migrate_from_global` take an `apply` flag. Without it the migration runs in memory only and prints how many legacy entries belong to the workspace; the tracker and the global file stay untouched. Commands pass `apply` only when they write files, so `status`, `diff` (since v26.5.0), `doctor` without `--fix`, `doctor --fix --dry-run`, `doctor --smart` and every `--dry-run` write nothing. `merge -n` no longer saves the tracker. A regression test runs every dry run and read-only command against a workspace with pending legacy entries and a merge candidate, and compares the workspace and the global file byte for byte.

### 9.2 `--force`

| Command | `--force` effect |
|---|---|
| `init` | skip no-op guard, overwrite modified and untracked files and a customized AGENTS.md |
| `update` (bare) | overwrite modified and untracked; delete modified stale skills |
| `update` (partial) | allow modified and untracked targets |
| `remove` | delete modified tracked files; with `--purge` also delete customized AGENTS.md and changelog files; never untracked files |

`remove` is the only command that asks for confirmation; `--yes` answers it. No flag writes through a symbolic link at a target.

> <a id="spec-41"></a>**SPEC-41** · P2 · flags
>
> **Problem.** `--force` means different things per command. In `remove` it means both "don't ask" and "destroy customizations", so there is no way to purge non-interactively while keeping a customized AGENTS.md.
>
> **Proposal.** Two flags with one meaning each, in every command:
> - `--yes` / `-y`: answer the confirmation prompt.
> - `--force` / `-f`: replace modified and untracked files.
>
> Changelog protection is never overridden by either flag; deleting a protected file needs `remove --purge --force`.
>
> **Resolved in v25.0.0.** `remove` always asks through its `Prompt`; `-y`/`--yes` passes `AssumeYes`, which agrees without asking, and `--force` only widens what is deleted (decision with user: a strict split, so scripts pass `-y -f`). `init --force` replaces untracked files like `update --force` (`plan_install`; decision with user). `test_remove_force_still_asks_and_init_force_replaces_untracked_files`, `test_run_with_manager_runs_command`.

### 9.3 Network

- `templates` and `agents` with `--update`, and `--verify` freshness checks, use the network.
- `init` uses the network when the cache is missing and for baseline URL skills ([SPEC-05](#spec-05)).
- `update` MUST NOT use the network.
- Nothing calls an LLM since v27.0.0, when `merge` and `doctor --smart` were retired.
- GitHub access is unauthenticated (about 60 REST requests per hour per IP). Git sources use the user's `git`, which handles authentication.

### 9.4 LLM requests

None since v27.0.0. Until then `merge` and `doctor --smart` sent chat requests through `llm.rs`, configured by the model catalog.

### 9.5 Paths

> <a id="spec-49"></a>**SPEC-49** · P2 · paths
>
> **Problem.** `normalize_path` calls `canonicalize` (`utils.rs`; `template_engine.rs:1929` until v23.4.12), and `update` and `merge` key candidates with it. When `CLAUDE.md` is a symlink to `AGENTS.md` (a common setup), CLAUDE.md's template is keyed as AGENTS.md. Bare `update` can then write CLAUDE.md's template over AGENTS.md, `merge` replaces AGENTS.md's expected content with CLAUDE.md's, and `update --file CLAUDE.md` errors with "is the merged AGENTS.md".
>
> **Proposal.** Normalize lexically (`std::path::absolute` plus component cleanup). Detect symlinks at a target and skip them with a message, since the user chose to link the file.
>
> **Resolved in v25.0.0.** `normalize_path` is lexical; `canonical_path` keeps resolving only the identity of the workspace (tracker keys, legacy migration). A symbolic link at a target is never written: `TargetState::Symlink` (`SkipSymlink` in `init` and bare `update`), partial `update`, `merge` and a symlinked AGENTS.md in `init` skip it with "a symbolic link; slopctl never writes through it", and `doctor --fix` leaves a dangling link alone. `test_no_command_writes_through_a_symlinked_target`, `test_normalize_path_keeps_a_symlink_its_own_target`.

> <a id="spec-50"></a>**SPEC-50** · P2 · workspace root
>
> **Problem.** slopctl uses the current directory as the workspace. Running it from a subdirectory creates a second `.slopctl/` there, and until v23.3.6 `status` wrote one through registration.
>
> **Proposal.** Search upward for `.slopctl/` (stop at the git root or `$HOME`) and use that directory. Without one, `init` uses the current directory and every other command errors with "not a slopctl workspace".
>
> **Resolved in v25.0.0.** `find_workspace_root` searches from the current directory up to and including the git root or home. `init` in a subdirectory works on the workspace found above (decision with user). `update`, `merge`, `remove` and `doctor` fail outside a workspace (`require_workspace`; a pending legacy global tracker still counts, so it can be migrated); `status` runs and says no workspace was found (decision with user); `config` and the catalog commands do not need one. `test_find_workspace_root_searches_upward_to_the_git_root_or_home`, `test_workspace_commands_refuse_a_directory_that_is_no_workspace`.

### 9.6 Documentation drift

> <a id="spec-51"></a>**SPEC-51** · P2 · docs
>
> **Problem.**
> - `bom.rs:42-48` and `:94-98` say language skills go to `.agents/skills/` and that `$workspace` means "agent's workspace skill dir". Neither has been true since v22.1.0.
> - README lines 1454 and 1731 list Vibe as native-only; v22.6.0 made it a cross-client reader.
> - The `CROSS_CLIENT_SKILL_DIR` doc comment names Gemini CLI, which is not in the catalog.
> - The `command` and section tracker categories are not documented in AGENTS.md.
> - README lists a `merge --list-models` / `-L` option that the CLI does not have.
>
>
> **Proposal.** Fix the comments and README in one docs pass. From now on, this spec is updated in the same change as the behavior.
>
> **Resolved in v25.0.0.** The `bom.rs` and `CROSS_CLIENT_SKILL_DIR` comments describe placement and `reads_cross_client_skills`; the README lists Vibe as a cross-client reader and no longer documents `merge --list-models`; AGENTS.md names the section tracker categories.

### 9.7 Output

- Results go to stdout; errors, usage hints and warnings go to stderr. Each line starts with a symbol: `→` info, `✓` done, `!` warning, `✗` error, `○` skipped, `●` created, overwritten or deleted.
- Every dry run ends with `✓ Dry run complete. No files were modified.`
- Declining a confirmation prints `✗ Operation cancelled` in every `remove` mode. Until v23.4.10 `remove --purge` printed it as `→ Operation cancelled`.
- A command that skips an unusable template layer, an unreadable layer configuration or an unreadable tracker prints a `!` warning on stderr when it loads them.
- Output errors are ignored: `slopctl status | head` stops quietly instead of panicking on the closed pipe.
- Colors are always on; there is no `NO_COLOR` switch yet.
- Counts use the singular or plural form: `1 skill`, `2 skills`, `Copied 4 template files`. Until v23.4.12 every count printed a literal `(s)`, e.g. `1 skill(s)`.

---

## 10. Target model

The issue boxes above converge on a small set of rules. They are listed here so fixes can be done one at a time without losing the overall direction.

### 10.1 One definition of installed

- A language or agent is **installed** if and only if it owns at least one tracker entry.
- `init` is the only command that makes something installed. `remove` is the only command that makes something not installed.
- Markers are hints. They appear in `status` as "detected, not installed" and in `doctor` as an agent that is detected but not installed, and nowhere else.
- Placement, `update` scope, `merge` scope, `remove` checks and `status` all use the installed set.

Resolves: [SPEC-19](#spec-19), [SPEC-31](#spec-31), [SPEC-36](#spec-36), [SPEC-37](#spec-37), [SPEC-46](#spec-46).

### 10.2 Skill placement as reconciliation

The desired placement is a pure function:

```text
placement(catalog, installed languages, installed agents) -> set of (skill, directory)
```

For each skill:

| Skill comes from | Requirer | Directories |
|---|---|---|
| top-level list | workspace | the shared directory set |
| language L (incl. includes) | L | the shared directory set |
| agent A | A | A's `skill_dir` |
| explicit full-path target | its list's requirer | that path |

The **shared directory set** is:
- `.agents/skills/` if any installed agent is a cross-client reader that does not override the skill ([SPEC-27](#spec-27)), or if no agent is installed;
- plus the `skill_dir` of every installed native-only agent.

A skill is in the placement while at least one requirer is installed (the workspace requirer always is).

Every command that changes the installed set (`init`, `remove`) and bare `update` reconcile tracked skill copies against the placement **after** the change:

| Copy state | In placement | Not in placement |
|---|---|---|
| missing | create | nothing |
| tracked, pristine, template unchanged | nothing | delete |
| tracked, pristine, template changed | refresh | delete |
| tracked, modified | keep; report "modified, `slopctl diff` shows the template" while the template differs from the recorded SHA (since v27.1.0) | keep, report "no longer needed, modified" |
| untracked | report, replace only with `--force` | never touch |

Ownership arrays on skill entries become informational: they record which requirers needed the copy when it was written, for `status` and `remove` reports. Deletion decisions come from the placement, never from `ref_count` or physical location.

This removes hydration, the delete-by-location rule, owner stamping from flags, and stale detection on narrowed sets. Resolves: [SPEC-20](#spec-20), [SPEC-21](#spec-21), [SPEC-22](#spec-22), [SPEC-23](#spec-23), [SPEC-24](#spec-24), [SPEC-27](#spec-27), and the skill part of [SPEC-39](#spec-39).

Implemented in v25.0.0 (`src/placement.rs`, section 7).

The same reconciliation can later replace the per-file logic for language and agent files. Skills come first because their placement depends on the agent set, which is where today's bugs cluster.

### 10.3 Two hashes per tracked file

Implemented in v23.3.4 as `original_sha` (installed) plus an optional `template_sha` for merged files ([SPEC-10](#spec-10)); retired with `merge` in v27.0.0, so a tracked file has one hash again, plus `parts` for the sections of AGENTS.md and the header of a changelog file ([section 6.4](#64-part-sync)). Statuses:

| Status | Condition | Automatic refresh |
|---|---|---|
| pristine | disk = installed | yes, when the template changes |
| modified | disk ≠ installed | no; while the template differs from the recorded SHA, `update` reports it and `slopctl diff` shows the template changes; `slopctl resolve` records the template as reviewed, `--force` takes it; AGENTS.md parts and changelog headers are synced on their own |

### 10.4 Files outside the workspace

slopctl installs nothing outside the workspace since v24.0.0 ([SPEC-25](#spec-25)). Files an older slopctl installed through `$userprofile` targets are never deleted by a workspace command (done in v23.3.8). The tracker's absolute key identifies them; no extra field is needed.

### 10.5 Safety guarantees

- Dry runs write nothing ([SPEC-48](#spec-48), done).
- Write, then record. Delete, then unrecord. The tracker is saved even when a step fails ([SPEC-14](#spec-14), done).
- Untracked files are never deleted ([SPEC-39](#spec-39), done).
- Nothing registers user files implicitly ([SPEC-11](#spec-11), done).
- `--yes` answers prompts; `--force` replaces customized files ([SPEC-41](#spec-41)).
- AGENTS.md is assembled from the full installed state and the stored mission ([SPEC-16](#spec-16)).

---

## 11. Issue register

All issues are open unless marked resolved.

| ID | Sev | Area | Summary | Fix direction |
|---|---|---|---|---|
| [SPEC-10](#spec-10) | P0 | tracker | `update`/`init` overwrite merged files | **resolved in v23.3.4**, superseded in v27.0.0 |
| [SPEC-11](#spec-11) | P0 | registration | user files registered as pristine, then overwritten or deleted; runs from read-only commands | **resolved in v23.3.6** |
| [SPEC-22](#spec-22) | P0 | update | `update --agent X` deletes other agents' same-named skills | **resolved in v23.3.7** |
| [SPEC-25](#spec-25) | P0 | `$userprofile` | workspace `remove` deletes global skills | **resolved**: deletion in v23.3.8, routing closed in v24.0.0 by removing `$userprofile` |
| [SPEC-39](#spec-39) | P0 | remove | deletes untracked and modified user files | **resolved in v23.3.5** |
| [SPEC-01](#spec-01) | P1 | config | malformed config silently ignored | **resolved in v25.0.0** |
| [SPEC-05](#spec-05) | P1 | URL skills | `init` downloads live, `update` reads cache by wrong name | **resolved in v25.0.0** |
| [SPEC-12](#spec-12) | P1 | ownership | `ref_count 0` means shared and unknown | **closed in v25.0.0 (superseded)** |
| [SPEC-14](#spec-14) | P1 | atomicity | tracker saved once; unrecord before delete | **resolved in v25.0.0** |
| [SPEC-15](#spec-15) | P1 | AGENTS.md | three definitions of customized; CRLF marker | **resolved in v25.0.0** |
| [SPEC-16](#spec-16) | P1 | AGENTS.md | assembled from flags only; languages and mission lost | **resolved in v25.0.0** |
| [SPEC-17](#spec-17) | P1 | changelog | substring split in merge; source vs target check; skills unchecked | **resolved in v25.0.0** |
| [SPEC-18](#spec-18) | P1 | terminology | "adopt" has three meanings | **resolved in v23.3.6** |
| [SPEC-19](#spec-19) | P1 | installed | markers vs tracker; detected agents become installed via skills | **resolved in v25.0.0** |
| [SPEC-20](#spec-20) | P1 | skills | top-level skill owners taken from flags | **resolved in v25.0.0** |
| [SPEC-21](#spec-21) | P1 | skills | native copies have no agent owner; delete by location | **resolved in v25.0.0** |
| [SPEC-23](#spec-23) | P1 | remove | cross-client-only agent wipes `.agents/skills` | **resolved in v25.0.0** |
| [SPEC-24](#spec-24) | P1 | skills | hydration covers one case, fails on dropped language | **resolved in v25.0.0** |
| [SPEC-26](#spec-26) | P1 | update | `--skill` matches through unrelated URL skills | **resolved in v25.0.0** |
| [SPEC-31](#spec-31) | P1 | update | `update --lang` installs a language | **resolved in v24.0.1** |
| [SPEC-32](#spec-32) | P1 | update | partial update sees one language | **resolved in v23.5.0** |
| [SPEC-34](#spec-34) | P1 | update | target conflicts resolved by last write | **resolved in v25.0.0** |
| [SPEC-36](#spec-36) | P1 | merge | no language fallback | **resolved in v25.0.0**, superseded in v27.0.0 |
| [SPEC-38](#spec-38) | P1 | remove | owners leak after `--all`, early return, `--purge` | **resolved in v24.0.2** |
| [SPEC-40](#spec-40) | P1 | remove | preview overstates deletions | **resolved in v25.0.0** |
| [SPEC-46](#spec-46) | P1 | status | agents from markers; writes tracker | **resolved in v25.0.0** |
| [SPEC-48](#spec-48) | P1 | dry run | dry runs write tracker files | **resolved in v23.3.9** |
| [SPEC-52](#spec-52) | P1 | AGENTS.md | template changes reach a customized AGENTS.md or changelog header only through the LLM | **resolved in v26.4.0** (AGENTS.md in v26.3.0) |
| [SPEC-53](#spec-53) | P2 | review | edits whose template never changed show in every `diff` and `update` report | **resolved in v27.1.0** |
| [SPEC-02](#spec-02) | P2 | config | unknown fields, no value validation, scope confusion | **resolved in v25.0.0** |
| [SPEC-03](#spec-03) | P2 | config CLI | modes not exclusive | **resolved in v25.0.0** |
| [SPEC-04](#spec-04) | P2 | catalog | unknown keys ignored; ambiguous include names | **resolved in v25.0.0** |
| [SPEC-06](#spec-06) | P2 | skills | identity by `derive_name` vs discovered name | **resolved in v25.0.0** |
| [SPEC-07](#spec-07) | P2 | catalogs | no git for agents/models; never refreshed | **resolved in v25.0.0** |
| [SPEC-08](#spec-08) | P2 | verify | unreachable handling and freshness differ | **resolved in v25.0.0** |
| [SPEC-09](#spec-09) | P2 | list | language and agent skills listed twice | **resolved in v25.0.0** |
| [SPEC-13](#spec-13) | P2 | tracker | unordered, unversioned, all-or-nothing load | **resolved in v25.0.0** |
| [SPEC-27](#spec-27) | P2 | skills | same-name agent variants duplicate | **resolved in v25.0.0** |
| [SPEC-28](#spec-28) | P2 | init | wrong help text; `--force` scope | **resolved in v25.0.0** |
| [SPEC-29](#spec-29) | P2 | init | dry run without cache; version check; directories | **resolved in v25.0.0** |
| [SPEC-33](#spec-33) | P2 | update | `--file` misses section entries | **resolved** (test in v25.0.0) |
| [SPEC-35](#spec-35) | P2 | update | untracked reported as modified | **resolved in v25.0.0** |
| [SPEC-37](#spec-37) | P2 | merge | merges plain copies; exit 0 on failure; stuck partials | **resolved in v25.0.0**, superseded in v27.0.0 |
| [SPEC-41](#spec-41) | P2 | flags | `--force` overloaded | **resolved in v25.0.0** |
| [SPEC-42](#spec-42) | P2 | remove | missing entries kept; removed files can return | **resolved in v25.0.0** |
| [SPEC-43](#spec-43) | P2 | remove | mixed canonicalization | **resolved in v25.0.0** |
| [SPEC-44](#spec-44) | P2 | doctor | wrong hints; missing checks | **resolved in v25.0.0** |
| [SPEC-45](#spec-45) | P2 | doctor --smart | fragile parsing | **resolved in v25.0.0**, superseded in v27.0.0 |
| [SPEC-47](#spec-47) | P2 | models | `--list` fails without file; wrong hints | **resolved in v25.0.0**, superseded in v27.0.0 |
| [SPEC-49](#spec-49) | P2 | paths | symlinks canonicalized | **resolved in v25.0.0** |
| [SPEC-50](#spec-50) | P2 | workspace | no root discovery | **resolved in v25.0.0** |
| [SPEC-51](#spec-51) | P2 | docs | stale comments and README | **resolved in v25.0.0** |

### Suggested order

1. **Stop data loss.** [SPEC-10](#spec-10) (done), [SPEC-39](#spec-39) (done), [SPEC-25](#spec-25) (done), [SPEC-22](#spec-22) (done), [SPEC-11](#spec-11) (done), [SPEC-48](#spec-48) (done). Each can ship alone.
2. **One definition of installed** (10.1): [SPEC-19](#spec-19) (done), [SPEC-46](#spec-46) (done), [SPEC-31](#spec-31) (done), [SPEC-38](#spec-38) (done).
3. **Skill placement** (10.2), done in v25.0.0: [SPEC-18](#spec-18), [SPEC-20](#spec-20), [SPEC-21](#spec-21), [SPEC-23](#spec-23), [SPEC-24](#spec-24), [SPEC-27](#spec-27).
4. **URL skills and identity**, done in v25.0.0: [SPEC-05](#spec-05), [SPEC-06](#spec-06), [SPEC-26](#spec-26).
5. **AGENTS.md**, done in v25.0.0: [SPEC-15](#spec-15), [SPEC-16](#spec-16), [SPEC-17](#spec-17), [SPEC-36](#spec-36).
6. Everything else, P1 before P2.
