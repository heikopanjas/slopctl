# Plan: retire `merge`, sync AGENTS.md without an LLM

**Status:** proposed 2026-12-22 (v26.1.0). Tick an item when its commit lands on `develop`; a phase is done when every item is ticked and the coverage gate passes.

## Context

Adding the `github-workflow` skill in v26.1.0 showed the gap ([SPEC-52](SPEC.md#spec-52)): bare `update` places the new skill copy, but its AGENTS.md fragment never arrives. `update` never touches AGENTS.md, an AGENTS.md is `Modified` soon after install (the template tells agents to edit it), and the only way in is `merge`, which needs an LLM and an API key. The template half of a changelog file (`UPDATES.md`) has the same problem.

`merge` is not used in practice. Decisions taken with the user on 2026-12-22:

- Retire `merge`, `doctor --smart` and the model catalog (`model-defaults.yml`, the `models` command, `llm.rs`) together. slopctl then calls no LLM and reads no API key.
- Replace them with deterministic sync: `update` maintains the parts of AGENTS.md and of changelog files that slopctl wrote, and leaves the user's edits alone.
- Add a `diff` handoff: `slopctl diff` shows what the template would change, so the user or their own coding agent can apply it.
- Old config keys (`merge.*`, `models.*`) warn for one version instead of failing, to see how a retirement feels. They become unknown keys (a hard error, SPEC-02) in the version after.

Hard constraints (AGENTS.md): 100% coverage on all four metrics with no suppressions; file decisions are pure functions in `decision.rs` with table tests covering every combination once; dry runs and read-only commands write nothing; write, then record; output through `ui::Ui`; a behavior change updates `docs/SPEC.md` and the README in the same change; a version bump in `Cargo.toml` per change; an `UPDATES.md` entry per change; commits on `develop`, only when the user asks.

## Phasing

| Done | # | Theme | Version | Est. net lines |
| --- | --- | --- | --- | --- |
| [x] | 1 | Fenced fragments and part records | MINOR (26.2.0) | +180 |
| [x] | 2 | `update` syncs AGENTS.md parts; `remove` drops them | MINOR (26.3.0) | +700 |
| [x] | 3 | Changelog header as a part | MINOR (26.4.0) | +450 |
| [x] | 4 | `slopctl diff` | MINOR (26.5.0) | +450 |
| [x] | 5 | Retire `merge`, `doctor --smart`, the model catalog | MAJOR (27.0.0) | −4,200 |
| [ ] | 6 | Retirement warnings become errors | MAJOR (28.0.0) | −100 |

Phases 1 to 4 are worth shipping on their own; phase 5 then only deletes code and repoints hints. Phase 6 waits until the warnings have been seen in use.

---

## Phase 1: fenced fragments and part records

Goal: every fragment slopctl writes into AGENTS.md can be found again, and the tracker knows what slopctl wrote there.

Design:

- **Fence.** `generate_fresh_main` (`template_engine/markers.rs`) wraps each fragment in a begin and an end line:

  ```markdown
  <!-- {fragment integration/github-workflow-summary.md} -->
  ## GitHub Workflow
  ...
  <!-- {/fragment} -->
  ```

  The key is the fragment's source path relative to its system (`template_layer::relative_source`), the key layers already merge on. A custom mission is keyed `mission`. Overlays define no fragments (their targets must start with `$workspace`), so they need no key rule. Fences are standalone lines, matched trimmed like the section markers; CRLF is read as LF. A fence never equals a section marker (`<!-- {integration} -->`).
- **Part record.** `FileMetadata` gains `parts: BTreeMap<String, String>` (key to the SHA of the fenced content slopctl wrote), `#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]`. No tracker format bump: entries accept unknown fields, so older clients ignore it.
- **Parser.** One pure function, `parts::parse(content) -> Parts` (new `src/parts.rs`): each complete part with its key and SHA, and the problems it found (an unclosed fence, a nested fence, a stray end line, a duplicate key). Section membership, content ranges and a writer that edits parts in place come with phase 2, their first user.

Todos:

- [x] `src/parts.rs`: `fence`, `parse`, `Part`, `PartProblem`; tests in `src/parts/tests.rs` (CRLF, empty fragment, unclosed, nested, stray end, duplicate key)
- [x] `generate_fresh_main` writes fences; `handle_main_template` (`template_manager/init.rs`) records `parts`
- [x] `FileMetadata.parts`; `FileTracker::set_parts`
- [x] `doctor`: report a broken fence (`PartProblem`) as a `Fence` finding on AGENTS.md, with no automatic fix
- [x] SPEC: glossary (Part), section 6.1 (fences), 5.1 (`parts`), 8.7 (new doctor finding)
- [x] README: what the fence comments are and that they may be moved but not edited away
- [x] AGENTS.md: bullet under File Tracker Ownership; UPDATES.md entry; version bump

## Phase 2: `update` syncs AGENTS.md parts

Goal: bare `update` brings new and changed fragments into a customized AGENTS.md, removes fragments the catalog dropped, and never changes text the user wrote. This fixes the `github-workflow` retrofit.

Design:

- **Decision table.** `plan_part(facts, force) -> PartAction` in `decision.rs`, pure, one row per case:

  | In catalog | Fence in file | Recorded | Content | Action |
  | --- | --- | --- | --- | --- |
  | yes | no | no | heading and text not found | `Insert` |
  | yes | no | no | text found verbatim | `Register` (fence it, record) |
  | yes | no | no | heading found, text differs | `Keep` + report (older or edited copy without a fence) |
  | yes | no | yes | | `Leave` (the user deleted it; `--force` inserts) |
  | yes | yes | yes | = recorded, = template | `Unchanged` |
  | yes | yes | yes | = recorded, ≠ template | `Refresh` |
  | yes | yes | any | ≠ recorded, = template | `Resync` (record) |
  | yes | yes | any | ≠ recorded, ≠ template | `Keep` + report (`--force` refreshes) |
  | no | yes | any | = recorded | `Remove` |
  | no | yes | any | ≠ recorded | `Keep` + report (`--force` removes) |
  | no | no | yes | | `Forget` (drop the record) |

  The heading is the fragment's first Markdown heading line. A fragment without a heading falls back to verbatim text only.
- **Placement of an insert.** After the last fence of the same section, else directly after the section marker. A missing section marker keeps the fragment out and reports it. `parts::parse` gains the section markers and each part's byte range for this, plus a writer that changes only the bytes inside fences and inserts new parts.
- **Scope.** The fragments are those of `resolve_all_files_with` for the installed set, exactly what `init` assembles. An `Unmodified` AGENTS.md is regenerated whole, as `init` does today.
- **Report.** Kept parts go into the `SkipReport` with the reason, replacing today's single "AGENTS.md left alone" line. The hint names `slopctl diff AGENTS.md` once phase 4 exists, `update --force` until then.
- **`remove`.** `remove --lang`/`--agent` plan the fragment removals of the released owners through the same table, so a removed language's rules leave AGENTS.md. The preview and the confirmation list them.
- **Write, then record.** The file is written once with all changes, then `parts` and `original_sha` are recorded together.

Todos:

- [x] `PartFacts`, `PartAction`, `plan_part` with table tests (`decision/tests.rs` coverage and overlap check)
- [x] `update_full` plans and applies parts; dry run lists them; `--force` behavior as in the table
- [x] `init` syncs the parts of an edited AGENTS.md instead of pointing to `merge` (added while implementing: `init --lang B` is how a new language reaches an edited file)
- [x] `remove` plans fragment removals before the preview (`plan_removal_sync`)
- [x] partial `update --file AGENTS.md`: keep the error, point it to bare `update`
- [x] integration tests: a customized AGENTS.md gains a new fragment; an edited fragment is kept and reported; a deleted fragment stays deleted; `--force` restores it; `remove --lang` drops that language's fragment; an unfenced workspace from v26 is registered
- [x] SPEC: section 6.2 (`update` no longer "never touches" AGENTS.md), new 6.4 (part sync), 8.4, 8.6; SPEC-52 partly resolved
- [x] README: `update` section; AGENTS.md (the File Tracker Ownership bullets on AGENTS.md); UPDATES.md entry; version bump

## Phase 3: changelog header as a part

Goal: the template half of a changelog file (`UPDATES.md`) is refreshed like a fragment; the log below the marker is never written.

Design:

- The part above the changelog marker is the part `head` of that file's entry; `split_at_changelog`/`join_at_changelog` stay the only split.
- Bare `update` runs the same table on `head`: refresh while unedited, keep and report when edited, `Register` when it equals the current template head.
- `update --force --file UPDATES.md` replaces only the head. The rule in SPEC 6.3 changes from "never write a protected file" to "never write below the marker, under any flag".

Todos:

- [x] `head` part for changelog-protected entries in `update_full` and partial `update` (`template_manager/changelog.rs`, decided by the same `plan_part` table)
- [x] tests: head refreshed, edited head kept, log bytes unchanged in every case, `--force --file` replaces only the head
- [x] SPEC 6.3 and SPEC-17 note; SPEC-52 resolved
- [x] starter `skills/recent-updates/SKILL.md`: what `update` does to the head
- [ ] starter `UPDATES.md` template intro: moved to phase 5. Existing workspaces have no recorded header, and most logs have grown since install, so a header that changes in the same release looks edited to all of them. Each `update` from 26.4.0 on records a header that still matches the template, so a change in a later release refreshes it
- [x] README; AGENTS.md (changelog bullet); UPDATES.md entry; version bump

## Phase 4: `slopctl diff`

Goal: a read-only view of what the current template would change, for the user or for their coding agent.

Design:

```text
slopctl diff [<PATH>...] [--name-only]
```

- Without paths: every tracked file that differs from its current template, plus every kept AGENTS.md part and changelog head. With paths: only those.
- Output is a unified diff from the workspace file to the template (`--- a/<path>` workspace, `+++ b/<path>` template), so it reads as "what `update --force` would do". AGENTS.md is diffed per kept part, never as a whole file, so the user's own sections do not show up. Colors through `Ui`; tests compare the ANSI-free text.
- No network and no writes: reads the cache, errors with a `templates --update` hint without one. Added to `test_dry_runs_and_read_only_commands_write_nothing`.
- Diff library: the `similar` crate (Apache-2.0, accepted in `about.toml`). It is already in `Cargo.lock` as a transitive dependency; check the license manifest after adding it directly.
- Every "kept" hint in `update`, `init` and `doctor` names `slopctl diff <path>` and `slopctl update --force --file <path>`.

Todos:

- [x] `Commands::Diff` in `src/cli.rs`, dispatch in `app.rs` (needs a workspace: add to `require_workspace`), `template_manager/diff.rs`
- [x] expected content per target shared with `update` (no second resolver): `resolve_workspace_sets`, `candidates_of` and `plan_main` with `--force`
- [x] tests: modified file, kept AGENTS.md part, changelog head, `--name-only`, unknown path, unreadable state, catalog conflict, nothing to show, symbolic links; added to the read-only commands test
- [x] repoint the hints that name `merge` for modified, merged and untracked files to `diff`, and the `doctor` hints for a missing or unassembled AGENTS.md to `update` (merge still exists until phase 5). Left for phase 5: the two `init` conflicts that name `merge` (a file owned elsewhere with other template content, a modified file gaining an owner), because `--force` does not override them and they need a decision, not a new hint
- [x] man page and completions come from clap; README: command section plus "Handing template changes to your coding agent"
- [x] SPEC: new section 8.11 `diff`; AGENTS.md; UPDATES.md entry; version bump

## Phase 5: retire `merge`, `doctor --smart` and the model catalog (27.0.0)

Goal: slopctl calls no LLM. Everything that existed only for the LLM goes.

Remove:

- [x] `merge`: `template_manager/merge.rs` and tests, `Commands::Merge`, `PartialHandling`, `.partial`/`.merged` handling, `plan_diverged` and its table rows; also `ResolvedContent` and `build_target_content_map`, which only `merge` used
- [x] `doctor --smart` and its parser (`extract_issue_array`)
- [x] `src/llm.rs`, `src/model_defaults.rs` and tests; `http` stays for GitHub
- [x] `models` command and its `DefaultsCommand` entry; `MODEL_DEFAULTS_FILE`/`MODEL_DEFAULTS_MANIFEST`; `refresh_defaults` and `SourceManifest::ships` cover `agent-defaults.yml` only. The `DefaultsCommand` table stays with its one entry
- [x] `FileStatus::Merged`, `FileMetadata::template_sha` and every match arm on them. Correction: ignoring the field would have made a former merged file read `Unmodified` (its recorded SHA is the merged content), and `update` would have overwritten it, the SPEC-10 data loss. Loading moves `template_sha` into `original_sha` instead (`FileMetadata.merged_from`, read only), so the file reads `Modified` and is kept
- [x] `TemplateManager.env`: only `merge` read it (for API keys); `TemplateManager::new` reads `XDG_CACHE_HOME`/`XDG_CONFIG_HOME` directly
- [x] test support: `write_ollama_model_defaults`, `mock_ollama_reply`, the provider fixtures
- [x] `merge --mission`: the mission changes with `config --set mission` followed by `update` (the `mission` part refreshes); `init --mission` stays

Retirement for one version:

- [x] Config: `merge` and `models` sections still parse, into retired fields that are never written back. `app::warn_retired_config` warns once per file and section on stderr (so piped `diff` output stays clean). Found while checking this repository: every config an older slopctl saved has empty `merge: {}` and `models: {}` sections, so only sections that set something warn. `config --set`/`--delete` on a retired key is an error naming the retirement. `config --list` leaves them out
- [x] Commands: hidden `merge` and `models` subcommands (any arguments) and a hidden `doctor --smart` flag that exit non-zero with the retirement note and the replacement (`update`, `diff`)
- [x] Cache: a fetch no longer carries `model-defaults.yml` and `.model-defaults-source.yml` over, so the next `templates --update` drops them; silently, instead of the planned notice, since nothing reads them
- [x] Starter: keep `starter/defaults/model-defaults.yml` in the archive, because slopctl up to v26 fetches it with `templates --update`; a comment says v27 ignores it
- [x] `release.yml`: drop the `models.uri` setting and `models --verify --strict` from the starter job
- [x] `about.toml`/license manifest: no crate was only on the LLM path (`reqwest` and `serde_json` stay for GitHub and the legacy tracker), so the manifest is unchanged

Decisions taken with the user while implementing (2026-12-22):

- `init` on a modified file that would gain a new owner keeps the file and records the owner (`SkipModified` plus `add_owners`), like `update` treats modified files; before, `LocalChanges` stopped the install and pointed to `merge`. The variant is gone
- `init` on an unmodified file owned by another language or agent with different template content stays an error (`OwnedElsewhere`), now naming the current owners and saying the catalog conflicts; no `merge` hint

Documentation:

- [x] SPEC: sections 4.3, 8.2, 8.5 and 9.4 now describe the retirement; 3.2/3.3 (keys, provider precedence), 5.1/5.2/10.3 (one hash plus parts), 6.2/6.3, 8.3, 8.4, 8.7 and 9.3 rewritten; SPEC-10, 36, 37, 45, 47 marked superseded, their IDs kept
- [x] README: `merge`, `models`, `doctor --smart` and the provider keys removed; a "Retired in v27.0.0" section with the upgrade note
- [x] AGENTS.md: technology stack, Development Guidelines, the LLM bullets, the environment-injection and test bullets, every tracker bullet that named `Merged` or `template_sha`, the split bullet, and a coverage note on `?` regions learned in phases 2 to 4
- [x] Starter text: `UPDATES.md` template intro no longer mentions `merge`
- [x] Every user-facing hint that names `merge` repointed; `test_no_command_points_to_the_retired_merge` runs every command over edited, untracked and conflicting files and asserts no output names `merge`
- [x] UPDATES.md entry (MAJOR, with the upgrade impact); version 27.0.0

## Phase 6: warnings become errors (28.0.0)

Only after the 27.x line has been in use and the user has decided how the warnings felt.

- [ ] Delete the retired config fields; `merge:` and `models:` become unknown keys (SPEC-02 error)
- [ ] Delete the hidden `merge`/`models` subcommands and the hidden `--smart` flag
- [ ] Delete `starter/defaults/model-defaults.yml`
- [ ] SPEC, README, AGENTS.md, UPDATES.md entry; version 28.0.0
- [ ] Record in UPDATES.md how the one-version warning worked out, for future retirements

## Not in scope

- Three-way merges inside slopctl. That would need the template content each file was installed from, which the tracker does not keep (only SHAs). `diff` plus the user's own coding agent covers the case.
- Syncing prose of the `main` template outside fragments. The shipped `main` template holds only the title and section markers; a layer that puts prose there gets it on `init` only.
