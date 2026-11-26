# slopctl Roadmap

**Last updated:** 2026-11-19 (v23.4.9)

The single list of planned and open work for slopctl. Each item names where
its detail lives, so this file stays short: behavior issues are specified in
[SPEC.md](SPEC.md), the refactoring is planned in
[REFACTOR-PLAN.md](REFACTOR-PLAN.md), and shipped work is recorded newest
first in [UPDATES.md](../UPDATES.md). The roadmap never duplicates that
history. When an item ships, remove it here and let the log tell the story.

Tracks are listed in the order they should be worked. Within a track, items
can usually ship alone.

---

## 1. Refactoring for testability, DRY, and compactness

Detail: [REFACTOR-PLAN.md](REFACTOR-PLAN.md). Seven phases, one
`feature/<name>` branch each, merged into `develop` with `--no-ff` once the
coverage gate passes. Tick a phase in both files when it merges.

| Done | # | Branch | Theme |
| --- | --- | --- | --- |
| [x] | 1 | `feature/output-sink` | injectable `Ui` sink and helpers, loader warnings as data |
| [x] | 2 | `feature/env-and-clock-injection` | environment, clock and throttle injection; no env writes in tests |
| [x] | 3 | `feature/dry-core` | config key tables, `Provenance`, `Owner` enum, placeholder and utils helpers |
| [x] | 4 | `feature/dry-commands` | catalog walks, session helpers, skip reports, remove/verify/doctor dedup |
| [x] | 5 | `feature/pure-decisions` | pure plan/classify tables for init, update, merge, remove |
| [x] | 6 | `feature/engine-split` | `template_engine/` submodules, init executor to `template_manager/init.rs` |
| [x] | 7 | `feature/module-compaction` | defaults module, smart into doctor, renames, `pub(crate)` API |

Phases 4 and 7 carry small behavior changes and are MINOR bumps; the others
are PATCH. Before Phase 1 starts, save the output of `status`, `doctor`,
`templates --list` and `config --list` as the behavior guard the plan
describes.

## 2. Behavior fixes from the spec

Detail: [SPEC.md, section 11](SPEC.md#11-issue-register) holds every issue
with severity, analysis and fix direction; [section 10](SPEC.md#10-target-model)
describes the model they converge on. Resolved issues stay in the spec and
are not listed here.

### 2.1 One definition of installed (SPEC 10.1)

A language or agent is installed if and only if it owns a tracker entry;
markers are hints shown only by `status`.

- SPEC-19 (P1) installed agents: markers versus tracker
- SPEC-46 (P1) `status` derives agents from markers and writes the tracker
- SPEC-31 (P1) `update --lang` installs a language instead of requiring it
- SPEC-38 (P1) owners leak after `--all`, early return, `--purge`

### 2.2 Skill placement as reconciliation (SPEC 10.2)

Placement becomes a pure function of catalog, installed languages and
installed agents; copies are reconciled against it after every change to
the installed set. MAJOR version, because skill ownership in the tracker
changes meaning.

- SPEC-20 (P1) top-level skill owners taken from flags
- SPEC-21 (P1) native copies have no agent owner; deletion by location
- SPEC-23 (P1) cross-client-only agent wipes `.agents/skills`
- SPEC-24 (P1) hydration covers one case and fails on a dropped language
- SPEC-27 (P2) same-name agent skill variants duplicate
- deferred since v22.5.0 and covered by this track: per-target-directory
  skill ownership, symmetric init hydration when a cross-client agent joins
  a native-only workspace, and a `doctor` check for orphaned owners

### 2.3 URL skills and identity

- SPEC-05 (P1) `init` downloads URL skills live while `update` reads the
  cache under a different name
- SPEC-06 (P2) skill identity by `derive_name` versus discovered name
- SPEC-26 (P1) `update --skill` matches through unrelated URL skills

### 2.4 AGENTS.md and protected files

- SPEC-15 (P1) three definitions of customized; CRLF marker
- SPEC-16 (P1) AGENTS.md assembled from flags only; languages and mission lost
- SPEC-17 (P1) source versus target changelog check; skills unchecked
  (the `merge` split is line-based since v23.5.0)
- SPEC-36 (P1) `merge` has no language fallback

### 2.5 Remaining P1

- SPEC-01 config: malformed config silently ignored
- SPEC-12 ownership: `ref_count 0` means both shared and unknown
- SPEC-14 atomicity: write then record, delete then unrecord
- SPEC-34 update: target conflicts resolved by last write
- SPEC-40 remove: preview overstates deletions

### 2.6 Remaining P2

SPEC-02, 03, 04, 07, 08, 09, 13, 28, 29, 33, 35, 37, 41, 42, 43, 44, 45,
47, 49, 50, 51. See the issue register for each; SPEC-41 (`--yes` versus
`--force`) and SPEC-50 (workspace root discovery) change the CLI and need a
MINOR bump.

## 3. Feature decisions

### 3.1 Review whether `$userprofile` installs are still needed

`$userprofile` targets install files into the user's home directory instead
of the workspace. The feature exists to compensate for agents that could not
read project-specific instructions and skills. At the time that was Codex:
its skill directory was `~/.codex/skills` until v19.1.1 (2026-05-14), when
Codex gained workspace-local skills and slopctl moved it to `.codex/skills`.
Since v20.0.0 `$userprofile` is only an opt-in exception (explicit
`target: '$userprofile'`, plus `userprofile_skill_dir` in
`agent-defaults.yml`), kept for global or corporate policy skills.

- **Status:** decided 2026-11-26: slopctl no longer installs into the home
  directory. `$userprofile` goes; everything slopctl writes lives in the
  workspace. Implemented in v24.0.0, which closes SPEC-25.
- **Why it matters:** files outside the workspace are the source of
  SPEC-25. Workspaces track them although other projects share them, so
  `remove` must never delete them (fixed in v23.3.8), and `$userprofile`
  language skills still land in a directory that depends on the command's
  `--agent` flag (open, item 2.2). The slopctl-starter catalog uses no
  `$userprofile` target today.
- **Implementation:** drop the `$userprofile` skill target and the
  `userprofile_skill_dir` field (MAJOR version), and close the open part of
  SPEC-25 by removal instead of a placement fix. Files earlier versions
  installed outside the workspace stay protected from deletion. The
  slopctl-starter catalog drops its `userprofile_skill_dir` entries and the
  three home-directory `prompt_dir` values (vibe, goose, cline).
- **Done in v24.0.0:** a `$userprofile` target in `templates.yml`, a layer
  or an overlay, and a `userprofile_skill_dir` in `agent-defaults.yml`, is
  a load error. `agent-defaults.yml` moved to version 2, where `prompt_dir`
  is optional. In slopctl-starter, Vibe reads `$workspace/.vibe/prompts`,
  and Goose and Cline have no `prompt_dir`. The new catalog and the new
  binary must be published together, since each version rejects the other.

### 3.2 Third-party license manifest (optional)

Generate a transitive dependency license manifest in CI (e.g. via
`cargo-about`) and attach it as a release asset such as
`THIRD-PARTY-LICENSES.html` for SBOM-style review by downstream legal and
security teams.

- **Status:** open, optional. The MIT `LICENSE` is already bundled into
  every release archive (templates zip and per-OS binary zips), so the
  core licensing need is met; this item only adds transitive-dependency
  transparency.
- **Hook:** add a `cargo-about` step to
  `.github/workflows/release.yml` and attach the generated file as a
  release asset.

### 3.3 Agent-agnostic config and subagent support (design note)

A guardrail for *if* slopctl ever manages agent **configuration files**
(e.g. `.claude/settings.json`, `.codex/config.toml`) or distributes
custom **subagents** (e.g. `.claude/agents/*.md`, `.codex/agents/*.toml`).

- **Status:** speculative; no committed work, no user waiting on it.
- **Design constraint:** model these as agent-agnostic features driven by
  `agent-defaults.yml` conventions (a config/subagent directory per
  agent, mirroring the existing `skill_dir` / `prompt_dir`) plus generic
  `templates.yml` sections, never as Codex-specific or Claude-specific
  fields. Every agent has its own emerging pattern; a good abstraction
  should cover them uniformly.

---

## Shipped work

See [UPDATES.md](../UPDATES.md) for the full, newest-first history of
released changes. The most recent roadmap item to ship was the CI coverage
gate (v23.4.8).
