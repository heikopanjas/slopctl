# Recent Updates & Decisions

This file is the append-only log of project decisions and notable changes, maintained by coding agents following the `recent-updates` skill. Everything below the marker line is user-owned history that slopctl never writes; `slopctl update` keeps the part above the marker current while it is unedited.

<!-- {changelog} -->

### 2026-12-22 (v27.1.0, review state for edited files and sections)

- decided with user: an edited file, AGENTS.md section or changelog
  header is reported by `update` and shown by `diff` only while its
  template differs from the SHA slopctl recorded for it; sections whose
  placeholders the user filled in no longer show up in every `diff`
  (SPEC-53)
- new `RefreshBucket::Customized` and `PartAction::KeepCustomized` and
  `StayDeleted` for edits whose template has nothing new; `update`
  counts such files as up to date
- `diff` classifies targets as `update` does; `diff --all` keeps the
  old view of everything `update --force` would write
- new `slopctl resolve [PATH]... [--dry-run]` records the template of a
  reviewed change as the new base without writing the user's text; an
  edited section the catalog dropped loses its fence lines instead
- rejected: a fill-once flag in `templates.yml` (older slopctl versions
  reject unknown catalog keys) and pattern-based placeholder detection
- version bump: 27.0.2 to 27.1.0 (MINOR - new command and flag, `diff`
  narrowed to template changes)

### 2026-12-22 (v27.0.2, 187-column line width)

- decided with user: the agreed line width is 187 columns, as in the
  starter since v25.3.2; this repository had kept 167 since then, which
  broke the rule that its `.rustfmt.toml` stays byte-identical to
  `starter/templates/rust-format-instructions.toml`
- `.rustfmt.toml` is the starter file again, and the whole codebase is
  reformatted with it (mechanical, no behavior change)
- AGENTS.md states 187 for `max_width` and one-line signatures, matching
  the installed `rust-coding-conventions` skill
- version bump: 27.0.1 to 27.0.2 (PATCH - formatting only)

### 2026-12-22 (v27.0.1, extended headings and untracked AGENTS.md)

- fixed: on the first `update` of an AGENTS.md from before the fences,
  a section whose heading the user had extended (`## Commit Protocol`
  to `## Commit Protocol (CRITICAL)`) was inserted a second time, since
  the unfenced copy was recognized by exact line equality; headings now
  match by their leading words, ignoring level, case, emphasis and
  punctuation (`parts::heading_words`); reproduced in a clean workspace
- fixed: an untracked AGENTS.md got the generic skip line promising
  that `slopctl diff` shows it and `--force` replaces it, though neither
  acts on AGENTS.md as a whole; `agents_md::MainSkip` gives untracked,
  linked and changelog-marked AGENTS.md files accurate lines
- `doctor` notes an AGENTS.md without a tracker entry, which `update`
  never syncs
- this repository's AGENTS.md has no tracker entry since commit
  `e2efae2` dropped it as a registration leftover; decided with user to
  keep it hand-maintained rather than let slopctl take it over; the
  `## GitHub Workflow` section was added by hand
- version bump: 27.0.0 to 27.0.1 (PATCH - bug fixes)

### 2026-12-22 (v27.0.0, merge, doctor --smart and the model catalog retired)

- phase 5 of `docs/MERGE-RETIREMENT-PLAN.md`: slopctl no longer calls an
  LLM or reads an API key; `merge`, `doctor --smart`, `models`,
  `llm.rs`, `model_defaults.rs` and their tests are gone (about 4,200
  lines); `update` syncs AGENTS.md sections and changelog headers, and
  `slopctl diff` hands template changes for edited files to the user or
  their coding agent
- soft retirement for one version, as decided: hidden `merge`/`models`
  commands and a hidden `doctor --smart` flag exit with a note naming the
  replacement; a `merge:` or `models:` config section that sets
  something warns once per file on stderr, is ignored and dropped on the
  next save, and `config --set`/`--delete` on its keys fails naming the
  retirement; all become errors in v28.0.0 (phase 6)
- found while testing on this repository: every config an older slopctl
  saved has empty `merge: {}` and `models: {}` sections, so empty
  sections stay silent; otherwise every user would see the warning
- tracker: `FileStatus::Merged` and `template_sha` are gone; a
  `template_sha` an older `merge` wrote is moved into `original_sha` on
  load, so the merged file reads as edited and is kept (ignoring the
  field would have made `update` overwrite it, the SPEC-10 data loss)
- decisions with user: `init` keeps a modified file that would gain a
  new owner and records the owner instead of stopping; an unmodified
  file owned elsewhere with a different template stays an error, now
  naming the owners and the catalog conflict
- a template fetch drops a cached `model-defaults.yml`; the starter
  archive keeps `starter/defaults/model-defaults.yml` until v28.0.0 for
  slopctl v26 and older; the release job no longer verifies it
- the starter `UPDATES.md` intro no longer mentions `merge`; workspaces
  whose `update` since v26.4.0 recorded the header get it refreshed
- SPEC sections 4.3, 8.2, 8.5, 9.4 describe the retirement; SPEC-10,
  36, 37, 45 and 47 are superseded; README and AGENTS.md updated
- upgrade impact: run `slopctl templates --update` once; files `merge`
  wrote are kept as edited; delete `merge:`/`models:` config sections
- version bump: 26.5.0 to 27.0.0 (MAJOR - commands removed)

### 2026-12-22 (v26.5.0, slopctl diff)

- phase 4 of `docs/MERGE-RETIREMENT-PLAN.md`: new read-only command
  `slopctl diff [PATH]... [--name-only]` shows what `update --force`
  would write, as plain unified diffs from the workspace to the
  templates, for the user or the coding agent they already run
- it covers every provided file that differs from its template, missing
  and untracked files included; for an edited AGENTS.md one diff per
  section `update --force` would add, refresh or remove; for changelog
  files only the part above the marker; symbolic links are left out
- the output has no colors, so it can be piped into a file or a prompt;
  the README shows the handoff to a coding agent
- the hints of `update`, `init` and `doctor` for modified, merged and
  untracked files, kept AGENTS.md sections and kept changelog headers
  now name `slopctl diff`; `doctor` sends a missing or unassembled
  AGENTS.md to `update`, which handles both since v26.3.0
- left for phase 5: the two `init` conflicts that name `merge`, because
  `--force` does not override them
- `Part` carries its body text; new dependency `similar` 2.7
  (Apache-2.0, no dependencies of its own), already in the lock file
  through mockito
- version bump: 26.4.0 to 26.5.0 (MINOR - new command)

### 2026-12-22 (v26.4.0, changelog header sync)

- phase 3 of `docs/MERGE-RETIREMENT-PLAN.md`, SPEC-52 resolved: the part
  of a changelog file above its marker, the header, follows its template
  without an LLM; nothing writes below the marker, under any flag
- bare `update` refreshes an unedited header, records one that equals
  the template, and keeps and lists an edited one; `--force` replaces an
  edited header and keeps the log
- `update --file UPDATES.md` (and `--skill` on a skill file with a log)
  refreshes only the header instead of failing; an edited header needs
  `--force`
- the header is the part `head` in the file's tracker entry and goes
  through the same `decision::plan_part` table as an AGENTS.md part
  (`template_manager/changelog.rs`); without a record, a file that is
  still exactly what slopctl wrote has an unedited header
- fixed while moving code: partial `update` planned changelog files
  before dropping symbolic links, so `--force` would have written a
  header through a link (SPEC-49); now planned after the link check
- starter `recent-updates` skill (1.0 to 1.1) describes the new rule;
  the starter `UPDATES.md` intro keeps its text until phase 5, because no
  workspace has a recorded header yet and grown logs would see a changed
  header as edited
- version bump: 26.3.0 to 26.4.0 (MINOR - `update` writes changelog
  headers, `update --file UPDATES.md` works)

### 2026-12-22 (v26.3.0, AGENTS.md part sync)

- phase 2 of `docs/MERGE-RETIREMENT-PLAN.md`, SPEC-52 partly resolved:
  template changes reach a customized AGENTS.md without an LLM
- bare `update` regenerates a missing, deleted or unedited AGENTS.md
  and syncs the fenced parts of an edited one: new parts are inserted
  after the last part of their section, unedited parts refreshed,
  dropped parts removed; edited or deleted parts are kept and listed,
  and `--force` replaces or restores them; the user's text is never
  written and the file stays `Modified`
- an AGENTS.md from before the fences registers on the first `update`:
  fragments found word for word are fenced and recorded; one whose
  heading is there but whose text differs is kept and listed
- `init` on an edited AGENTS.md syncs its parts instead of pointing
  to `merge`, so `init --lang B` adds B's sections
- `remove --lang`/`--agent`/`--all` take the released owners' parts out
  of AGENTS.md, listed in the dry run and before the confirmation
- the decision is the pure, table-tested `decision::plan_part`; the
  line editing is `parts::Document`; the I/O is
  `template_manager/agents_md.rs`
- `update` now resolves the stored mission for AGENTS.md
  (`template_engine::main_fragments`), so the `mission` part is never
  taken for a dropped part
- `update --file AGENTS.md` points to bare `update` instead of `merge`
- verified end to end: a workspace set up by v26.0.1 with its own team
  section gets the `github-workflow` section from one `update`, its other
  nine sections registered and its own text untouched
- version bump: 26.2.0 to 26.3.0 (MINOR - `update`, `init` and `remove`
  now write AGENTS.md)

### 2026-12-22 (v26.2.0, fenced AGENTS.md fragments)

- phase 1 of `docs/MERGE-RETIREMENT-PLAN.md`: every fragment slopctl
  writes into AGENTS.md sits between `<!-- {fragment <key>} -->` and
  `<!-- {/fragment} -->`; the key is the fragment's catalog source
  relative to its template system, `mission` for a custom mission
- the tracker entry of AGENTS.md records the SHA of each part's text
  (`parts`); older slopctl versions ignore the field, so no tracker
  format bump
- new `src/parts.rs` (`fence`, `parse`); `doctor` reports a broken fence
  as an informational `Fence` finding and reads AGENTS.md once for this
  and the template-marker check (`has_template_marker` now takes content)
- the layer fragment key moved to `template_layer::relative_source`,
  shared by layer merging and the fence key
- plan correction: overlays cannot define AGENTS.md fragments (their
  targets must start with `$workspace`), so the overlay key rule the plan
  proposed is not needed; section ranges and the in-place writer move to
  phase 2, their first user
- no behavior change for existing workspaces yet: a customized AGENTS.md
  is still kept by `init` and never touched by `update`; phase 2 syncs it
- version bump: 26.1.0 to 26.2.0 (MINOR - new AGENTS.md format and
  doctor finding)

### 2026-12-22 (plan to retire merge)

- decided with user: retire `merge`, `doctor --smart` and the model
  catalog (`model-defaults.yml`, `models`, `llm.rs`) in v27.0.0
- replacement: `update` keeps the fenced fragments of AGENTS.md and the
  header of changelog files in sync without an LLM, and a read-only
  `slopctl diff` hands template changes to the user or their coding agent
- retired config keys (`merge.*`, `models.*`) warn for one version and
  become unknown keys in v28.0.0, to see how a soft retirement feels
- new `docs/MERGE-RETIREMENT-PLAN.md` (six phases with todos), roadmap
  track 4, and SPEC-52 for the gap the `github-workflow` skill exposed:
  its AGENTS.md fragment cannot reach a customized AGENTS.md
- rationale: `merge` is unused in practice, needs an API key, and its
  provider handling churns (the temperature removal in v26.0.1)

### 2026-12-22 (v26.1.0, github-workflow skill in starter)

- the starter catalog ships a new top-level `github-workflow` skill and a
  `github` integration fragment (`github-workflow-summary.md`) for
  `$instructions`
- the skill covers GitHub work through the `gh` CLI only: auth checks,
  pull requests, merges, run monitoring, and branch-based Actions builds
  with automatic tagged releases and prerelease retention per branch
- README lists the new skill and summary
- verified with `templates --verify --strict`, `agents --verify --strict`
  and `models --verify --strict` against `starter/`, as the release job does
- version bump: 26.0.1 to 26.1.0 (MINOR - new skill installed into
  workspaces)

### 2026-12-18 (commit directly on develop)

- changes are committed directly on `develop`; feature branches only
  when the user asks for one
- the merged local feature branches were deleted (none existed on the
  remote)
- rationale: decision with user; short-lived feature branches piled up
  without adding anything

### 2026-12-18 (v26.0.1, no temperature in model catalog)

- the `temperature` catalog field and the code that sent it are gone;
  the shipped `openai` entry no longer sets `temperature: 0.0`, and no
  request carries a temperature
- a catalog that still sets `temperature` loads; the key is ignored
- rationale: no current OpenAI or Anthropic model accepts a temperature
  (decision with user)
- version bump: 26.0.0 to 26.0.1 (PATCH - an unused setting removed)

### 2026-12-18 (v26.0.0, model catalog drives every provider)

- `model-defaults.yml` is the only source of provider and model
  knowledge: each entry gains a required `api` (`openai`, `anthropic`
  or `ollama` wire format) and `max_tokens`, and optional `temperature`
  and `headers`
- the `Provider` enum is gone; `LlmClient::new` looks the provider up
  by name (`ModelCatalog::provider`), auto-detection takes the first
  keyed provider in catalog order (`ModelCatalog::detect_from_env`)
- request settings moved from code to the catalog: the token limit,
  the OpenAI temperature and the `anthropic-version` header
- the `ollama` format sends token limit and temperature under `options`,
  which Ollama reads; before, both went to the top level and were ignored
- the no-provider hint and the unknown-provider error list the catalog's
  key variables and names; `models --list` shows every setting
- the shipped catalog lists `anthropic` first so detection keeps its
  order; the catalog version stays 1, older releases ignore the fields
- rationale: no hardcoded providers or models (decision with user: an
  `api` field with three formats, request settings per provider)
- version bump: 25.4.1 to 26.0.0 (MAJOR - a catalog without `api` and
  `max_tokens` no longer loads; run `slopctl models --update`)

### 2026-12-18 (v25.4.1, openai and anthropic only in default models)

- `starter/defaults/model-defaults.yml` drops the `ollama` and `mistral`
  providers; the shipped catalog lists `openai` and `anthropic` only
- the code keeps all four providers, so a user catalog (`models.uri`)
  that defines `ollama` or `mistral` still works
- the merge no-provider error names only the shipped API key variables
  and points to `slopctl models --list`; README and SPEC say which
  providers ship
- rationale: catalog only, provider support stays in code (decision with
  user)
- version bump: 25.4.0 to 25.4.1 (PATCH - catalog content and messages)

### 2026-12-18 (v25.4.0, config --list --all)

- `config --list --all` (`-a`, requires `--list`) also lists every key
  that is not set, marked `(not set)`, in the workspace view and with
  `--global`; for template layers it lists the `uri`, `ref` and `path`
  of each configured layer, since unknown layer ids have no keys
- `Config::keys` and `EffectiveConfig::keys` return every key a config
  can hold; `Config::list` now builds on `Config::keys`
- rationale: shows which keys exist and which are unset without reading
  the help text (request from user)
- version bump: 25.3.2 to 25.4.0 (MINOR - new CLI option)

### 2026-12-13 (v25.3.2, 187-column limit in starter templates)

- every code line-length limit in `starter/templates` is 187: rustfmt
  `max_width` and the width settings that matched it (`array_width`,
  `attr_fn_like_width`, `chain_width`, `comment_width`,
  `doc_comment_code_block_width`, `fn_call_width`,
  `inline_attribute_width`), clang-format `ColumnLimit` for C and C++,
  and the limits in the Rust, C, C++ and shell conventions docs and
  skills (swift was already 187)
- rustfmt thresholds at 133 (struct literal and variant widths,
  alignment thresholds, short array elements) are unchanged; commit
  message limits (50/72) are not code line lengths and stay
- rationale: one line length across all languages (decision with user);
  this repo's own `.rustfmt.toml` stays at 167
- version bump: 25.3.1 to 25.3.2 (PATCH - template content only)

### 2026-12-05 (v25.3.1, AGENTS.md in the update skip report)

- bare `update` lists AGENTS.md as a skipped file, in the same indented
  form as UPDATES.md and other skips, and counts it in the files
  checked; the separate `AGENTS.md is not refreshed by update` note is
  gone
- rationale: both files are left to `merge` for the same user-facing
  reason, but came from two code paths (a `SkipReport` entry and a fixed
  `ui.info` line), so they looked different (decision with user); the
  line is still printed every run, because telling whether `merge`
  would change AGENTS.md needs the assembly only `merge` does
- version bump: 25.3.0 to 25.3.1 (PATCH - output wording only)

### 2026-12-05 (v25.3.0, starter served from slopctl.me)

- the built-in default source is the starter archive
  `https://slopctl.me/starter/slopctl-starter.tar.gz` (`path: templates`
  for the template catalog, `path: defaults` for agent and model
  defaults), defined once in `src/starter.rs`
- without a configured `fallbackUri`, the built-in source falls back to
  the same folder on GitHub (`slopctl/tree/main/starter/...`); a
  configured `uri` gets no built-in fallback
- rationale: step 3 of serving the starter from slopctl.me (decisions with
  user: built-in GitHub fallback, stable releases only)
- the site host is `GitHub::site_base`, injectable like the API and raw
  hosts, so no test reaches slopctl.me; the test clients point it at the
  mock server or a closed port
- `release.yml` gains a `starter` job that verifies `starter/` with the
  freshly built slopctl (`--strict`) and packs a reproducible archive;
  the release attaches it and sends the `slopctl-release` dispatch to
  `slopctl-site` (`SITE_DISPATCH_TOKEN`, a failed dispatch does not fail
  the release)
- publishing decision with user: the site pulls the archive from the
  latest release during its Pages build instead of slopctl committing it
  to the site repository; a missing archive warns and still deploys
- the V1 template error now points to `config --delete templates.uri`
  instead of the retired `slopctl-starter` URL
- `softprops/action-gh-release` moves from v2 to v3 in `build.yml` and
  `release.yml`; v3 only switches the action runtime from Node 20 to
  Node 24, which removes the Node 20 deprecation warning (slopctl-site
  got the same treatment for its Pages actions)
- version bump: 25.2.0 to 25.3.0 (MINOR - new default source with a
  built-in fallback, backward compatible)

### 2026-12-05 (v25.2.0, archive catalog sources)

- template, layer and defaults catalog sources accept an `http(s)` URL of
  a `.tar.gz` or `.tgz` archive: it is downloaded, extracted (one
  top-level directory, unsafe entries skipped), `path` selects the
  catalog folder inside it, and `ref` is rejected
- rationale: step 2 of serving the starter from slopctl.me (GitHub Pages
  serves static files only, decision with user: one fixed tarball);
  until now every `http(s)` URL that was not a git URL was assumed to be
  a GitHub tree URL
- `SourceKind` with `SourceKind::of` classifies a catalog URI once, and
  `CatalogSource::checked_kind` rejects a `ref` or `path` the kind does
  not take; `fetch_catalog_into`, `CatalogFile::fetch` and
  `check_freshness` match on it instead of three separate if chains
- archive sources record `content_hash` like local ones; `--verify`
  downloads the archive again and compares the hash
- a defaults catalog `path` may now name the file itself for git and
  archive sources too, as it already could for local sources (one
  `CatalogFile::read_below` for all three)
- HTTP error texts no longer say GitHub (`Request failed`,
  `Server rate limit exceeded`), since archives come from any host
- version bump: 25.1.1 to 25.2.0 (MINOR - new source kind, backward
  compatible; the default source is unchanged)

### 2026-12-05 (v25.1.1, starter catalog in repo)

- the starter catalog moves from the separate `slopctl-starter`
  repository into `starter/` (plain copy of its `main` at 730ad66,
  content identical to its `develop`): `templates/`, `defaults/` and
  `LICENSE`; the catalog keeps `id: slopctl-starter`
- rationale: first step of serving the starter from slopctl.me (decision
  with user): the starter is maintained here, the release on `main` will
  publish it as one tarball to the GitHub Pages site, and the GitHub tree
  URL of `starter/` becomes the built-in fallback; the 15 commits of
  starter history are not worth a subtree merge
- the `.rustfmt.toml` invariant is now in-repo: it must equal
  `starter/templates/rust-format-instructions.toml`, changed in the same
  commit and checked by hand; a CI `cmp` step was considered and dropped
  (decision with user); AGENTS.md no longer claims drift blocks
  `update`/`init`, since the file keeps its `rust` owner and is only kept
  as modified
- `Cargo.toml` excludes `starter/` from the crate package
- no behavior change yet: the default source still points at
  `slopctl-starter` until archive sources ship
- version bump: 25.1.0 to 25.1.1 (PATCH - catalog data, CI and packaging
  only)

### 2026-12-01 (v25.1.0, doctor owner check)

- the `doctor` check deferred since v22.5.0 ships in a narrower form
  (decision with user): a provided language or agent file whose tracker
  entry lacks an owner the catalog provides it for is reported as
  `Owners`, and `doctor --fix` adds the missing owners without touching
  the file
- rationale: the roadmap asked for entries whose owners are not
  installed, which cannot happen because owning an entry is what makes an
  owner installed (SPEC 10.1); integration and section files have no
  owners by design, and ownerless orphans were already `Unowned`; the
  remaining gap is an entry an older slopctl or a hand edit left without
  its owner, which `remove --lang`/`--agent` would skip and `update`
  never repairs because it does not record owners for an up-to-date file
- skill copies are not checked, since `update` replaces their owners
  with the placement's
- roadmap track 2 is empty
- version bump: 25.0.1 to 25.1.0 (MINOR - new doctor check and fix)

### 2026-12-01 (v25.0.1, third-party license manifest)

- roadmap 3.2: stable releases attach `THIRD-PARTY-LICENSES.html`, made
  by cargo-about 0.9.3 in a new `licenses` job in `release.yml` from
  `about.toml` and `about.hbs`; the job also runs on pull requests to
  main, so a license problem shows before the merge
- rationale: the item was listed as optional, but it closes a compliance
  gap; MIT, BSD-3-Clause, Apache-2.0 and Unicode-3.0 require their
  notices to travel with redistributed binaries, and MPL-2.0 requires
  telling recipients where the source is, while the zips carried only
  slopctl's own `LICENSE`
- license policy (decision with user): `about.toml` accepts MIT,
  Apache-2.0, BSD-3-Clause, Unicode-3.0 and MPL-2.0, the minimum the
  binary needs (BSD-3-Clause for `encoding_rs`, MPL-2.0 for `option-ext`);
  any other license fails the release; build and dev dependencies are
  not listed because they are not shipped
- `Cargo.toml` declares `license = "MIT"`, which cargo-about needs
- version bump: 25.0.0 to 25.0.1 (PATCH - release packaging only, no
  CLI change; v25.0.0 is already tagged)

### 2026-11-30 (v25.0.0, dry runs, versions and directories)

- last batch of the P2 issues (roadmap 2.6); part of the unreleased 25.0.0
- SPEC-29: `init --dry-run` without a template cache, or with a layer
  that is not fetched, fails with a hint to run `templates --update`
  instead of exiting 0 without a preview (decision with user: no fetching
  in a dry run); the catalog version is checked by the strict loader for
  every command; `update` creates missing agent directories; a local
  template source missing from the cache is an error in full runs too
- every P2 issue of the spec is resolved; roadmap 2.6 is empty
- breaking: `init --dry-run` without a cache exits non-zero; `init` and
  `update` fail when the cache lacks a referenced file
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, catalog sources and verify)

- fifth batch of the P2 issues (roadmap 2.6); part of the unreleased 25.0.0
- SPEC-07: `agents.uri` and `models.uri` take git URLs, with new
  `agents.ref`/`agents.path` and `models.ref`/`models.path` keys (decision
  with user); the source precedence is `--from`, the configured uri, the
  file the baseline ships, then the default; `templates --update` now
  refreshes both catalogs instead of only fetching missing ones (decision
  with user), and a baseline's own copy no longer overrides `agents.uri`
- SPEC-08: an unreachable source is a warning in every `--verify`, and the
  new `--strict` flag makes it fail (decision with user); every fetch
  records its source, and `--verify` without `--from` compares with it;
  local sources are compared by a hash over every file and GitHub tree
  URLs by the newest commit of the catalog folder (decision with user), so
  a changed skill file is noticed
- breaking: `agents --verify` and `models --verify` pass when the source
  is unreachable unless `--strict` is given; a cache fetched before this
  version counts as stale until the next `templates --update`
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, flags, paths and workspace root)

- fourth batch of the P2 issues (roadmap 2.6); part of the unreleased 25.0.0
- SPEC-49: paths are normalized lexically, so a target linked to
  AGENTS.md (e.g. CLAUDE.md) is no longer keyed as AGENTS.md, which let
  update and merge write over it; no command writes through a symbolic
  link at a target, under any flag
- SPEC-41: `remove --yes` answers the confirmation, `--force` only widens
  what is deleted and still asks (decision with user: a strict split);
  `init --force` replaces untracked files like `update --force` (decision
  with user); SPEC-28 is resolved with it
- SPEC-50: the workspace is the nearest directory with `.slopctl/`, up to
  the git root or home; `init` in a subdirectory uses it (decision with
  user); `update`, `merge`, `remove` and `doctor` refuse to run outside a
  workspace; `status` runs and says none was found (decision with user)
- breaking: `remove --force` asks unless `--yes` is given; workspace
  commands fail outside a workspace
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, merge and doctor fixes)

- third batch of the P2 issues (roadmap 2.6); part of the unreleased 25.0.0
- SPEC-37: `merge` refreshes unedited copies with a plain copy and no LLM
  (decision with user) and records the SHA of a file that matches its
  template again; a failed or truncated merge exits non-zero after the
  tracker is saved; new flags `--resume` and `--discard-partial` handle a
  leftover `.partial` (decision with user)
- SPEC-44: `doctor --fix` restores a missing file from the template cache
  and prunes its entry only when the catalog no longer provides it
  (decision with user); a missing AGENTS.md is left to `merge`; hints
  point to `update --force` and `merge`; `--dry-run` requires `--fix`; the
  marker fix keeps line endings and records the SHA; new checks for
  unowned orphans, keys outside the workspace, untracked files at catalog
  targets, a backed-up tracker, unfetched or stale layers, installed
  languages and agents the catalog lost, and detected agents
- SPEC-45: `doctor --smart` checks AGENTS.md before the provider, fails on
  a truncated reply, and takes a fenced json block or the first complete
  array of objects (decision with user: a stricter parser, no schema)
- breaking: `doctor --dry-run` without `--fix` is a usage error; `merge`
  exits non-zero when a merge failed
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, validation and tracker format)

- second batch of the P2 issues (roadmap 2.6); part of the unreleased 25.0.0
- SPEC-02: config files reject unknown keys (decision with user: a hard
  error); `config --set` checks values (no git source for `agents.*` and
  `models.*`, a layer id in one scope only, a known `merge.provider` once
  the model catalog exists); `config --list` marks inactive
  `templates.ref`/`templates.path`
- SPEC-04: `templates.yml` rejects unknown keys in every section, agent
  sections through a strict `AgentSection`; a name that is both a shared
  group and a language is a load error and a `templates --verify` issue
- SPEC-13: the tracker is written sorted as `format: 2` with `files`; the
  old bare map still loads; a malformed entry is skipped with a warning,
  a newer format is refused; `none` and `all` cannot name a language or
  agent
- breaking: a config or catalog file with a stray or misspelled key fails
  to load until it is fixed
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, small P2 fixes)

- first batch of the P2 issues (roadmap 2.6); part of the unreleased 25.0.0
- SPEC-03: `config` modes (key, `--set`, `--list`, `--delete`) are
  mutually exclusive, and `--set` is accepted once
- SPEC-28: `init --lang` and `--force` help texts describe what they do;
  unifying `--force` stays with SPEC-41
- SPEC-35: `update` reports untracked files at catalog targets as "exists
  but not installed by slopctl", not as local modifications
- SPEC-42: `remove` drops the entries of missing files only the removed
  owners had
- SPEC-43: `remove` and `--purge` normalize every path before deduplicating;
  catalog paths were resolved against the process working directory, so
  in tests they were never found and in a workspace behind a symlink they
  were listed twice
- SPEC-09: `templates --list` lists each skill once, under its list, marks
  installed ones, and shows orphaned skills in their own section
- SPEC-47: model-catalog errors point to `slopctl models --update`
- SPEC-51: stale comments and README lines fixed (placement, Vibe as a
  cross-client reader, no `merge --list-models`)
- SPEC-33 was already resolved; a test now covers it
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, remaining P1 issues)

- track 2.5 of the roadmap; part of the unreleased 25.0.0
- SPEC-01: a configuration file that exists but does not parse stops
  `templates`, `agents`, `models` and `merge` with an error naming the
  file; before, it was ignored and the defaults were used
- SPEC-14: files are recorded right after each write or deletion, and the
  tracker is saved even when a step fails (`apply_refresh` with
  `refresh_files`, and `init`), so a failed run leaves no untracked files
- SPEC-34: `update` rejects two different sources for one target with
  both sources and owners, instead of letting the last one win
- SPEC-40: `remove` decides before its preview which files other owners
  still need; the preview and the confirmation list them as kept with the
  owners, and the run deletes exactly the rest
- SPEC-12 closed as superseded (decision with user): no command decides
  by "no owners" since tracks 2.1 to 2.4; no tracker schema change
- removed the unused `FileTracker::release_owner` and
  `FileTracker::is_unreferenced`
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, AGENTS.md from the installed state)

- track 2.4 of the roadmap; part of the unreleased 25.0.0
- SPEC-16: AGENTS.md is assembled from every installed language and
  agent plus the run's own; a second `init --lang` or a forced
  `init --agent` no longer drops a language's section
- new workspace config key `mission`: `init --mission` and
  `merge --mission` store it (not in a dry run), later runs use it
  (decision with user: config.yml rather than the tracker)
- SPEC-15: whether AGENTS.md is customized comes from the tracker, as
  for every file; `init` regenerates an unedited one and keeps an edited
  one with a `merge` hint (decision with user: no LLM call from init);
  `status` shows from template, customized or not installed by slopctl;
  `remove --purge` follows the same rule
- `is_file_customized` replaced by the line-based `has_template_marker`,
  used by `doctor` only; assembly drops a CRLF marker line too
- SPEC-36: `merge` covers every installed language, like `update`
  (`effective_language_scope`); `merge --lang` must be installed
- SPEC-17: partial update decides changelog protection on the selected
  targets, skill files included; a missing changelog file can be created
- finding, not changed: with the starter catalog Rust cannot share a
  workspace with Swift, C or C++, as their `.editorconfig` differ
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, URL skills from the cache)

- track 2.3 of the roadmap; part of the unreleased 25.0.0
- SPEC-05: URL skills of the baseline, like those of layers, are loaded
  as their cached copies (`template_layer::resolve_url_skills`, from the
  manifest's `url_skills`); `init`, `update` and `merge` never download
  skills, so `init` no longer installs a newer revision than the cache
- a URL skill the cache does not hold fails strict loads with a
  `slopctl templates --update` hint and is skipped with a warning by
  lenient loads (`remove`, `status`)
- SPEC-06: layer skill names are checked after the rewrite, so two URLs
  ending in the same path component no longer clash; caching a URL skill
  whose name already exists in the cache fails the fetch; a repository
  root `SKILL.md` is named from its frontmatter, not the tarball directory
- SPEC-26: partial update matches skills by name only
- removed the engine's skill download path, `cached_skill_dir` and
  `GitHub::fetch_repo_extracted_into`; `templates --list` still labels
  URL skills `(GitHub)`, from the manifests
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, skill placement as reconciliation)

- track 2.2 of the roadmap; part of 25.0.0, which is not released yet
  (decision with user: no separate MAJOR bump)
- new `src/placement.rs`: placement is a pure function of the catalog
  and the installed languages and agents; resolution places skills from
  it, which replaces per-run routing and hydration (SPEC-24)
- `init`, `remove` and bare `update` reconcile the tracked copies of
  every catalog skill against the placement after the command: missing
  copies are created, unedited copies no longer placed are deleted,
  modified ones are kept unless `--force`, untracked files are never
  touched; narrowed runs reconcile against the full placement too
- skill owners are informational: requiring languages and agent plus
  the installed agents reading the directory, replaced on every
  reconciliation (`FileTracker::assign_owners`); no more owner stamping
  from command flags (SPEC-20) or deletion by location (SPEC-21, SPEC-23)
- `init` preflight never fails on a skill copy: owner expansion is no
  conflict, and an untracked differing copy is kept with a report
  (`PlannedFileActionKind::SkipUntracked`, `--force` replaces it)
- `remove --all` removes every agent and reconciles: language and
  top-level skills end up in `.agents/skills` (decision with user)
- SPEC-27: an agent skill named like a shared skill overrides it for that
  agent; `templates --verify` explains variants instead of warning
- a customized AGENTS.md that `init` keeps still records the language
  and agent it installs (`FileTracker::add_owners`), so they count as
  installed without stamped skill owners
- `remove` shows skill copies it places or deletes in its preview and
  confirmation; without a template cache it leaves skills alone
- upgrade note: an agent an older version stamped onto skill copies stays
  installed until `remove --agent` releases it
- the deferred items of roadmap 2.2 are done except a `doctor` check for
  ownerless entries of non-skill files, which stays on the roadmap
- version: stays 25.0.0

### 2026-11-30 (v25.0.0, installed means owning a tracker entry)

- SPEC-19 resolved: a marker directory (e.g. `.claude/` created by the
  agent app) no longer makes an agent installed anywhere; installed
  means owning a tracker entry, and only `init` installs an agent
- `update` and `merge` scope over the installed agents; skill placement
  covers the installed agents plus `--agent`; `remove`'s last
  cross-client reader check reads the tracker, and its skill-directory
  search covers every catalog agent
- `--agent` must be installed for bare and partial `update` and for
  `merge`, with a `slopctl init --agent` hint; partial update no longer
  installs an agent by refreshing one of its files
- SPEC-46 resolved: `status` reads installed agents from the tracker and
  lists marker-only agents as "Detected, not installed"; `status -v`
  lists only tracked files; `templates --list` marks installed agents
  from the tracker
- removed `update`'s per-agent creation gate (`may_create_missing`,
  `RefreshBucket::SkipAgent` and its skip report), which can no longer
  trigger; `Owner::require_installed` replaces
  `FileTracker::require_installed` so `merge` can check a list
- breaking: a workspace that relied on a marker directory loses that
  agent's skill placement and update scope until `slopctl init --agent`
  installs it; stale-skill pruning in `update` then removes unedited
  tracked copies in that agent's skill directory
- rationale: track 2.1 of the roadmap, one definition of installed; it
  is complete with this change
- version bump: 24.0.2 to 25.0.0 (MAJOR - requires user action for
  marker-only agents, partial update and merge reject uninstalled agents)

### 2026-11-30 (v24.0.2, remove releases owners in every mode)

- SPEC-38 resolved: `remove --all` releases every installed agent, so
  AGENTS.md no longer keeps agent owners and `init --agent` works again
  afterwards; languages keep their files and stay installed
- `remove --agent`/`--lang` release the owner also when no files are
  left ("No files found"), so a language or agent whose files were
  deleted by hand no longer stays installed forever
- `remove --purge` drops the tracker entries of missing files and keeps
  the files it preserved without owners (`FileTracker::release_all`),
  also when there was nothing left to purge
- early returns save the tracker only when something changed; dry runs
  and a declined prompt release nothing
- `FileTracker::clear_owner` returns whether it released anything; it
  and `release_owners` count with `filter` because `any` would stop at
  the first match and leave later owners in place
- rationale: track 2.1 of the roadmap, one definition of installed
- version bump: 24.0.1 to 24.0.2 (PATCH - bug fix)

### 2026-11-30 (v24.0.1, update --lang requires an installed language)

- SPEC-31 resolved: `update --lang L` and `update --file`/`--skill
  --lang L` fail when L is not installed, with a hint to run
  `slopctl init --lang L`; before, they installed L's files and
  recorded L as owner without its AGENTS.md fragment
- new `FileTracker::require_installed(Owner, name)` holds the check and
  the message; `update --agent` uses it too, with unchanged wording
- update tests that used `update --lang` as an installer now record
  Rust++ as installed first (`install_rpp`), and `break_tracker`
  replaces a tracker the setup already wrote
- rationale: track 2.1 of the roadmap, one definition of installed;
  init installs, update only refreshes
- version bump: 24.0.0 to 24.0.1 (PATCH - bug fix)

### 2026-11-30 (v24.0.0, roadmap tidied after shipped items)

- `docs/ROADMAP.md` drops track 1 (all seven refactoring phases merged
  by v23.6.0) and item 3.1 (installs into the home directory removed in
  v24.0.0); its header and shipped-work line name v24.0.0
- track and item numbers stay fixed when an item is removed, so
  references such as roadmap 3.1 in this log and in AGENTS.md keep
  pointing at the right item; AGENTS.md records this rule and no longer
  lists refactor phases as roadmap content
- rationale: the roadmap holds open work only, and both items had
  shipped; the next track is 2.1, one definition of installed
- no version bump: documentation only, and v24.0.0 is not released yet

### 2026-11-26 22:00 (v24.0.0, no installs into the home directory)

- removed the `$userprofile` placeholder: a `$userprofile` target in
  `templates.yml`, a layer or an overlay now fails to load, and every
  catalog path must start with `$workspace`
- removed `userprofile_skill_dir`; a catalog or overlay that still sets
  it fails to load
- `agent-defaults.yml` moved to version 2, where `prompt_dir` is
  optional; a version 1 catalog fails with a hint to run
  `slopctl agents --update`, and `models` names its own command
- `TemplateManager` and `TemplateEngine` no longer store the home
  directory; skill placement lost its home-directory branches and the
  dead empty-list fallback
- files an older slopctl installed into the home directory keep the
  v23.3.8 protection: `remove` and stale-skill pruning never delete them
- SPEC-25 closed by removal; roadmap 3.1 marked implemented
- slopctl-starter: `agent-defaults.yml` version 2, no
  `userprofile_skill_dir`, Vibe prompts in `$workspace/.vibe/prompts`,
  no `prompt_dir` for Goose and Cline; the starter change and this
  release must be published together, since each rejects the other
- rationale: every supported agent reads project-local skills, and
  files outside the workspace are shared with other projects
- version bump: 23.6.0 to 24.0.0 (MAJOR - removed placeholder and
  catalog field, catalog schema version 2)

### 2026-11-26 20:00 (v23.6.0, decision: no installs into the home directory)

- decided: slopctl installs only into the workspace; `$userprofile`
  targets and the `userprofile_skill_dir` catalog field will be removed
  (roadmap 3.1, not implemented yet)
- rationale: every supported agent reads project-local skills now, and
  files outside the workspace are shared with other projects, which is
  the root of SPEC-25; removing the feature closes its open part instead
  of a placement fix
- AGENTS.md forbids new code or catalog entries that write outside the
  workspace; the existing protection for files earlier versions put
  there stays
- no version bump: documentation only

### 2026-11-26 (v23.6.0, module compaction and API surface)

- refactor phase 7: the crate exposes only `app::run_from_args` and
  `Result`; every other module is private and every re-export in
  `lib.rs` is `pub(crate)`, so `dead_code` now sees test-only functions
- deleted the test-only `has_agent`, `get_installed_language`,
  `github::repo_relative_template_path`, `TemplateEngine::config_dir`
  and `TemplateManager::verify(&str)`; `git::tests::make_repo` moved to
  `test_support.rs`, and the `copy_dir_all` doctest became a unit test
- `template_manager/defaults.rs` replaces `agents.rs`, `models.rs` and
  `catalog_file.rs` and holds the `DefaultsCommand` table from `app.rs`;
  `smart.rs` folded into `doctor.rs`, its only user
- `download_manager.rs` became `cache_url_skills` next to `fetch_catalog`;
  `UrlSkillNames` moved to `template_layer.rs` with the manifest
- `partial_update.rs` is now `update.rs`, `scope.rs` holds the workspace
  scope resolution, and `configured_layers` is
  `EffectiveConfig::configured_layers`; `status` absorbed `list_workspace`
- not done from the plan: sharing one URL skill fetch between the cache
  and `install_skills`; both already share `discover_skills_at`
- rationale: one file per command or concern, and an API surface that
  matches the single binary that uses it
- phase 6 is ticked in `docs/REFACTOR-PLAN.md` and `docs/ROADMAP.md`;
  phase 7, the last, is ticked when this branch merges
- version bump: 23.5.2 to 23.6.0 (MINOR - file layout and library API
  surface, as the plan notes)

### 2026-11-26 (v23.5.2, engine split)

- refactor phase 6: `template_engine.rs` (1282 lines) becomes
  `template_engine/` with `mod.rs`, `resolve.rs`, `skills.rs` and
  `markers.rs`; function bodies are moved, not rewritten
- the install half of `init` (preflight, writing, tracking) moves to
  `template_manager/init.rs` as `TemplateManager` methods, together with
  the former `update.rs`; `TemplateManager::update` is now `init`, so
  the file and method names match the command
- tests moved with their code: marker tests to `markers/tests.rs`,
  preflight and install tests to `init/tests.rs`; two shared fixture
  helpers moved to `test_support.rs`
- the engine's `now` field is gone; only the install half used it
- not done from the plan: the `SkillPlacement` type that would unify the
  forward and inverse skill directory rules is new design with a
  behavior change, not a move, so it waits for its own change
- rationale: one concern per file; resolution, placement and markers can
  be read and changed without the install code around them
- phase 5 is ticked in `docs/REFACTOR-PLAN.md` and `docs/ROADMAP.md`
- version bump: 23.5.1 to 23.5.2 (PATCH - file layout only)

### 2026-11-26 (v23.5.1, pure decision functions)

- refactor phase 5: new `src/decision.rs` holds the install and refresh
  decisions; `inspect_target` gathers the facts about a target once,
  `plan_install` and `classify_refresh` decide over them without I/O
- removal (`keep_reason`), merge (`plan_diverged`) and legacy tracker
  migration (`partition_legacy`) get the same treatment
- table tests list every `FileStatus` and flag combination exactly once;
  the helper fails on gaps or overlapping rows
- resolution reads no tracker anymore: callers pass the installed
  languages in `UpdateOptions.installed_languages`
- user-visible: a directory at an `update` target reports "exists as a
  directory" like `init`, instead of a hashing error; `init` reads the
  tracker once, so a broken tracker warns once instead of twice
- not done from the plan: no separate URL-skill fetch stage, as
  resolution against the cache already runs offline; no report structs
  for `status` and `templates --list`, since output capture already
  makes their lines assertable and a struct layer would duplicate them
- rationale: every branch of these rules was only reachable through a
  filesystem fixture; now each rule is one function with a full table
- phase 4 is ticked in `docs/REFACTOR-PLAN.md` and `docs/ROADMAP.md`
- version bump: 23.5.0 to 23.5.1 (PATCH - internal refactor, two small
  message fixes)

### 2026-11-26 (v23.5.0, command-level DRY)

- refactor phase 4: `TemplateManager` session helpers (`catalogs`,
  `catalogs_lenient`, `effective_config`, `require_global_templates`,
  `open_tracker`) replace the argument lists repeated at every command
- `TemplateConfig::load` and its section walks replace hand-written
  loops; `EffectiveCatalogs::require_known_language`, tracker absolute
  entries, `is_current` and `has_local_changes` replace inline copies
- `update` and `update --file`/`--skill` share `resolve_workspace_sets`;
  a `SkipReport` prints what a full update left alone
- `remove`, `verify` and `doctor` share preview, confirmation, section
  and issue helpers; GitHub skill discovery and raw URLs exist once
- LLM streams are parsed by functions that read any `BufRead`, tested
  from byte slices; `app.rs` splits `run_init`/`run_templates` out of
  `run`, shares fallback handling, and decides `config` actions in the
  pure `ConfigAction::from_flags`
- behavior: `update --file`/`--skill` now resolve every installed
  language instead of only the alphabetically first (SPEC-32 resolved)
- behavior: `merge` splits at a standalone changelog marker line, so a
  mention of the marker in running text no longer cuts the document
  (SPEC-17, merge part resolved)
- not done from the plan: three catalog walks stay hand-written because
  they need a fixed order or a subset; `templates` keeps its own runner
  instead of one table with `agents`/`models`, whose messages differ;
  `handle_config` stays in `app.rs`; `describe_origin_switch` is not
  hoisted, which would have reported switches for files left alone
- rationale: one copy of each command step; the parsers and the config
  action logic are now testable without HTTP or a workspace
- phase 3 is ticked in `docs/REFACTOR-PLAN.md` and `docs/ROADMAP.md`
- version bump: 23.4.12 to 23.5.0 (MINOR - partial update scope and
  merge split behavior change, as the plan notes)

### 2026-11-26 (v23.4.12, core DRY)

- refactor phase 3: config keys live in one table (`SCALAR_KEYS` with
  `scalar`/`scalar_mut`), and the agents and models sections share
  `CatalogSourceConfig`; `config.yml` is unchanged
- `file_tracker::Provenance` carries owners, category and origin for
  `ResolvedFile`, `ResolvedContent` and merge's `FileClass`; one
  `FileTracker::record` replaces the two record methods and
  `set_origin`, so recording and origin can no longer drift apart
- `Owner` (`Lang`/`Agent`) folds the doubled owner methods into one each
- the engine resolves placeholders through `agent_defaults` only, and a
  `Resolution` struct carries the per-run skill placement values, so
  three `too_many_arguments` allows are gone
- new `utils` helpers (`read_yaml`, `write_yaml`, `write_file_with_mkdir`,
  `read_dir_lenient`, `display_path`, `sorted_keys`, shared defaults
  catalog loading) replace hand-written copies; `normalize_path` moves
  to `utils`
- `UpdateOptions` derives `Default`, `ChatMessage` has `system`/`user`
  constructors, and `AGENTS_MD` names the main file
- rationale: the same logic was written out by hand in several places;
  one copy each keeps changes in one spot and leaves less to cover
- user-visible: counts print the right singular or plural form
  (`1 skill`, `4 template files`) instead of a literal `(s)`; an
  unreadable `templates.yml` in a source is reported as invalid; the
  guard outputs differ only in those count lines
- phase 2 is ticked in `docs/REFACTOR-PLAN.md` and `docs/ROADMAP.md`
- version bump: 23.4.11 to 23.4.12 (PATCH - internal refactor, small
  output wording fix)

### 2026-11-26 (v23.4.11, environment and clock injection)

- refactor phase 2: `TemplateManager::new` is the only code that reads
  environment variables and the clock; it stores `env` and `now` on the
  manager, and the XDG directories, LLM API keys, tracker install dates
  and catalog manifest dates all come from there
- `LlmClient::new` and `Provider::detect_from_env` take the environment
  lookup; `fetch_catalog` takes the manager instead of four separate
  arguments
- the GitHub raw-download throttle moves from a process-wide static into
  the `GitHub` value, shared by its clones, with a fixed clock in tests
  and the wait computed by the pure `throttle_delay`
- tests no longer set or remove environment variables: all 54 unsafe
  env writes and the global `ENV_LOCK` are gone, and tests pass
  non-capturing closures as the environment instead
- rationale: env writes forced one global lock across unrelated tests
  and made them order-sensitive; with injected values the tests run in
  parallel and assert exact timestamps and throttle waits
- phase 1 is ticked in `docs/REFACTOR-PLAN.md` and `docs/ROADMAP.md`
  now that `feature/output-sink` is merged
- no user-visible change; the behavior guard outputs are byte-identical
- version bump: 23.4.10 to 23.4.11 (PATCH - internal refactor)

### 2026-11-25 (v23.4.10, output sink)

- refactor phase 1: every user-facing line goes through the new `ui::Ui`
  sink (`src/ui.rs`) instead of `println!`/`eprintln!`; the template
  manager owns it, engine and download manager carry a clone, and free
  functions that print take `ui: &Ui`
- `ui::Mark` is the one place symbols get their color; helpers cover
  marked lines, list items, headings, progress lines, the dry-run
  closing line, the cancel line, and errors, hints and warnings on stderr
- `#![deny(clippy::print_stdout, clippy::print_stderr)]` in `lib.rs`
  keeps direct printing out of the library for good
- loader warnings are data now: `TemplateSystems.warnings`,
  `EffectiveCatalogs.warnings` and `FileTracker.warnings`; callers print
  them, and command code opens the tracker with `FileTracker::open`
- tests capture output with `test_support::capture` and assert messages;
  `manager_in` uses a silent sink, so test runs no longer print
- rationale: tests could only check side effects, never what a command
  told the user; one injectable sink makes messages testable and
  removes the hand-written symbol and color code at every call site
- user-visible: `slopctl agents --list` into a closed pipe no longer
  panics with exit 101, `remove --purge` reports a declined
  prompt as `✗ Operation cancelled` like the other modes, and saving
  an unreadable tracker no longer prints a second backup line; the
  guard outputs of `status`, `doctor`, `templates --list`,
  `templates --verify`, `config --list`, `agents --list`,
  `update --dry-run` and `merge --dry-run` are byte-identical
- version bump: 23.4.9 to 23.4.10 (PATCH - internal refactor, small
  output fixes)

### 2026-11-19 23:09 (v23.4.9, roadmap moved to docs)

- `ROADMAP.md` moves to `docs/ROADMAP.md` and becomes the single list of
  planned and open work: the seven refactor phases from
  `docs/REFACTOR-PLAN.md`, the open `SPEC-NN` issues grouped by the
  tracks of the spec's target model, the items deferred since v22.5.0,
  and the three feature decisions from the old file
- rationale: open work was scattered over the root roadmap, the spec's
  issue register and suggested order, old changelog entries and the new
  refactor plan; one file in `docs/` next to the spec and the plan gives
  each session one place to look, while every item still points at the
  file that holds its detail
- `docs/SPEC.md` and AGENTS.md point at the new location; AGENTS.md
  documents that the roadmap never duplicates the changelog and that a
  refactor phase is ticked in both files when it merges
- version bump: 23.4.8 to 23.4.9 (PATCH - documentation only)

### 2026-11-19 01:15 (v23.4.8, coverage quality gate)

- 100% coverage on functions, lines, regions and branches is now a hard
  quality gate: `scripts/coverage-gate.sh` runs the coverage command and
  fails when any metric misses a single item
- a `Coverage Gate` job in `build.yml` and `release.yml` runs the script
  on Linux; pre-releases and releases depend on it, so nothing ships
  below 100%
- the gate reads the TOTAL row because cargo-llvm-cov has no branch
  threshold; it runs on Linux because some error paths are covered only
  by Unix permission and symlink tests
- `rust-toolchain.toml` adds `llvm-tools-preview`, which coverage needs;
  AGENTS.md makes passing the gate a precondition for every commit, and
  the roadmap item for a CI gate is done
- version bump: 23.4.7 to 23.4.8 (PATCH - CI and tooling)

### 2026-11-19 01:06 (v23.4.7, 100% coverage)

- `app` reaches 100%, which completes the coverage work: every production
  file is at 100% on functions, lines, regions and branches
- `agents` and `models` share one `DefaultsCommand` table, so source
  resolution, fallback, bootstrap and the update/verify/list flow exist
  once; `templates` uses the same action check
- `config` resolves its scope once and loads and saves through it; a
  workspace `--delete` of a missing key no longer needs a global config
  directory to look for the key elsewhere
- `run_with_manager` takes collected arguments and a `&dyn Fn` factory,
  so the command flow is not split into one copy per caller type
- AGENTS.md documents the Unix-only tests for read-only and symlink error
  paths; ROADMAP.md notes that the CI coverage gate can now be decided
- version bump: 23.4.6 to 23.4.7 (PATCH - tests and internal cleanup)

### 2026-11-19 00:53 (v23.4.6, coverage of the template engine)

- `template_engine` reaches 100% on functions, lines, regions and
  branches; only `app` remains
- partial and full resolution share one file pass and one skill
  installation path; a partial run only filters targets and selected
  skills, which removed the separate partial installer and matcher
- `install_skills` takes a slice of `(name, source)` pairs instead of a
  generic iterator, so it compiles and is measured once
- behavior changes: hydrating a native-only agent skips languages that
  left the catalog instead of failing; a directory where AGENTS.md
  belongs is reported by preflight instead of an I/O error; agent
  instructions targeting `$instructions` become fragments like every
  other section; unreadable entries in a skill directory are skipped;
  resolution warnings for agent files are listed with the others
- preflight decides each existing target in one status match; AGENTS.md
  is written once from its content, and the writes of `update` share one
  error path; `merge_fragments` and the unused `resolve_target` are gone
- version bump: 23.4.5 to 23.4.6 (PATCH - tests, internal cleanup and
  small behavior fixes)

### 2026-11-19 00:38 (v23.4.5, coverage of merge, remove, verify and list)

- `merge`, `remove`, `verify` and `list` reach 100% on functions, lines,
  regions and branches; only `template_engine` and `app` remain
- behavior change: `merge` stops with an error when a file cannot be read
  as text; it used to send it as empty content to the LLM, whose answer
  would then replace the file
- `merge` builds its content map in one loop for `--agent` and detected
  agents, hashes written files from memory, and treats a failure to
  create the `.partial` file like a failed request; `llm_client()` sets
  up the provider for both `merge` and `doctor --smart`
- `remove` loads the tracker and catalogs once per command; its agent,
  all-agents and language collectors share one skill directory scan and
  one delete helper, and candidates are deduplicated once at the end
- `verify` checks file and skill sources with one function, fetches
  `templates.yml` with `GitHub::download_text`, and reports an unreadable
  local catalog once instead of again in the freshness check
- `templates --list` detects installed agents from the catalog it has
  already loaded; `utils::plural` replaces the plural helpers of doctor
  and merge
- version bump: 23.4.4 to 23.4.5 (PATCH - tests, internal cleanup and a
  safer merge of unreadable files)

### 2026-11-19 00:18 (v23.4.4, coverage of download, cache and doctor code)

- `download_manager`, `template_manager/mod`, `template_layer` and
  `doctor` reach 100% on functions, lines, regions and branches
- behavior change: a GitHub tree URL template source is fetched as one
  repository tarball whose catalog directory is copied like a git or
  local source, instead of one raw download per referenced file plus a
  tarball for bundled skills; URL skills from the same repository reuse
  that tarball, and its `templates.yml` is validated before the cache is
  replaced
- `copy_dir_all` skips `.git`, so a local source that is a git checkout
  no longer copies its git metadata into the cache; `git::clone_shallow`
  returns the checked-out commit
- `fetch_catalog` copies the catalog once for all source kinds, creates
  the cache directory right before the swap, and swaps through
  `swap_dirs`, whose rename is passed in so the rollback can be tested;
  the layer id check uses the catalog the fetch already parsed
- template layer merging dropped checks that could never fail: a layer's
  sources always point into its own cache, and agent defaults reject
  duplicate names
- doctor prints one line per checked file from a single status table,
  shares plural endings, and separates previewing from applying fixes;
  `TemplateManager::get_config_dir` was removed in favor of the field
- version bump: 23.4.3 to 23.4.4 (PATCH - tests, internal cleanup and a
  leaner tree URL fetch)

### 2026-11-19 00:02 (v23.4.3, coverage of the medium files)

- `config`, `github`, `template_manager/agents`, `template_manager/models`
  and `partial_update` reach 100% on functions, lines, regions and
  branches, along with the new `template_manager/catalog_file`
- `agents --update/--verify` and `models --update/--verify` were line-for-
  line copies of each other, and `DownloadManager` had two more copies of
  the catalog download; one `CatalogFile` (fetch, install, verify) now
  serves both catalogs, so its paths are written and tested once
- behavior change: a catalog is validated before it is written, also when
  downloaded; `--verify` stops at the first issue and reports it as
  `Verification failed: <issue>`
- `GitHub::download_text` replaces a temp-file round trip; GitHub URL
  parsing, tarball extraction and skill discovery lost guards that could
  never fail
- `update` and `update --file/--skill` share the dry-run preview and the
  copy-and-record step, and reuse the tracker they already loaded; a
  narrowed `update` resolves the whole workspace once instead of twice
- `update` counts files of never-installed agents for every owning agent,
  and a refreshed file's origin switch is computed without early returns
- `list_models_catalog` dropped an embedded-fallback label that could
  not occur, since loading fails without a catalog file
- AGENTS.md notes that or-pattern match guards are counted once per
  alternative
- version bump: 23.4.2 to 23.4.3 (PATCH - tests, internal cleanup and
  verify message wording)

### 2026-11-18 23:44 (v23.4.2, coverage of the small and medium files)

- phase 3 of the coverage work: `bom`, `cli`, `model_defaults`, `git`,
  `smart`, `update`, `file_tracker`, `agent_defaults`, `utils` and
  `agent_overlay` reach 100% on functions, lines, regions and branches;
  15 files are now complete
- new tests cover validation errors, missing and unreadable files
  (directories in place of files, Unix permissions), broken overlays and
  catalogs, legacy tracker migration failures, git launch failures and
  the `doctor --smart` setup and LLM error paths
- `TemplateManager::update` now requires a language or an agent itself;
  conditions that could never be false were removed there, in
  `validate_marker_path` and in the workspace skill-dir lookup
- directory listings go through `utils::read_dir_entries`, and tracker
  and legacy-file serialization is chained with the following write, so
  each has one testable error path instead of an unreachable one
- `remove_file_and_cleanup_parents` walks `ancestors()` instead of nested
  `if let` checks; overlay loading takes directory names from the entry
- `LinePrompt` holds `Box<dyn BufRead>`/`Box<dyn Write>` instead of being
  generic, so its logic compiles once and is measured once
- deleted the unused `FileTracker::workspace`; `cli.rs` gained a tests
  module that also runs clap's `debug_assert` on the CLI definition; it
  is declared with `#[path = "cli/tests.rs"]` because `build.rs` includes
  `cli.rs`, and a plain `mod tests;` there made `cargo fmt` fail
- shared test helpers: `break_tracker`, `write_minimal_catalog`
- version bump: 23.4.1 to 23.4.2 (PATCH - tests and internal cleanup)

### 2026-11-18 23:33 (v23.4.1, injected workspace and home directory)

- the working directory and the home directory are now read once, in
  `TemplateManager::new`, and stored as `TemplateManager.workspace` and
  `.home`; the 29 `std::env::current_dir()` calls and the
  `dirs::home_dir()` calls in commands, `app.rs` and the engine are gone,
  together with their untestable error paths
- `utils::global_cache_dir` and `Config::get_global_dir` take the home
  directory and no longer fail; `fetch_layers` and `agent_workspace_dirs`
  use the manager's workspace instead of a parameter or a lookup
- `TemplateEngine` owns its paths and is built with
  `TemplateEngine::new(&manager)`; the source resolvers and
  `handle_config` in `app.rs` take the manager
- decision (with user): inject the workspace instead of adding one test
  per call site that deletes its working directory
- tests no longer change the process working directory: they pass the
  workspace to `test_support::manager_in`, the integration and layer
  fixtures own a temp workspace, and the test home directory is an empty
  temp directory; only the two tests of `TemplateManager::new` still
  touch the real cwd, one of them covering the deleted-cwd error
- fixed an engine test helper that loaded catalogs with the repository
  root as workspace, where the project's own `.slopctl/config.yml` could
  leak in
- 567 tests pass in repeated runs; checked `init` and `status` with the
  real binary in a temp project
- version bump: 23.4.0 to 23.4.1 (PATCH - internal refactor)

### 2026-11-18 23:20 (v23.4.0, ship man pages; remove dead code)

- release archives for Linux and macOS now contain man pages for
  `slopctl` and every subcommand under `man/`; until now `build.rs`
  generated them in release builds only and no archive included them
- `build.rs` generates the pages in every profile, so coverage builds run
  every line of it, and reruns only when `build.rs`, `src/cli.rs` or
  `Cargo.toml` change; it reaches 100% coverage in repeated runs
- `release.yml` finds the pages with `find` because the build directory
  layout under `target/release/build` differs between toolchains; the
  bundling commands were tested locally against a release build
- README documents installing the man pages from a release archive
- deleted the unused `FileTracker::would_add_owners`,
  `clear_lang_for_category` and `clear_agent_for_category`
- deleted `get_all_skill_search_dirs_from_catalog` and
  `BillOfMaterials::from_config`, which only tests called; the
  `from_config` tests now exercise `from_template_config`
- moved `FileTracker::record_installation`, a single-owner shorthand only
  tests used, into `test_support` as the `RecordInstallation` trait
- version bump: 23.3.15 to 23.4.0 (MINOR - man pages ship in releases)

### 2026-11-18 23:11 (v23.3.15, LLM providers tested against a mock server)

- removed the thread-local chat test hook (`set_chat_test_hook`) from
  `llm.rs`; `merge` and `doctor --smart` tests now run a real Ollama
  round trip against `mockito`, using new `test_support` helpers
  `write_ollama_model_defaults` and `mock_ollama_reply`
- new tests cover the three streaming formats (Ollama JSON lines,
  OpenAI-compatible and Anthropic server-sent events) including request
  headers and bodies, skipped malformed lines, token usage, stop reasons,
  provider errors, the missing Anthropic key and refused connections, and
  check that debug output never contains the API key
- deleted `LlmClient::list_models` and its provider variants, which had
  no caller, together with the client's models endpoint and
  `model_defaults::get_models_endpoint_from_catalog`; the
  `models_endpoint` catalog field stays because `model-defaults.yml` is
  shared with slopctl-starter and shown by `models --list`
- `llm.rs` reaches 100% on functions, lines, regions and branches
- GitHub and LLM requests share one lazily built client in the new
  `http` module, which removes the untestable `Client::builder()` error
  path from `LlmClient::new`
- `chat_stream` takes `&mut dyn FnMut(&str)` instead of a generic
  closure; each closure type created its own copy of the streaming code
  with separately counted branches
- refused-connection tests use the closed port `127.0.0.1:1`: `mockito`
  pools its servers, so a dropped server keeps answering
- version bump: 23.3.14 to 23.3.15 (PATCH - internal refactor)

### 2026-11-18 23:05 (v23.3.14, injectable GitHub access)

- every GitHub request now goes through a `github::GitHub` value holding
  the API base URL, the raw-content base URL and the `sleep` used for
  retries and throttling; `TemplateManager`, `DownloadManager` and
  `TemplateEngine` own one, `fetch_catalog` and the remote catalog
  fetchers take one; `GitHub::default()` targets the public hosts
- removed the thread-local test hooks (`set_test_hooks`,
  `set_tarball_test_hook`) and the `#[cfg(test)]` fake HTTP statuses; the
  real request, retry and throttle code was never exercised in tests
- removed the unused Contents API code (`list_directory_contents`,
  `discover_skills`, `download_directory_*`, `GitHubContentEntry`,
  `GitHubUrl::contents_api_url`, `child`, `skill_name`), superseded by
  tarball downloads
- `download_manager.rs` no longer hard-codes `raw.githubusercontent.com`
- the retry loop no longer has an unreachable trailing return, and the
  throttle no longer panics on a poisoned mutex
- added `mockito` 1.7.2 as a dev-dependency; tests use
  `test_support::mock_github` or `offline_github`, and `test_support`
  gains a `manager` helper and the shared tarball builders
- new tests cover retries with `Retry-After`, its cap and default, giving
  up, HTTP and connection errors, throttling, raw and tarball downloads,
  the tarball cache and the remote catalog fetchers; the update tests now
  assert that no request reaches the mock server
- checked a real `templates --update` and `--verify` against GitHub with
  temporary cache and config directories
- version bump: 23.3.13 to 23.3.14 (PATCH - internal refactor)

### 2026-11-18 22:53 (v23.3.13, injected global config directory)

- removed the `#[cfg(test)]`/`#[cfg(not(test))]` switches in
  `agent_overlay.rs`; in tests they replaced the real global layer and
  overlay lookup, so that code was never compiled or measured in tests
- the global config directory is now resolved once in
  `TemplateManager::new` and stored as `TemplateManager.global_dir`; the
  catalog loaders, `configured_layers`, `EffectiveConfig::load`,
  `Config::load_global`/`save_global`, the source resolvers in `app.rs`,
  `handle_config` and the merge provider lookup take it as a parameter
- `None` means no global configuration; tests use `None` or a temp dir,
  so they no longer read the developer's real `~/.config/slopctl`
  (`test_handle_config_global_list` and the `app` source resolvers did)
- the merge provider tests drop their `XDG_CONFIG_HOME` workaround
- `TemplateEngine::update` takes preloaded catalogs; the self-loading
  `resolve_all_files` wrapper is gone
- deleted the unused `Config::load`, `Config::save` and
  `Config::get_config_path` shims
- new tests cover global overlays and global layers through the public
  loaders, and `TemplateManager::new` reading `XDG_CACHE_HOME` and
  `XDG_CONFIG_HOME`
- behavior is unchanged; checked on the binary with temporary XDG dirs
- version bump: 23.3.12 to 23.3.13 (PATCH - internal refactor)

### 2026-11-18 22:37 (v23.3.12, injectable confirmation prompts)

- replaced `confirm_action`, which read stdin and wrote stdout directly,
  with a `utils::Prompt` trait; `remove`, `remove_source` and
  `remove_purge` take `&mut dyn Prompt`
- production uses `LinePrompt` on stdin and stdout, created once in
  `app.rs`; reading only happens when a question is asked
- tests use `test_support::ScriptedPrompt`, which answers from a script,
  records every question and fails on an unexpected one; new tests cover
  yes and no answers for every remove mode and the write, flush and read
  error paths of `LinePrompt`
- deleted `prompt_file_modification`, `show_diff`, `show_simple_diff` and
  `FileActionResponse`: nothing called them; the library is not published
  (installed with `cargo install --path .`), so the removed re-exports
  break no users
- console output and behavior are unchanged
- version bump: 23.3.11 to 23.3.12 (PATCH - internal refactor)

### 2026-11-18 22:30 (v23.3.11, testable command line)

- moved argument parsing, command dispatch and error reporting from
  `main.rs` into the library module `src/app.rs`; `main()` now only calls
  `slopctl::app::run_from_args(std::env::args_os())`
- `run_from_args` parses with `Cli::try_parse_from` and returns an exit
  code instead of calling `std::process::exit`; it delegates to
  `run_with_manager`, which takes the `TemplateManager` factory as an
  argument, so tests can inject a temp cache or a failing factory
- usage errors still print their hints and now return a `Reported`
  marker, so `report` does not print them twice; console output and exit
  codes are unchanged (1 for failures, clap codes for argument errors)
- `completions` writes to an injected writer
- added `tests/cli.rs`, the single approved top-level test file: it runs
  the compiled binary, because `main()` only executes there
- the former binary tests now run as library tests in `src/app/tests.rs`
- rationale: phase 2 of the coverage work; the command line was the
  largest untestable block
- version bump: 23.3.10 to 23.3.11 (PATCH - internal refactor)

### 2026-11-18 22:25 (v23.3.10, tests move out of the source files)

- moved every inline `#[cfg(test)] mod tests` block into its own file,
  `src/<module>/tests.rs`, declared as `#[cfg(test)] mod tests;`; the
  crate roots use `#[path = "lib/tests.rs"]` and `#[path = "main/tests.rs"]`
  because both would otherwise resolve to `src/tests.rs`
- moved `integration_tests.rs` to `src/template_manager/tests/integration.rs`
- moved the shared helpers `ENV_LOCK`, `CWD_LOCK` and `cwd_test_guard` into
  `src/test_support.rs`, and the test-only `validate_no_duplicate_targets`
  into `src/template_engine/tests.rs`
- the tests were copied verbatim and reindented with `cargo fmt`, which
  never alters string literals; test counts are unchanged (530, 11, 1)
- decision: slopctl targets strict 100% production-code coverage on
  functions, lines, regions and branches, with no coverage suppressions;
  hard-to-test code gets refactored and tested with mocks, stubs, spies
  and a local mock HTTP server
- AGENTS.md documents the test layout, the coverage target and the
  coverage command, which excludes test files by filename only; baseline
  is 67.7% regions, 75.5% functions, 70.4% lines, 63.9% branches
- remaining `#[cfg(test)]` switches in `agent_overlay.rs` and `github.rs`
  hide real code paths from coverage; replacing them is phase 2
- ROADMAP.md gains an item to consider a coverage gate in CI
- version bump: 23.3.9 to 23.3.10 (PATCH - test layout only)

### 2026-11-18 21:48 (v23.3.9, dry runs write nothing)

- fixed SPEC-48: the legacy global tracker migration ran before every
  dry-run branch and from `status` and `doctor`, saving
  `.slopctl/tracker.yml` and rewriting the global `installed_files.json`;
  `merge -n` always saved the tracker
- `try_migrate_tracker` and `migrate_from_global` take an `apply` flag;
  only commands that write files apply the migration, the rest print how
  many legacy entries are pending
- `merge -n` no longer saves the tracker
- new regression test runs every dry run and read-only command against a
  workspace with pending legacy entries and compares the workspace and
  the global file byte for byte; AGENTS.md asks to extend it for new
  dry-run paths
- version bump: 23.3.8 to 23.3.9 (PATCH - bug fix)

### 2026-11-18 21:35 (v23.3.8, never delete files outside the workspace)

- fixed the data-loss part of SPEC-25: skills installed to
  `$userprofile` are tracked by every workspace that installed them, and
  `remove --lang`, `--all`, `--source` and `--purge` deleted them, which
  broke every other project and the user setup using the same skill
- new `FileTracker::is_outside_workspace` recognizes such files by their
  absolute tracker key; the `remove` gate keeps them in every mode, also
  with `--force`, and lists them for the user to delete by hand
- `update` stale-skill pruning skips files outside the workspace too
- decision: workspace commands never delete outside the
  workspace instead of tracking which projects still use a global file,
  which would need a global record that does not exist
- still open: `$userprofile` language skills land in a directory that
  depends on the command `--agent` flag; tracked as P1 under SPEC-25
- version bump: 23.3.7 to 23.3.8 (PATCH - bug fix)

### 2026-11-18 21:21 (v23.3.7, narrowed update keeps other agents skills)

- fixed SPEC-22: `update --agent X` (also with `--skill`) compared stale
  skill files only against X's own targets, so it deleted every other
  agent's copy of a same-named skill, e.g. vibe, goose and cline
  `init-session` on `update --agent codex`
- `collect_stale_skill_files` now treats a tracked skill file as stale
  only when the complete workspace resolution (`desired_targets`, no
  narrowing) no longer produces it
- a run narrowed by `--agent` or `--lang` additionally prunes only inside
  the skill directories it writes to; the next bare `update` handles the
  rest
- rationale: scope flags narrow what update writes, never what it
  compares against
- version bump: 23.3.6 to 23.3.7 (PATCH - bug fix)

### 2026-11-18 21:15 (v23.3.6, no implicit registration of user files)

- fixed SPEC-11: in a workspace without a tracker, every command
  (including `status`, `doctor` and dry runs) recorded all files in
  skill and prompt directories, AGENTS.md and file markers as pristine
  installs with no owners, so `update` overwrote them and `remove`
  deleted them
- deleted `adopt_untracked_files_from_catalog`; `try_migrate_tracker`
  now only converts the legacy global tracker and no longer needs the
  catalog, so read-only commands stop creating `.slopctl/tracker.yml`
- `init` records an untracked file only when it is byte-identical to its
  template; a differing one stays a preflight error, now pointing to
  `merge`
- tracker load drops entries an earlier version registered (template
  version 0, no owners, no origin), so those files are the user's again
- decision: no explicit registration command and no `origin: user`; a
  registered user file would behave exactly like an untracked one, which
  every command already respects since SPEC-39
- fixed SPEC-18: the word adopt is gone from code and tests; the
  remaining comment and two test names now say placement
- version bump: 23.3.5 to 23.3.6 (PATCH - bug fix)

### 2026-11-18 21:07 (v23.3.5, remove keeps user files)

- fixed SPEC-39: `remove --agent`, `--all`, `--purge` and the last
  cross-client sweep deleted files the user wrote (untracked skills,
  a hand-written file at a catalog target) and edited copies of
  installed files
- every remove mode now passes its candidates through one gate,
  `split_user_owned`: untracked files are never deleted, not even with
  `--force`; modified and merged files only with `--force`
- kept files are listed with the reason in the dry run, the
  confirmation list and the summary
- `--force` on remove now also means delete my edited copies outside
  `--purge`; help text and README updated
- removed the `--lang` special case for untracked catalog-shipped skill
  files; the gate covers it
- `remove` now drops a tracker entry only after the file was deleted
  (part of SPEC-14)
- rationale: collection code gathers broadly by location, so a single
  last gate is the only place that can reliably protect user files
- version bump: 23.3.4 to 23.3.5 (PATCH - bug fix)

### 2026-11-18 20:59 (v23.3.4, keep merged files on update and init)

- fixed SPEC-10: `merge` recorded the merged SHA, so the file looked
  unmodified and the next `update` or `init` replaced the merge with the
  plain template without warning
- the tracker now stores an optional `template_sha` next to
  `original_sha`, written by `merge` only when the two differ; plain
  copies clear it, so existing trackers load and save unchanged
- new `FileStatus::Merged`: `init` and `update` keep a merged file while
  its template is unchanged, skip it with a merge hint when the template
  changed, and replace it only with `--force`; partial update needs
  `--force` to select one; `doctor` reports it as ok
- `merge` no longer sends an unedited merge of the current template back
  to the LLM on every run
- `init` tracker refreshes keep the installed SHA instead of writing the
  source SHA over it
- rationale: the tracker could not tell what slopctl wrote from what the
  template contained, which is the root cause behind the overwrite
- version bump: 23.3.3 to 23.3.4 (PATCH - bug fix, tracker format is
  backward compatible)

### 2026-11-18 20:49 (v23.3.3, behavioral spec and review)

- added `docs/SPEC.md`, a full behavioral spec of every command,
  the catalog and config model, the tracker, AGENTS.md assembly and
  skill placement, with file references into the code
- the review behind it found 50 issues, recorded as `SPEC-NN` boxes with
  severity and a proposed fix plus a register and a suggested fix order;
  five are P0 data-loss paths, including merged files overwritten by the
  next update and `update --agent` deleting other agents' same-named
  skills (reproduced with a dry run)
- the spec proposes a target model: installed means tracker-owned only,
  skill placement as reconciliation against a desired state, two hashes
  per tracked file, explicit registration, and no deletion outside the
  workspace
- AGENTS.md now points to the spec as the behavioral reference and
  retires the word adopt in favor of registration and placement
- rationale: skill adoption had no single definition and behavior was
  spread over README, AGENTS.md rules and the code; no code changes yet,
  fixes are picked from the register
- version bump: 23.3.2 to 23.3.3 (PATCH - documentation only)

### 2026-10-31 18:28 (v23.3.2, fix flaky env var tests)

- `config.rs` tests now use the crate-wide `crate::ENV_LOCK` instead of a
  module-local lock, so they serialize with the `merge.rs` tests that also
  set `XDG_CONFIG_HOME`
- `test_get_global_dir_is_parent_of_global_path` now takes the lock; it read
  `XDG_CONFIG_HOME` twice unguarded and failed on ubuntu CI when another test
  set the variable between the two reads
- AGENTS.md testing section now requires every env var test, including
  read-only ones, to hold `crate::ENV_LOCK`
- rationale: the develop build after the history rewrite failed on this race
  although the same tree had passed minutes earlier
- version bump: 23.3.1 to 23.3.2 (PATCH - test-only fix)

### 2026-10-31 16:40 (v23.3.1, rename the default catalog to slopctl-starter)

- renamed the GitHub repository `heikopanjas/slopctl-templates` to
  `heikopanjas/slopctl-starter`; the default template, agent and model
  sources, the V1 migration hint, README and AGENTS.md now use the new name
- the catalog declares `id: slopctl-starter`, so files installed from it
  record that origin instead of the generic `baseline`
- older slopctl releases keep working: they hardcode the old URL and rely
  on GitHub's rename redirects, verified for the web, raw file, contents
  and tarball endpoints; they also ignore the new `id` key
- never create a new repository named `slopctl-templates` under this
  account; it would break those redirects for every older client
- rationale: the catalog is a sample and starter kit for users' own
  templates, and the repository name and id now say so
- version bump: 23.3.0 to 23.3.1 (PATCH - default source location only)

### 2026-10-31 16:15 (v23.3.0, correct ci trigger description)

- AGENTS.md now states that build.yml runs on develop and feature/**
  branches (push and pull request) across Linux, macOS and Windows
- rationale: the old wording said develop only, which suggested feature
  branches get no CI; the template layer branch was verified on all three
  platforms by its own push

### 2026-10-31 14:55 (v23.3.0, git baseline with ref and path)

- added `templates.ref` and `templates.path` so the baseline can be a git
  repository whose catalog lives in a subdirectory, e.g.
  `git@github.com:heikopanjas/slopctl-templates.git` with path `templates`
- both keys are read from the same config scope as `templates.uri`;
  `--from` and `templates.fallbackUri` keep using a plain uri
- verified end to end against the real repository over SSH, with a private
  layer adding a skill to the `swift` language
- rationale: layers already accepted `ref` and `path`, but the baseline
  could not point into a repository subdirectory, so a git baseline failed
  with a missing `templates.yml`

### 2026-10-31 (v23.3.0, add layered template systems)

- added template layers: an ordered list of additional template systems
  under `templates.layers` (global, then workspace), each a full catalog
  from a local folder, a public GitHub tree URL, or a git URL for public or
  private repos on any host; merged item by item onto the baseline with
  the later system winning
- template systems declare an `id` in `templates.yml`; installed files
  record their `origin` in the tracker, so `update` reports origin switches,
  `doctor` names orphans from systems not configured on this machine, and
  the new `remove --source <id>` removes everything a system installed
- skills in top-level, language and shared lists are settled globally by
  name across systems so one install slot never has two sources;
  `$instructions` fragments are keyed by their relative source path because
  they all share one target
- git sources are cloned with the user's `git`; private repos authenticate
  through the user's SSH keys or credential helpers and slopctl handles no
  credentials, keeping the unauthenticated-HTTP rule intact
- every fetch writes a `.slopctl-source.yml` manifest (source, commit, skill
  names per URL skill); URL skills are now cached for local and git
  catalogs too, so `update` works offline for them
- `templates --list` shows the systems, per-skill origin and overrides;
  `templates --verify` checks each layer and git freshness via `ls-remote`
- rationale: users need to add private or personal content (e.g. a private
  SwiftUI review skill) on top of an established catalog without forking
  it; ids give provenance across machines because the tracker is committed
- version bump: 23.2.2 to 23.3.0 (MINOR - new backward-compatible feature;
  `id` and `origin` are optional and no layers means today's behavior)

### 2026-10-31 (v23.2.2, harden catalog clash handling before template layers)

- skill names now map to one source across top-level, language and shared
  lists; conflicts fail the strict loader and `templates --verify`, agent
  skill variants are only warned about
- include resolution no longer treats a diamond (a group or language reached
  through two includes) as circular or as a duplicate target; identical
  entries are deduped, and the engine merges identical resolved entries so a
  skill listed in a language and in top-level `skills` installs once
- catalog fetches stage and swap the cache directory, so files deleted from
  a local source no longer linger in the cache; agent and model defaults are
  carried over
- an unreadable tracker is backed up to `tracker.yml.bak` on the next save
  instead of being silently overwritten
- `remove --lang` keeps files the user added to a skill directory
- `doctor` reports orphaned files that the catalog no longer provides
- fixed the `LanguageConfig` doc that claimed included-language skills are
  not propagated
- checked and dropped: `update --agent` pruning other agents' skill copies
  does not happen (skill distribution always covers every installed agent);
  a regression test guards it
- rationale: these were latent single-catalog bugs that additional template
  systems would make likely; fixing them first keeps the layer feature small
- version bump: 23.2.1 to 23.2.2 (PATCH - bug fixes, no new features)

### 2026-10-09 (v23.2.1, announce website slopctl.me)

- README now links the new website https://slopctl.me at the top and in a
  new Links section; the config locations doc points back to it
- added `homepage` and `repository` to `Cargo.toml` so the crate metadata
  and `cargo` output reference the site
- rationale: the project website is live and should be discoverable from
  the repo, docs, and package metadata
- version bump: 23.2.0 to 23.2.1 (PATCH - documentation and metadata only)

### 2026-10-09 (v23.2.0, add user-defined agent overlays and catalog cross-check)

- added `src/agent_overlay.rs`: users define extra agents in
  `agents/<name>/agent.yml` under the global config dir or the workspace
  `.slopctl/agents/`; `load_effective_catalogs` merges them into the shipped
  `templates.yml` and `agent-defaults.yml` for init, update, merge, remove,
  status, list, verify and `agents --list`
- overlays are add-only, confined to their own directory (no absolute paths,
  `..`, or URLs) and workspace overlays are limited to `$workspace` targets
- an agent known to only one of the two shipped catalogs now fails `init`,
  `update` and `merge` with an `agents --update` hint and is reported by
  `templates --verify`; `remove` only warns so tracker cleanup still works
- removed the unreachable embedded fallback label in `agents --list`; fixed
  the README `agents.uri` example and stale agent lists; added README
  section "Adding a Custom Agent"
- rationale: adding an agent previously meant forking and fully replacing both
  catalogs, and an agent missing from `agent-defaults.yml` failed silently
- version bump: 23.1.2 to 23.2.0 (MINOR - new backward-compatible feature)

### 2026-08-29 15:29 (v23.1.2, add shell language for bash/zsh conventions)

- added a `shell` language to the catalog in the sibling `slopctl-templates`
  repo: `templates/templates.yml` gained a `shell:` entry between `rust` and
  `swift`, with a new `shell-skills-hint.md` fragment and two new skills,
  `skills/shell-coding-conventions` and `skills/shell-build-commands`
- `shell` ships no `.editorconfig`, unlike `c`/`rust`/`swift`; those three
  templates differ byte-for-byte, and `preflight_installation`
  (`src/template_engine.rs:1324-1352`) hard-fails when a new language owner
  claims a shared target whose source content differs from what is tracked.
  shell is the language most likely to be installed alongside another, so
  giving it its own `.editorconfig` would make that collision the common
  case rather than the rare one; `shfmt` settings are documented as flags
  in the build-commands skill instead. Verified end-to-end: `init --lang
  rust` followed by `init --lang shell` in the same workspace no longer
  hits the preflight conflict, and `remove --lang shell` leaves rust's
  files (including `.editorconfig`) untouched
- the conventions themselves are derived from ~11,900 lines across 77
  `fx-*.sh` scripts in `~/_repos/FX/` (a separate project, Python files
  there excluded): strict mode (`set -euo pipefail`), the two-tier
  help/argument-parsing shape, a three-value exit-code scheme (0/1/2), the
  no-color `✓`/`✗`/`→` message vocabulary, `snake_case` variables, and a
  `mktemp` + `trap ... EXIT` cleanup idiom, standardized to 2-space indent
  and lowercase `error:` prefixes where the corpus itself was split
- rationale: unlike that corpus, which is bash-only (`shopt`,
  `BASH_REMATCH`, 0-based array indices, `${BASH_SOURCE[0]}`, unquoted
  word-splitting), the new skill targets scripts portable to both bash and
  zsh, and documents each bash-only idiom next to its portable replacement
  rather than silently adopting or ignoring the incompatibility
- updated this repo's `README.md` (supported-languages list, sample
  `status` output, `--lang` example lists on `init` and `remove`) to
  reflect `shell`; also fixed a stale Swift bullet that omitted the
  `swift-testing-pro` skill already installed by `templates.yml:179`
- no Rust source changed: `--lang` is a free-form `String` in `src/cli.rs`
  with no `value_parser`, validated at runtime against `templates.yml`
  keys, so adding a language is pure catalog data plus docs
- version bump: 23.1.1 to 23.1.2 (PATCH - documentation update only; the
  new language definition lives in the separate slopctl-templates repo,
  not in this repo's Rust source)

### 2026-08-29 15:09 (v23.1.1, document pi/kiro/goose/cline agent support)

- added four agents to the catalog in the sibling `slopctl-templates` repo:
  `defaults/agent-defaults.yml` gained `pi`, `kiro`, `goose`, `cline` entries,
  and `templates/templates.yml` gained matching `agents:` keys; `pi`/`kiro`
  get a native `init-session` prompt file (new `templates/pi/prompts/` and
  `templates/kiro/prompts/`), `goose`/`cline` reuse the existing
  `skills/init-session` skill, mirroring the codex/vibe/opencode pattern
- `kiro` and `cline` are marked `reads_cross_client_skills: false` since
  neither documents reading `.agents/skills/`, matching claude's native-only
  skill-duplication path
- updated this repo's `README.md` (supported-agents list, sample `status`
  output, skill-directory reference table, cross-client/native-only agent
  bullets) to reflect the four new agents; no Rust source changed, since
  `--agent` and the catalog loader are already fully data-driven
- rationale: `docs/coding-agent-config-locations-v3.md` documents 17+ coding
  agents against a 6-agent catalog; pi, kiro, goose, and cline are the
  subset that map onto the existing schema (home dir, project marker dir,
  `skills/*/SKILL.md` convention) without special-casing
- verified end-to-end with a local `agents --update`/`templates --update`
  from the working copy, `agents --verify`/`templates --verify`, dry-run
  `init` for all four agents, and a real `init --agent kiro` /
  `remove --agent kiro --force` cycle in a scratch workspace
- version bump: 23.1.0 to 23.1.1 (PATCH - documentation update only; the
  new agent definitions live in the separate slopctl-templates repo, not
  in this repo's Rust source)

### 2026-08-29 (v23.1.0, fix update silently skipping missing agent files)

- `slopctl update`/`update --agent <name>` no longer silently drops a missing
  agent-category file (e.g. `CLAUDE.md`) that is untracked because an older
  init/remove cycle deleted it from both disk and `tracker.yml`. The gate in
  `update_full` (`src/template_manager/partial_update.rs`) asked a per-file
  question (`tracker.get_metadata(target).is_some()`) where the real question
  is per-agent: it now also creates the file when the owning agent has at
  least one other tracker entry, via the new `may_create_missing` helper and
  a hoisted `installed_agents` set from `FileTracker::get_installed_agents()`
- refusals are now reported instead of dropped silently: a new
  `agent_skipped: BTreeMap<String, usize>` accumulator feeds a new
  `report_agent_skipped` helper (mirroring `report_skipped`/
  `report_changelog_skipped`), wired into the up-to-date branch, the dry-run
  preview, and the post-refresh branch; the "file(s) checked" count includes
  the refused files
- `update_full` now hard-errors when an explicit `--agent <name>` owns
  nothing in the tracker ("Agent 'X' is not installed in this workspace. Use
  'slopctl init --agent X' to install it.") instead of quietly resolving
  scope and doing nothing for that agent. `effective_agent_scope` itself is
  unchanged (its other callers, `update_partial` and `merge`, keep today's
  behavior); the check is a short-circuit added at the top of `update_full`
- rationale: an explicit `--agent` deliberately still does NOT authorize
  creation on its own (only tracker ownership does) - that would turn
  `update --agent <name>` into a de-facto `init` for a never-installed
  agent, bypassing init's no-op guard and untracked-collision preflight, and
  would contradict the verb separation already documented for `init` vs
  `update`. `update --file`/`--skill` selectors remain intentionally
  ungated - they are explicit per-file intent and already hard-error on an
  unmatched selector rather than failing silently
- added seven integration tests in `integration_tests.rs` covering: recreate
  via bare `update` and via explicit `--agent`, discrimination against a
  marker-only sibling agent, a newly catalogued file for an already-installed
  agent, revocation after `remove --agent`, dry-run writing nothing, and the
  new hard-error path; plus a `forget_tracker_entry` helper reproducing the
  exact untracked-and-missing precondition
- updated the `AGENTS.md` "File Tracker Ownership" bullet and the README
  `update` section to describe the per-agent check, the report, and the new
  error, replacing the now-inaccurate "never creates agent-category files
  for agents that were not slopctl-installed" wording
- verified end-to-end in this workspace: `slopctl update --agent claude`
  previously reported success without creating `CLAUDE.md`; it now creates
  it, and `tracker.yml` records `CLAUDE.md` with `agent: [claude]`,
  `ref_count: 1`, `category: agent`
- version bump: 23.0.0 to 23.1.0 (MINOR - beyond the fix, this adds a new
  hard-error path and new stdout reporting to an existing command, not just
  a corrected internal behavior)

### 2026-08-29 (v23.0.0, point default catalog sources at develop)

- repointed `DEFAULT_SOURCE_URL`, `DEFAULT_AGENTS_SOURCE_URL`, and
  `DEFAULT_MODELS_SOURCE_URL` (and every doc reference to them) from
  `slopctl-templates/tree/main/...` to `slopctl-templates/tree/develop/...`
- rationale: `slopctl-templates` now follows this repo's own branch convention —
  `develop` is where active work lands and is merged into `main` via PR (the user
  pushed the templates-catalog commits to `develop` and merged that into `main`
  through PR #1, mirroring how this repo's own `develop`/`main` split works)
- no version bump: a source-URL correction within the same unreleased 23.0.0 line
  of work, not new behavior

### 2026-08-29 (v23.0.0, extract template catalog to slopctl-templates, relocate cache)

- moved the entire `templates/` directory out of this repo into the separate
  [`slopctl-templates`](https://github.com/heikopanjas/slopctl-templates) repository, as
  `templates/` at its root, so the binary's release cycle and the template catalog's can
  version independently. Default catalog URL:
  `https://github.com/heikopanjas/slopctl-templates/tree/main/templates`. That directory was
  briefly named `v5/` before being renamed: `templates.yml`'s own `version:` field and header
  comments already track the format's history, so the directory name doesn't need to repeat it
- `agent-defaults.yml` and `model-defaults.yml` also moved out of this repo, into
  `slopctl-templates`'s `defaults/` directory — a sibling of `templates/`, not nested inside it,
  since they describe agent/provider conventions rather than the template format. reversed an
  intermediate design (briefly landed as `resources/` in this repo, never pushed) after
  establishing they don't need to stay: default source URLs become
  `https://github.com/heikopanjas/slopctl-templates/tree/main/defaults`
- the agent/model bootstrap fallback chains (`main.rs`, `bootstrap_agent_defaults_if_missing`
  and `bootstrap_model_defaults_if_missing`) dropped their third candidate, which used to try
  "the template source just used" — now that the defaults live in a different subpath of the
  same repo as the catalog, that candidate would silently succeed by coincidence rather than by
  design, which is worse than removing it; the now-unused `template_source` parameter was
  removed from both function signatures
- **removed the compile-time embedded fallback entirely** for both catalogs — no more
  `include_str!`, no more `.expect("embedded ... catalog must be valid")` panic path. Both
  `load_agent_catalog_from_dir`/`load_model_catalog_from_dir` now error cleanly when the cache
  file is missing, pointing at `slopctl templates --update`. Consolidated with the
  now-identical `load_cached_*_catalog_from_dir` variants (single caller each), rather than
  keeping two functions with the same behavior
- deleted the entire leaked-`'static`-registry layer built on top of the embed
  (`DEFAULT_AGENT_DEFAULTS`/`DEFAULT_MODEL_DEFAULTS` `OnceLock`s, `default_agent_defaults()`,
  `default_model_defaults()`, `leak_agent_defaults()`, `leak_model_defaults()`, and nine public
  `agent_defaults` fns: `get_defaults`, `known_agents`, `get_skill_dir`,
  `reads_cross_client_skills`, `get_effective_userprofile_skill_dir`,
  `get_workspace_marker_dirs`, `detect_installed_agent`, `detect_all_installed_agents`,
  `get_all_skill_search_dirs`, `get_workspace_skill_search_dirs`) — verified by grep that every
  one had zero production callers outside their own module; the catalog-taking `*_from_catalog`
  siblings already carried all real usage. Also dropped `file_tracker.rs`'s
  `adopt_untracked_files()` wrapper (the one caller of the unconditional embedded-catalog path),
  itself unreachable outside a test that already had a `_from_catalog` counterpart
- **`llm.rs` is now catalog-authoritative for provider config**: deleted the four hardcoded
  `match self { ... }` fallback blocks in `api_key_env_var`/`default_model`/`endpoint`/
  `models_endpoint` — they were exact duplicates of `model-defaults.yml`, field for field, and
  both copies had already drifted stale (`claude-sonnet-4-6` predates the Claude 5 family).
  `Provider::detect_from_env` and `LlmClient::new` now take an explicit `&ModelCatalog`, loaded
  once by the caller (`merge.rs`, `smart.rs`) from `self.config_dir` — not from a hardcoded
  global-cache path inside `llm.rs`, which would have made `LlmClient`'s own tests depend on
  whatever happened to be cached on the machine running them (and fail outright in CI, which has
  no cache at all). `LlmClient` gained owned `endpoint`/`models_endpoint` String fields resolved
  once at construction. `merge.rs`'s "Using provider: X (model)" status line moved from a
  separate prediction before construction to printing the client's actual resolved values after
  — one fewer place that could disagree with what's really being used
- refreshed the stale provider defaults in `model-defaults.yml`: `openai` → `gpt-5.6-terra`
  (`gpt-4.1` no longer appears in OpenAI's current model catalog), `anthropic` →
  `claude-sonnet-5`. Left `mistral` (`mistral-large-latest` is a maintained, still-current
  auto-updating alias) and `ollama` (`llama3.2` still pulls, no confidently-better default)
  unchanged rather than guess
- relocated the global template cache from a platform-specific data dir
  (`~/Library/Application Support/slopctl/templates` on macOS, `~/.local/share/…` on Linux,
  `%LOCALAPPDATA%\…` on Windows) to `${XDG_CACHE_HOME:-$HOME/.cache}/slopctl/templates` on
  every platform, matching how `Config::get_global_path` already resolves config paths. added
  `utils::global_cache_dir()` as the single implementation, replacing three independent
  `dirs::data_local_dir()` call sites in `template_manager/mod.rs`, `agent_defaults.rs`, and
  `model_defaults.rs`. no migration: existing caches at the old location are orphaned, and
  `slopctl templates --update` regenerates the cache at the new path — the cache was always
  fully regenerable, so nothing is lost, but every existing user needs to re-run it once
- CI: removed the `templates` job (and its `needs:`) from both `build.yml` and `release.yml` —
  it used to `zip -r slopctl-templates.zip templates/` and gate every downstream job. slopctl's
  release artifacts are now binary + LICENSE only; `slopctl-templates` publishes its own
  `slopctl-templates.zip` snapshot via its own `release.yml` on every push to `main`
- rationale for a MAJOR bump: three independent breaking changes at once — the default source
  moves (breaks anyone with `templates.uri` pinned at the old in-repo path), the cache
  relocates (every user must re-run `slopctl templates --update`), and the
  `slopctl-templates.zip` release asset leaves this repo's releases
- version bump: 22.7.0 to 23.0.0 (MAJOR — removal/relocation of user-facing infrastructure,
  requires user action)

### 2026-08-29 (v22.7.0, drop .gitignore/.gitattributes from the template catalog)

- removed `.gitignore` and `.gitattributes` from `templates/v5/templates.yml`: `shared.cmake.files`, `languages.rust.files`, and `languages.swift.files` no longer map anything to `.gitignore` (dropping it from `c`/`c++`/`swiftui` too, via `includes`); `integration.git.files` no longer maps `git-attributes-common.txt` to `.gitattributes`
- rationale: project scaffolders (`cargo new`, `npm init`, `swift package init`, etc.) commonly generate their own `.gitignore` before `slopctl init` ever runs; `preflight_installation` then refuses with "target '...' already exists but is not tracked" (`template_engine.rs:1358`), the same friction hit earlier today restoring the agent instruction stubs over pre-existing `.cursorrules`/`copilot-instructions.md`. slopctl no longer needs to own these files at all
- deleted the six now-unreferenced source files: `cmake-git-ignore.txt`, `rust-git-ignore.txt`, `swift-git-ignore.txt`, `git-attributes-common.txt`, plus `c-git-ignore.txt`/`c++-git-ignore.txt`, which were already orphaned (unreferenced in `templates.yml` since the `cmake` shared group superseded them, pre-dating this change)
- no Rust changes: confirmed via full-repo grep that every `.gitignore`/`.gitattributes` reference in `src/` is inside `#[cfg(test)]` fixtures using synthetic names, never production code. `verify.rs`'s per-language duplicate-target exemption stays needed and unaffected — it still covers `.editorconfig` (c, c++, rust, swift) and `.clang-format` (c, c++)
- updated the "shared ownership" example in `AGENTS.md` and the config-file lists/examples in `README.md` to stop citing `.gitignore`/`.gitattributes`, since neither remains a live example in the shipped catalog; swapped two README `--file`/integration examples that would otherwise reference a filename slopctl no longer manages. left the two illustrative *user-authored* catalog examples (README's "Example V5 structure" and "Example custom language: Elixir") alone — they demonstrate the general mechanism, not the shipped catalog, and the mechanism is unaffected
- this repo's own `.gitignore`/`.gitattributes` stay on disk unchanged (both were byte-identical to their templates); untracked their `.slopctl/tracker.yml` entries by hand, since there is no `slopctl untrack` command and `remove` would have deleted the files, which was not the intent
- version bump: 22.6.0 to 22.7.0 (MINOR - removes template outputs from every future `init`/`update`, changing what gets installed; no breaking Rust API change)

### 2026-08-29 (v22.6.0, refresh agent-capabilities doc, restore three instruction stubs)

- refreshed `docs/coding-agent-config-locations-v3.md` from the upstream `heikopanjas/agent-capabilities` reference (last verified here 2026-05-14, now 2026-08-27); grew from 6 to 17 documented agents. slopctl's own `### slopctl agent defaults` section is our addition, not upstream content, so it was re-appended rather than overwritten. kept the `-v3.md` filename: only historical UPDATES.md entries reference it, no code does, and renaming would strand those references
- the refresh reversed a load-bearing fact: Claude Code does **not** natively read `AGENTS.md` (the documented mechanism is an `@AGENTS.md` import inside `CLAUDE.md`). this invalidates the removal rationale from `ff1ffbf` (v18.3.0), which read "all agents read AGENTS.md natively" and deleted the per-agent `CLAUDE.md`/`copilot-instructions.md`/`cursorrules` stubs on that basis — for Claude Code the stub was never a convenience, it was necessary, and v18.3.0 was wrong to remove it
- restored all three stubs from **one shared template source**, `templates/v5/agent-instructions-stub.md` — the same slim pointer + `/init-session` guard that was byte-identical across all three before removal, so this answers v18.3.0's other stated reason ("stubs were identical boilerplate") directly instead of ignoring it. wired via `agents.<name>.instructions` in `templates.yml`: `claude` → `$workspace/CLAUDE.md`, `copilot` → `$workspace/.github/copilot-instructions.md`, `cursor` → `$workspace/.cursorrules`. no Rust changes: `AgentConfig.instructions` (`src/bom.rs`) stayed fully wired through `resolve_all_files`, `BillOfMaterials::from_config`, and `verify`, just unused in the v5 catalog until now
- verified sharing one source across multiple targets is safe before relying on it: `verify.rs`'s duplicate-target check keys on the resolved target, not the source; `file_tracker.rs` never records a source path; `bom.rs` builds agent → target maps, so `remove --agent <name>` stays isolated per agent. `skills/init-session` already shares a source between `codex` and `vibe`, so this is a second instance of an existing, working pattern, not a new one
- `.cursorrules` is chosen deliberately as an exact restore of what was removed, even though upstream now marks it deprecated-but-still-read; Cursor's current `.cursor/rules/*.mdc` mechanism requires per-rule YAML frontmatter and does not accept a plain shared stub, so it is not a drop-in replacement
- corrected stale references to the removed stubs in `templates/v5/templates.yml` comments, `templates/v5/core-principles.md`, `AGENTS.md`, and `README.md`
- `templates/v5/agent-defaults.yml`: flipped `vibe.reads_cross_client_skills` `false` → `true` — upstream now documents `.agents/skills/*/SKILL.md` under Vibe's project scope, and lists Vibe among the cross-client scanners. moves Vibe's language/top-level skill installs to `.agents/skills/`; Vibe's own `agents.vibe.skills` entry (`init-session`) is unaffected, since agent-specific skills always route through the agent's own `skill_dir` regardless of this flag. updated the three doc comments in `src/agent_defaults.rs` (`CROSS_CLIENT_SKILL_DIR`, the `reads_cross_client_skills` field, and the `reads_cross_client_skills()` function) and the README skill-directory table that named Vibe as native-only
- also attempted, then reverted, repointing `codex.skill_dir`/`userprofile_skill_dir` at `.agents/skills` to match the same upstream change for Codex: `remove.rs`'s per-agent skill-dir filesystem scan (the block that catches untracked skills) has no ownership check at all — it lists every subdirectory under `skill_dir` and queues it for deletion. pointing `skill_dir` at the shared `.agents/skills` tree would make `slopctl remove --agent codex` sweep skills belonging to every other cross-client agent. codex's `skill_dir` stays `.codex/skills`, unchanged; only its agent-specific `init-session` skill still installs there, which was already true before this entry and is not itself a bug
- caveat: existing workspaces will not pick up the new stubs from a plain `slopctl update` — agent-category files are only created by `update` when already tracked; users on claude, copilot, or cursor need to re-run `slopctl init --agent <name>` once. installs will also fail loudly where `.cursorrules` or `.github/copilot-instructions.md` already exist untracked, same as the existing `AGENTS.md`-already-exists guard
- version bump: 22.5.8 to 22.6.0 (MINOR - new template files and a skill-routing behavior change for Vibe; no breaking change)

### 2026-08-14 (v22.5.8, protect changelog-marker files like AGENTS.md)

- fixed a silent data-loss bug: after `merge` re-records a changelog-marker file's (e.g. `UPDATES.md`) tracker SHA, the file read as `FileStatus::Unmodified` while still diverging from the template source, so `init --agent <other>` and plain `slopctl update` fell through to an unconditional overwrite and wiped the log with no flag involved. the `SkipModified` guard never fired because the file was never classified as `Modified`
- changelog-marker files are now blocked in `init` and `update` (full or `--file`) under any flag, the same way `AGENTS.md` is blocked; `update --file UPDATES.md` is now a hard error pointing to `merge`. `merge` remains the only command that refreshes the template half above the marker; `remove --purge --force` keeps its documented ability to delete the file, matching `AGENTS.md`
- added `template_engine::is_changelog_protected`, a new `PlannedFileActionKind::SkipChangelog`, and a matching guard in `partial_update.rs`'s full-refresh classifier; all key on the marker itself via `file_contains_changelog_marker`, never on `FileStatus`, which is what created the original gap
- dropped the `FileStatus::Modified` conjunct from `remove.rs`'s `split_changelog_preserved`, closing the same post-merge hole in `remove --all`/`remove --purge` (no force)
- fixed a second bug found while testing the above: `file_contains_changelog_marker` matched the marker as a raw substring anywhere in a file, so the `recent-updates` skill's own documentation (which shows the marker as literal example text) was mistaken for a real changelog file and silently failed to install for any newly added agent. tightened the check to require the marker on its own trimmed line
- rationale: README.md already promised "init, update, and merge never overwrite" the log; the code did not match that promise. this closes the gap without requiring an LLM call for the common case (an unmerged template half plus a preserved log), at the cost of the template half also needing `merge` to refresh, same tradeoff already accepted for AGENTS.md
- added integration coverage for the post-merge regression (init, update full with/without --force, remove --all) and unit coverage for the inline-mention false positive
- version bump: 22.5.7 to 22.5.8 (PATCH - data-loss bug fix, no API change)

### 2026-08-14 (v22.5.7, drop rustfmt required_version pin)

- removed `required_version` from both `.rustfmt.toml` (this repo's dogfooded copy) and `templates/v5/rust-format-instructions.toml` (the canonical shipped template installed into every downstream workspace's rust language support)
- rationale: `.rustfmt.toml` is a shared template, not a CI-only file; a hardcoded `required_version` breaks `cargo fmt` for any downstream user whose local rustfmt does not match exactly, since they do not get this repo's `rust-toolchain.toml`. it also desynced this workspace's tracked SHA from the template SHA, tripping the shared-ownership preflight check and blocking `slopctl update`/`init` on this repo's own rust language files
- version safety for this repo's own CI is now handled solely by the `rust-toolchain.toml` pin added in v22.5.6; the two files no longer need a version assertion to stay in sync
- documented in AGENTS.md that `required_version` (or any CI-environment-specific setting) must never be reintroduced into `.rustfmt.toml`
- version bump: 22.5.6 to 22.5.7 (PATCH - template/config fix, no API change)

### 2026-08-14 (v22.5.6, pin nightly toolchain to stop rustfmt drift)

- added `rust-toolchain.toml` pinning `channel = "nightly-2026-08-12"` (rustfmt 1.10.0, clippy) so `rustup` and CI's `dtolnay/rust-toolchain` resolve the identical toolchain build
- removed the explicit `toolchain: ${{ matrix.rust }}` input from the "Setup Rust toolchain" step in `build.yml` and `release.yml` so both workflows read the pinned channel from `rust-toolchain.toml` instead of a floating `nightly`
- bumped `.rustfmt.toml` `required_version` 1.9.0 to 1.10.0 to match the pinned toolchain's shipped rustfmt
- rationale: CI previously ran an unpinned `nightly` channel that silently updates over time, so its `rustfmt` version could drift ahead of the hardcoded `required_version`, breaking `cargo fmt --check` in CI with no local warning; pinning the toolchain makes local dev and CI always match, and future rustfmt bumps become a deliberate one-commit change (toolchain date + `required_version` together)
- documented the pinning convention and bump procedure in AGENTS.md under a new "Toolchain Pinning" section
- version bump: 22.5.5 to 22.5.6 (PATCH - CI/build config and doc update, no API change)

### 2026-08-13 (v22.5.5, tool-agnostic versioning skill)

- reworded `semantic-versioning` skill (template, installed `.claude` copy, and the orphaned `templates/v5/semantic-versioning.md` mirror) to reference the project's "version manifest" instead of hardcoding `Cargo.toml`
- de-branded the remaining CLI-flavored bullets (commands/options, public interface) so the decision rules read correctly for any ecosystem
- rationale: `semantic-versioning` is a top-level agent- and language-agnostic skill shipped to every workspace regardless of stack; C++/Swift/CMake workspaces were getting Rust-specific instructions
- bumped skill frontmatter `metadata.version` 1.0 to 1.1
- version bump: 22.5.4 to 22.5.5 (PATCH - template/doc content, no API change)

### 2026-07-22 (v22.5.4, fix duplicate managed files in status)

- `slopctl status --verbose` no longer lists AGENTS.md (and agent files) twice; candidates from the BoM ('./x'), FileTracker ('x'), and the absolute AGENTS.md path are now canonicalized before deduplication so different spellings of the same file collapse to one entry
- extracted the collection into `collect_managed_files` and canonicalized the workspace dir for display stripping so symlinked workspaces still show relative paths
- version bump: 22.5.3 to 22.5.4 (PATCH - status output bug fix)

### 2026-07-22 (v22.5.3, local template update validation and feedback)

- `templates --update --from <local path>` now validates that the source contains a parseable templates.yml before touching the cache (mirroring the URL path) and prints a completion line with the copied file count; previously it ended silently after "Copying templates from local path", which read as a no-op
- `copy_dir_all` returns the number of files copied and skips macOS Finder junk (.DS_Store) so it no longer lands in the template cache or workspaces
- investigation note: relative local paths always worked; APFS clonefile preserves source mtimes, which made a successful copy look stale
- version bump: 22.5.2 to 22.5.3 (PATCH - validation guard and output fix)

### 2026-07-22 (v22.5.2, README overhaul)

- brought README.md up to date with the recent feature work: UPDATES.md log and recent-updates skill in the walkthrough and file trees, full-workspace update semantics, the already-initialized init guard, skip-modified behavior, merge multi-agent union and changelog preservation, remove ownership release and UPDATES.md preservation, and the skill-file selector hint
- added the missing `models` subcommand section (undocumented since v21.0.0) and the `models.uri`/`models.fallbackUri` config keys
- removed stale content: CLAUDE.md and .cursorrules instruction-stub references (obsolete since v18.3.0), the removed `list-models` command in the config precedence list, outdated model id examples, and the v20.0.0 footer
- documented the `preamble` templates.yml section and its insertion marker; corrected the status example to plural installed languages and the current agent/language catalogs; added flate2/tar to the technology stack
- version bump: 22.5.1 to 22.5.2 (PATCH - documentation update)

### 2026-07-22 (v22.5.1, skill-file selector hint)

- `slopctl update --file <path>` now recognizes when the requested path lives inside a skill directory and errors with a targeted hint naming the owning skill and the correct `--skill <name>` invocation, instead of the generic "No template match" listing
- rationale: skill files are intentionally not addressable via `--file` (skills refresh as whole units so upstream-removed files get pruned), but the old error did not explain that
- version bump: 22.5.0 to 22.5.1 (PATCH - error message improvement)

### 2026-07-22 (v22.5.0, native-only agent audit fixes)

- audit of the native-only agent measures (Claude Code, Vibe: `reads_cross_client_skills: false`) found ownership leaks, unsafe path matching, and scoping issues; this release fixes the correctness and scoping tiers
- `remove --agent`/`remove --lang` now release the removed owner across ALL tracker entries (`clear_agent_owner`/`clear_lang_owner`); previously a native-only agent kept ownership of shared `.agents/skills/` copies forever, so `get_installed_agents()` still listed it and the no-op init guard wrongly rejected re-adding the agent
- replaced `path_belongs_to_agent` substring matching with `Path::starts_with` against the agent's catalog directories (markers, skill_dir, prompt_dir); a workspace path containing a component equal to an agent name could previously force-delete shared cross-client files during `remove --agent`
- replaced the category-plus-path removal fallback with an owner-based sweep over tracked entries solely owned by the agent (catalog-free, absolute paths, no heuristics)
- `update` no longer creates agent instruction or prompt files for agents detected only via their marker directory (e.g. `.claude/` created by Claude Code itself); marker presence still drives skill distribution
- `merge` without `--agent` now unions the resolved content across all detected agents so every agent's native files participate; previously only a single agent was resolved and the `MergeOptions` doc claimed a fallback that did not exist
- deferred (documented for future work): per-target-dir skill ownership so native-dir copies are owned by their agent, symmetric init hydration when adding a cross-client agent to a native-only workspace, and a doctor check for orphaned owners
- version bump: 22.4.0 to 22.5.0 (MINOR - update/merge behavior changes plus bug fixes)

### 2026-07-21 (v22.4.0, explicit update path and no-op re-init guard)

- bare `slopctl update` (no `--file`/`--skill`) now performs a full workspace refresh: resolves every installed language and detected agent from the local cache, restores missing/deleted tracked files, overwrites unmodified ones, skips locally modified or untracked files with a report (`--force` overwrites), and prunes tracked skill files removed upstream; AGENTS.md is excluded and `merge` remains its update path
- `slopctl init` now rejects a no-op re-init: when every requested `--lang`/`--agent` is already installed per the FileTracker, it errors with guidance pointing to `slopctl update`, `slopctl merge`, or `--force` to reinstall; adding anything new (e.g. a second agent) keeps working
- rationale: init previously doubled as an implicit workspace refresh, which made update intent invisible; the verb separation is now explicit - init installs new, update refreshes, merge reconciles
- added `FileTracker::get_installed_agents()` (tracker-based, since marker directories are created by agents themselves and do not prove a slopctl install)
- new `update_full` in partial_update.rs shares scope resolution with `update_partial` via a common helper
- version bump: 22.3.0 to 22.4.0 (MINOR - new CLI capability and new init guard; precedent v18.2.0)

### 2026-07-21 (v22.3.0, authoritative tracker categories + non-blocking re-init)

- FileTracker categories are now recorded from the templates.yml section a file resolves from, carried on the new `ResolvedFile.category` field; deleted all three path-substring heuristics (`planned_category` in template_engine.rs, `categorize_path` in merge.rs, `categorize_target` in partial_update.rs)
- rationale: path-based guessing miscategorized files whenever the workspace path contained an installed agent's name (everything became "agent", so `remove --all` swept unrelated files including UPDATES.md) and classified `.github/copilot-instructions.md` as "integration" so the `remove --agent` tracker fallback missed it
- generalized the v22.2.0 `SkipChangelog` preflight action to `SkipModified`: any tracked, locally modified target that adds no new owners is skipped (local version kept) instead of failing the whole init; fixes `init --agent <second>` erroring with "has local modifications" because of an unrelated edited file such as `.gitattributes`; `merge` remains the update path and `--force` keeps overwrite semantics
- owner-expanding conflicts ("use slopctl merge") and untracked-collision errors are unchanged; existing trackers self-correct because categories are overwritten on the next record
- merge and partial update now carry the category through `ResolvedContent` and `FileClass` instead of re-deriving it at record time
- version bump: 22.2.0 to 22.3.0 (MINOR - user-visible init behavior change plus categorization fix)

### 2026-07-21 (v22.2.0, move log to UPDATES.md + recent-updates skill)

- moved the "Recent Updates & Decisions" log out of AGENTS.md into this new UPDATES.md file so AGENTS.md carries only current-state instructions; all historical entries were migrated verbatim
- rationale: the log made AGENTS.md ~2300 lines; a dedicated file keeps instructions readable while preserving full history; named UPDATES.md (not CHANGELOG.md) to avoid confusion with release-notes changelogs
- shipped the same structure in the templates: new `templates/v5/UPDATES.md` (installed to `$workspace/UPDATES.md` via the new `updates` integration group) and `recent-updates-summary.md` AGENTS.md fragment
- added the agent-agnostic `recent-updates` skill (`templates/v5/skills/recent-updates`) defining the entry format, logging triggers, and append-only rules; registered under top-level `skills:` and copied to `.claude/skills/`
- init preflight now plans `SkipChangelog` instead of a conflict when a tracked modified target and its source both carry the changelog marker, so re-init preserves user log entries; `--force` keeps overwrite semantics
- doctor no longer flags modified changelog-marker files; `remove --agent/--lang/--all` and `remove --purge` preserve tracked modified changelog-marker files (purge overrides with `--force`), closing a data-loss path where a workspace path containing an agent name miscategorized UPDATES.md and let `remove --all` delete it
- changed `TemplateConfig.integration` from `HashMap` to `BTreeMap` so `$instructions` fragment order is deterministic (fixes latent nondeterministic AGENTS.md fragment ordering)
- moved `CHANGELOG_MARKER` to `template_engine.rs`; the marker string stays `<!-- {changelog} -->` for compatibility with already-installed workspaces
- restored `.rustfmt.toml` required_version to 1.9.0 to match the active nightly rustfmt component, so plain cargo fmt works again (AGENTS.md already documented 1.9.0)
- version bump: 22.1.4 to 22.2.0 (MINOR - new skill, new installed file, new preservation behavior)

### 2026-07-21 (v22.1.4, platform-aware shell guidance and no agent co-authorship)

- Replaced the "Windows / PowerShell Guidelines" section with "Shell & Platform Guidelines": development spans macOS, Linux, and Windows; agents must use zsh/bash (POSIX) on macOS/Linux and PowerShell on Windows
- Rationale: the old section claimed the development environment was PowerShell on Windows only, which no longer matches reality (active development also happens on macOS/zsh); shell syntax guidance is now explicit per platform
- Added a commit convention prohibiting co-authorship by coding agents: no `Co-Authored-By` trailers, `Generated with` footers, or any other AI-agent attribution in commit messages
- Mirrored the prohibition into the git-workflow template sources: `skills/git-workflow/SKILL.md` (frontmatter version 1.0 to 1.1, new Footer Rules block), legacy mirror `git-workflow-conventions.md`, summary fragment `git-workflow-summary.md`, and the workspace-installed `.claude/skills/git-workflow/SKILL.md` copy
- Version bump: 22.1.3 to 22.1.4 (PATCH — documentation and template content change)

### 2026-07-12 (v22.1.3, tracker-backed skill status)

- Changed `slopctl status` to derive installed skills exclusively from existing FileTracker skill entries instead of treating every directory under an agent skill path as installed
- Empty or manually created untracked skill directories no longer produce phantom installed-skill status
- `remove` now records discovered skill roots for a final empty-directory cleanup pass after deleting their files, including URL-based skills with nested content
- Added regressions for tracker-only skill status and empty remote-skill root cleanup
- Version bump: 22.1.2 to 22.1.3 (PATCH — status and cleanup bug fixes)

### 2026-07-12 (v22.1.2, complete language removal)

- Made FileTracker ownership authoritative for `remove --lang`: every existing tracked non-main file owned by the selected language is now considered, even when the language still exists in the current catalog or a file was removed from its definition
- Catalog discovery remains supplementary so untracked language files and skill files can still be removed
- Pointed the external Swift concurrency, testing, and SwiftUI sources at their concrete skill directories so the derived source name matches the installed directory (`swift-concurrency-pro`, `swift-testing-pro`, and `swiftui-pro`)
- Added regressions for stale tracked files, shared-owner release, URL skill discovery, and a complete remove-then-init language switch
- Cleared strict all-target Clippy warnings in the GitHub retry test path and template verification tests
- Version bump: 22.1.1 to 22.1.2 (PATCH — language removal bug fix)

### 2026-07-06 (v22.1.1, rustfmt pin update)

- Updated `.rustfmt.toml` `required_version` from `1.8.0` to `1.9.0` to match the active nightly rustfmt component
- Rationale: `cargo fmt --check` rejects mismatched rustfmt versions before checking files, so the pin must track the project toolchain
- Version bump: 22.1.0 to 22.1.1 (PATCH — tooling configuration fix)

### 2026-07-06 (v21.5.0, GitHub rate-limit mitigation)

- Replaced recursive GitHub Contents API skill downloads with **one tarball fetch per repository** during `templates --update` and URL-based `init` skill installs; tarball extraction uses pure-Rust `flate2` + `tar` (macOS/Linux/Windows, no shell `tar`)
- Added shared `reqwest` HTTP client with 429/503 retry and `Retry-After` backoff; raw file downloads throttled to reduce burst 429s; download failures now propagate instead of being silently skipped
- Added `RepoTarballCache` for per-run deduplication of tarball downloads; `discover_skills_in_dir()` walks extracted trees locally for `SKILL.md`
- Corrected Security section: GitHub access is unauthenticated (no tokens); removed inaccurate "GitHub tokens read from environment" line
- Added regression tests: retry after 429, tarball extract, local skill discovery, tarball-based cache without Contents API listing
- Version bump: 21.4.0 to 21.5.0 (MINOR — new download strategy + retry behavior)

### 2026-07-06 (v21.4.0, scoped cache-only partial update)

- `slopctl update` now reads only from the local global template cache; it no longer discovers or downloads skills from GitHub during resolve
- Partial update resolves only the selected `--file` / `--skill` targets instead of the full installed language skill set (eliminates misleading install output and spurious GitHub traffic)
- `templates --update` now caches URL-based skills into `skills/<name>/` under the global template directory (previously URL skills were skipped and fetched only at `init` time)
- Added `PartialSelectors` and `local_cache_only` to `UpdateOptions`; `resolve_all_files()` branches on partial scope in `src/template_engine.rs`
- Added `collect_url_skill_sources()` and `download_url_skill_to_cache()` in `src/download_manager.rs`
- Added 4 regression tests in `partial_update.rs` (skill-only scope, lang file untouched, missing cache error, no GitHub hooks) plus `collect_url_skill_sources` test
- Version bump: 21.3.3 to 21.4.0 (MINOR — update behavior change + templates URL skill caching)

### 2026-07-06 (v21.3.3, restore require! in Rust template)

- Restored the `require!` macro usage and definition block in `skills/rust-coding-conventions/SKILL.md` and legacy `rust-coding-conventions.md`
- Rationale: `require!` is an intentional project convention for top-of-function preconditions without verbose `if` guards
- Version bump: 21.3.2 to 21.3.3 (PATCH — template content fix)

### 2026-07-06 (v21.3.2, de-brand C/C++/Rust template examples)

- Removed remaining cross-project artifacts from C, C++, and Rust coding-convention template examples
- C: replaced the KString-shaped Foo string tutorial (SSO, encoding bits, `InvalidFoo`) with a simple opaque-handle API using generic flag words
- C++: replaced media-domain examples (`Episode`, `MediaType`, episode Doxygen) with neutral `Record`/`ContentType` placeholders
- Rust: removed slopctl-shaped examples (`require!`, `max_width = 167` in conventions doc, backup/cache dirs, `$workspace/AGENTS.md` path example, GitHub test name); kept generic `FooStore`/`foo-cli` vocabulary
- Applied edits to shipped skills and legacy root mirrors; bumped skill frontmatter versions to 1.1 (C/C++/Rust conventions)
- Verified with `templates --verify` and `cargo test`; content-only change, no source or behavior changes
- Version bump: 21.3.1 to 21.3.2 (PATCH — template content fix)

### 2026-07-06 (v21.3.1, de-brand Swift template examples)

- Removed cross-project artifacts from Swift coding-convention template examples so installed templates read as project-neutral
- Replaced DoomKit/TheDrowning branding and environmental-monitoring domain names (Covid*, Weather*, radiation units, Berlin coordinates, etc.) with ultra-generic Foo/Bar-style placeholders in `skills/swift-coding-conventions/SKILL.md` and the legacy root `swift-coding-conventions.md` mirror
- Renamed bundled example types consistently: `FooManager`, `FooSensor`, `FooPresenter`, `BarController`, `RemoteDataService`, `NetworkMonitor`, `Logger`, and related identifiers; kept Apple SDK imports (`WeatherKit`, `CoreLocation`, etc.) unchanged
- Bumped shipped skill frontmatter `metadata.version` from 2.1 to 2.2
- Verified with `templates --verify` (40 files present, all checks pass) and `cargo test` (371 + 11 pass); content-only change, no source or behavior changes
- Version bump: 21.3.0 to 21.3.1 (PATCH — template content fix)

### 2026-07-06 (v21.3.0, skill refresh stale file pruning)

- Enhanced `slopctl update --skill <name>` to prune slopctl-tracked skill files that were removed upstream from the template source
- After resolving the new source file set for each requested skill, any tracked skill file whose target is absent from the new set is deleted from disk and removed from the FileTracker
- User-added untracked files inside the skill directory are preserved; only slopctl-managed tracked files are pruned
- A locally modified stale tracked file is blocked unless `--force` is given, matching the overwrite guard for refreshed targets
- Dry-run output includes a separate "would be removed (stale)" section for pruned files
- Added `collect_stale_skill_files()` helper in `src/template_manager/partial_update.rs`; added 4 regression tests (upstream removal, untracked preservation, modified stale requires force, dry-run)
- Version bump: 21.2.0 to 21.3.0 (MINOR — new cleanup behavior on skill refresh)

### 2026-07-06 (v21.2.0, partial update command)

- Added a new `update` subcommand that refreshes individual template files (`--file <path>`) or skills (`--skill <name>`) from the global catalog, instead of reinstalling a language's whole set
- Motivation: users frequently need to bring a single file (e.g. `.rustfmt.toml`) or skill (e.g. `rust-coding-conventions`) up to date without touching the rest of the installed language set
- Selectors are repeatable; at least one `--file` or `--skill` is required
- Scope defaults to the installed language (FileTracker) and detected agents; overridable via `--lang`/`--agent`. Selected targets are overwritten directly; a customized or untracked target is skipped unless `--force` is given
- `AGENTS.md` is rejected as a `--file` target (it is fragment-merged, carried in `ResolvedFiles.context`, not `files`); users are pointed to `merge`/`init`
- Implementation reuses `TemplateEngine::resolve_all_files()` for correct routing (native vs cross-client skill dirs, includes, shared groups); it resolves once per effective agent and unions candidates by target path, keeping each `ResolvedFiles` alive so GitHub-downloaded temp sources survive until copy
- New `src/template_manager/partial_update.rs` with `TemplateManager::update_partial`; added `Commands::Update` in `src/cli.rs` and its dispatch arm in `src/main.rs`
- Added 6 unit tests using synthetic fixtures (bogus agent, Rust++ language): file refresh, skill refresh, force guard, unknown selector, dry-run, AGENTS.md rejection
- Known limitation: a skill refresh copies current source files over; files removed upstream from a skill are not deleted
- Version bump: 21.1.8 to 21.2.0 (MINOR — new subcommand)

### 2026-06-21 (v21.1.8, de-brand template example code)

- Removed cross-project artifacts from the example snippets in the shipped coding-convention templates so installed templates read as project-neutral
- Replaced the external `KString` C string library case study (type, API, `KSTRING_*` macros, `KS_` internal prefix, `KStringEncoding`, `libkstring` outputs, `kstr` locals) with ultra-generic `Foo`/`FOO_*`/`F_`/`libfoo` placeholders in `c-coding-conventions`
- Replaced slopctl's own `TemplateManager`/`template_manager`/`my-app` and the "manager for coding agent instructions" wording with `FooStore`/`foo_store`/`foo-cli` and neutral prose in `rust-coding-conventions`
- Replaced the `P3Model` prefix example with `LibModel` in `c++-coding-conventions`
- Replaced `KStringTrim`/`KString` commit examples with `FooTrim`/`Foo` in `git-workflow`
- Applied the same edits to both the shipped `skills/*/SKILL.md` files and their unreferenced legacy root `*.md` mirrors so the two copies stay consistent
- Decision (with user): use ultra-generic `Foo`/`Bar` placeholders, and clean the legacy root duplicates rather than delete them
- Note: skill `author: Heiko Panjas` frontmatter left intact (genuine template author, not a cross-project artifact); slopctl's own AGENTS.md still uses similar examples and is out of scope
- Verified with `templates --verify` (40 files present, all checks pass) and `cargo test` (361 + 11 pass); content-only change, no source or behavior changes
- Version bump: 21.1.7 to 21.1.8 (PATCH — template content fix)

### 2026-06-13 (v22.1.0, agent-aware skill distribution replaces adoption)

- Replaced broad `.agents/skills/` → native-agent adoption with deterministic skill distribution based on installed agents
- Language and top-level skills with omitted target or bare `target: '$workspace'` now install to all required directories: `.agents/skills/` when cross-client agents are present (or no agents), plus one copy per native-only agent skill dir when native-only agents are present
- `init --agent <native-only>` after a language install now hydrates language skills from templates into the agent's native skill dir instead of copying arbitrary files from `.agents/skills/`
- Explicit `target: '$userprofile'` and full path targets remain single-target overrides
- Added `non_agent_skill_target_dirs`, `install_non_agent_skills`, and `hydrate_language_skills_for_native_agent` in `src/template_engine.rs`
- Removed obsolete adoption block and `target_already_scheduled` helper
- Version bump: 22.0.1 → 22.1.0 (MINOR — new distribution/hydration behavior, fully backwards compatible for typical single-agent workflows)

### 2026-06-13 (v22.0.1, fix remove --agent leaving lang skills in agent dir)

- Fixed `remove --agent <name>` not deleting language skills that were installed into the agent's native skill directory (e.g. `.claude/skills/`), causing the agent marker directory to remain non-empty and `slopctl status` to still report the agent as installed after removal
- Root cause: native-only agents (e.g. Claude, Vibe) receive language skills in their native skill dir instead of `.agents/skills/`; the tracker records these with `lang: [<lang>]` and `agent: []` (no agent owner); `release_agent(file, "claude")` was a no-op, so `is_unreferenced()` stayed `false` and the file was kept with "still referenced"
- Fix: in the removal loop, added `in_agent_dir` flag — when `true` (file's path matches the agent's directory tree via `path_belongs_to_agent`), force-delete the file regardless of `is_unreferenced`; physical location in the agent's directory is sufficient reason for removal
- Added regression test `test_remove_agent_removes_lang_skills_in_agent_skill_dir` (was reproducing the bug before the fix)
- Version bump: 22.0.0 → 22.0.1 (PATCH — bug fix)

### 2026-06-13 (v22.0.0, tracker owner arrays and ref counts)

- **BREAKING**: changed `FileMetadata.lang` and `FileMetadata.agent` from scalar strings to unique owner arrays, and added a stored `ref_count` that must equal `lang.len() + agent.len()`
- Removed the single-language `init` guard; `init` can now add another language when shared targets such as `.gitignore` or skill files are byte-identical to the tracked template
- Installation preflight now treats tracked identical files as shared ownership refreshes, while differing template content remains a conflict that must go through merge instead of incrementing `ref_count`
- `remove --lang` and `remove --agent` now release ownership first and only delete non-main files when no language or agent owners remain
- Existing scalar `.slopctl/tracker.yml` files are intentionally not migrated; users must recreate tracker state fresh
- Version bump: 21.1.7 → 22.0.0 (MAJOR — breaking tracker schema and multi-language init behavior)

### 2026-05-16 (v21.1.7, download manager, main.rs, and github test coverage)

- Added 3 `download_manager.rs` tests using GitHub hooks: agent defaults download, model defaults download, skill entries download
- Added 11 `main.rs` tests: `resolve_mission_content` (inline, file, missing), `resolve_source`/`resolve_agents_source`/`resolve_models_source` defaults and overrides, `handle_config` list/set/get/delete for both workspace and global scopes
- Coverage: 60.22% to 64.01% (+3.79%); main.rs 0%→18.1%, download_manager.rs 8.2%→41.1%, github.rs 33.6%→45.4%
- Test count: 358 to 372 (361 lib + 11 main)
- Version bump: 21.1.6 to 21.1.7 (PATCH — test coverage expansion)

### 2026-05-16 (v21.1.6, Phase 2 test coverage with LLM and catalog mocking)

- Added `CHAT_HOOK` thread-local test injection to `llm.rs` mirroring the existing `github.rs` hook pattern; `set_chat_test_hook()` intercepts `chat()` and `chat_stream()` calls with a canned response, enabling LLM-dependent tests without real API calls
- Added 3 merge tests using LLM hook: diverged file merge via hook, preview mode sidecar writing, truncated response preserving `.partial` file
- Added 2 `smart_doctor` tests using LLM hook: parsed issues via hook, empty response handling
- Added 7 `agents.rs` tests: `has_agent_defaults`, `list_agents`, `verify_agents` (pass + stale detection), `download_or_copy` from local path, `fetch_agent_defaults_yml` local path
- Added 7 `models.rs` tests: mirror of agents.rs test suite for model-defaults.yml
- Added 5 `config.rs` tests: `models.uri`/`models.fallbackUri` get/set/unset, `merge.model` unset
- Coverage: 53.25% to 60.22% (+6.97%); smart.rs reached 100%, agents.rs 0%→62.7%, models.rs 0%→62.0%, merge.rs +20.8%
- Test count: 334 to 358
- Version bump: 21.1.5 to 21.1.6 (PATCH — test coverage with mocking infrastructure)

### 2026-05-16 (v21.1.5, cross-command integration tests)

- Added 13 integration tests for doctor, status, merge (dry-run), and verify commands exercised after real init/remove operations
- Doctor tests (5): clean workspace, missing file detection + fix, modified file detection, unmerged marker stripping, clean after removal
- Status tests (3): after init, after agent removal, empty workspace detection
- Merge dry-run tests (3): all unchanged, diverged file detection, new files after lang removal
- Verify tests (2): full round-trip with local source, missing source file detection
- Coverage improvement: 47.63% to 53.25% (+5.62%); doctor.rs +29.92%, list.rs +34.97%, merge.rs +15.18%, verify.rs +22.35%, template_engine.rs +2.34%
- Test count: 321 to 334
- Version bump: 21.1.4 to 21.1.5 (PATCH — test coverage improvement)

### 2026-05-16 (v21.1.4, init/remove integration tests)

- Added 12 integration tests in new `src/template_manager/integration_tests.rs` exercising init→remove sequences across all three canonical test agent archetypes (bogus, fake, foobar) and both synthetic languages (Rust++, CppScript)
- Tests cover: single-operation sanity (3), remove-preserves-sibling scope (3), agent switching and coexistence (2), language guard enforcement (2), and cross-client cleanup edge cases (2)
- Introduced `IntegrationFixture` struct providing a self-contained config_dir with templates.yml, agent-defaults.yml, source files, and helper methods (`init`, `remove_agent`, `remove_lang`) that drive the full `TemplateManager::update()` and `TemplateManager::remove()` pipelines
- Test count: 309 → 321
- Version bump: 21.1.3 → 21.1.4 (PATCH — test coverage addition)

### 2026-05-16 (v21.1.3, canonical test agent archetypes)

- Established three canonical test agent archetypes with well-defined attributes for synthetic test catalogs:
  - **bogus**: `reads_cross_client_skills: false`, native-only (like Claude/Vibe)
  - **fake**: `reads_cross_client_skills: true`, hybrid with native dir + reads `.agents/skills/` (like Cursor/Codex)
  - **foobar**: `reads_cross_client_skills: true`, cross-client-only with `skill_dir: $workspace/.agents/skills`
- Updated `synthetic_catalog()` in `file_tracker.rs`: changed bogus from `true` to `false`, added foobar agent entry
- Extended `write_synthetic_agent_defaults` helper in `remove.rs` to accept optional `skill_dir` override (4th tuple element); updated all 11 call sites
- Extended `write_synthetic_agent_defaults` helper in `template_engine.rs` to accept optional `skill_dir` override (3rd tuple element); updated all 10 call sites
- Updated 3 cross-client removal tests in `remove.rs` to use `fake`/`foobar` instead of `bogus` for semantic clarity
- Renamed 2 cross-client routing tests in `template_engine.rs` from `*_bogus*` to `*_fake*` and switched to fake agent
- Updated inline YAML in `list.rs` to use `reads_cross_client_skills: false` for bogus (was `true`)
- Rationale: test agents should have stable, semantically meaningful attributes so cross-client vs native-only behavior is obvious from the agent name alone
- Version bump: 21.1.2 → 21.1.3 (PATCH — test infrastructure cleanup)

### 2026-05-16 (v21.1.2, fix adopted skill copies losing lang attribution)

- Fixed `init --agent <native-only-agent>` (Claude, Vibe) silently dropping `lang` attribution when adopting cross-client skills from `.agents/skills/` into the agent's native skill directory; adopted copies were stamped with `lang: LANG_NONE` instead of preserving the original language (e.g. `lang: "swift"`), causing `remove --lang swift` to leave the adopted copies behind
- Root cause: the cross-client skill adoption block in `resolve_all_files` (`template_engine.rs`) hardcoded `lang: LANG_NONE` for every adopted `ResolvedFile`; now loads the existing `FileTracker` before the adoption loop and carries the original `lang` from each source entry; falls back to `LANG_NONE` when no tracker entry exists
- Added regression test `test_remove_lang_removes_adopted_native_agent_skill_copies` in `src/template_manager/remove.rs`
- Test count: 308 → 309
- Version bump: 21.1.1 → 21.1.2 (PATCH — bug fix)

### 2026-05-16 (v21.1.1, fix remove bugs and improve test coverage)

- Fixed `remove --agent` deleting language skills from `.agents/skills/` when the removed agent was the last cross-client agent; language skills (tracker `lang != LANG_NONE`) are now preserved; only agent-specific and top-level skills (`lang == LANG_NONE`) are removed
- Fixed `remove --lang` leaving a stale `lang` field on the AGENTS.md tracker entry, causing `status` to report the language as still installed after removal; the `main`-category entry is now reset to `LANG_NONE` before saving the tracker
- Added `clear_lang_for_category(lang, category)` to `FileTracker` in `src/file_tracker.rs`
- Added `setup_workspace_with_agent_and_lang()` lifecycle test fixture
- Added 4 new regression and lifecycle tests; enhanced 2 existing tests with negative assertions and tracker-consistency invariants
- Test count: 304 → 308
- Version bump: 21.1.0 → 21.1.1 (PATCH — bug fixes)

### 2026-05-16 (v21.1.0, clean up empty agent dirs after remove)

- After `remove --agent <name>`, `remove --all`, and `remove --purge`, slopctl now attempts to delete each agent's marker directory (e.g. `.claude/`, `.cursor/`) if it is empty after the file-deletion pass
- Marker directories created by `slopctl init --agent` as empty detection dirs are now fully cleaned up on removal; non-empty dirs (containing user files) are silently skipped
- Dry-run output annotates each candidate marker dir with `(removed if empty)` so users can preview the cleanup
- Added `list_agent_names_from_catalog` helper in `src/agent_defaults.rs` to enumerate all agent names from a loaded catalog without re-loading
- Added 2 regression tests: `test_remove_agent_cleans_up_empty_marker_dir` and `test_remove_agent_keeps_nonempty_marker_dir`
- Version bump: 21.0.0 → 21.1.0 (MINOR — new cleanup behavior, fully backwards compatible)

### 2026-05-16 (v21.0.0, models catalog subcommand)

- **BREAKING**: removed the `list-models` subcommand; replaced with `models`, a full catalog-management command mirroring `agents` and `templates`
- Added `templates/v5/model-defaults.yml` as the data source for LLM provider configurations: API endpoints, API key environment variables, and default model identifiers
- Added `src/model_defaults.rs`: `ModelCatalog`/`ProviderEntry` serde structs, embedded fallback via `include_str!`, three loaders (`from_dir`, `cached_from_dir`, `embedded`), `validate_model_catalog`, `OnceLock`-based fast-path helpers (`get_default_model`, `get_endpoint`, `get_models_endpoint`, `get_api_key_env`, `known_providers`)
- Added `src/template_manager/models.rs`: `has_model_defaults`, `download_or_copy_model_defaults`, `list_models_catalog`, `verify_models` on `TemplateManager`
- Updated `src/llm.rs`: `Provider::default_model()`, `endpoint()`, `models_endpoint()`, `api_key_env_var()` now read from the model defaults catalog first and fall back to hardcoded compile-time values; updated OpenAI default from `gpt-4o` to `gpt-4.1`, Ollama default from `llama3` to `llama3.2`
- Updated `src/config.rs`: added `ModelsConfig { uri, fallback_uri }` and `models: ModelsConfig` to `Config`; wired `models.uri`/`models.fallbackUri` into `get`/`set`/`unset`/`list`/`valid_keys`
- Updated `src/download_manager.rs`: added `download_model_defaults_from_url` with validate-in-tempdir-before-copy pattern
- Updated `src/main.rs`: added `DEFAULT_MODELS_SOURCE_URL`, `resolve_models_source`, `download_model_defaults_with_fallback`, `bootstrap_model_defaults_if_missing`; `templates --update` now bootstraps `model-defaults.yml` when missing
- `slopctl models --list` shows the catalog (providers, default models, endpoints) instead of querying the live API
- `slopctl models --update` / `--verify` / `--from` / `--dry-run` work identically to `slopctl agents`
- Added `models.uri` and `models.fallbackUri` as new config keys
- Version bump: 20.2.7 → 21.0.0 (MAJOR — `list-models` subcommand removed, breaking CLI change)

### 2026-05-16 (v20.2.7, synthetic source fixtures)

- Removed real-world coding-agent and programming-language fixture names from Rust source and tests
- Replaced source/test agent fixtures with `bogus` and `fake`, and language fixtures with `Rust++` and `CppScript`
- Added catalog-driven adoption and removal paths so `TemplateManager` and `FileTracker` can use the active `agent-defaults.yml` instead of relying on embedded agent names
- Updated CLI/help comments to use generic `<agent>` and `<language>` placeholders instead of real catalog entries
- Version bump: 20.2.6 → 20.2.7 (PATCH — test fixture sanitization and catalog-driven lookup cleanup)

### 2026-05-16 (v20.2.6, clippy lint schema fix)

- Moved the project-level `clippy::bool_comparison` allowance from `Cargo.toml` package lints to crate-level attributes in `src/lib.rs`, `src/main.rs`, and `build.rs`
- Rationale: Cargo accepts package lint configuration, but the editor TOML schema flags `[lints.clippy]`; crate-level attributes preserve clippy behavior without schema warnings
- Version bump: 20.2.5 → 20.2.6 (PATCH — metadata schema warning fix)

### 2026-05-16 (v20.2.5, catalog-driven bogus agent tests)

- Added regression tests with an imaginary `bogus_agent` to prove skill routing and status detection come from `agent-defaults.yml`, not hardcoded known-agent names
- `TemplateEngine` now loads the active `agent-defaults.yml` from its template cache for marker creation, skill directory selection, cross-client support, and userprofile skill routing
- `slopctl status` now detects installed agents from the active agent-defaults catalog, so custom catalog agents are visible when their marker directories exist
- Version bump: 20.2.4 → 20.2.5 (PATCH — data-driven agent defaults coverage and lookup fix)

### 2026-05-16 (v20.2.4, marker-based status detection)

- Fixed `slopctl status` reporting no installed agents when an agent only had marker directories and skills installed
- Status now detects installed agents through `AgentDefaults` workspace markers instead of BoM-managed agent files
- This makes Codex, Vibe, OpenCode, and other marker-only agent installs visible in workspace status
- Added regression coverage for detecting a marker-only Codex install
- Version bump: 20.2.3 → 20.2.4 (PATCH — workspace status detection bug fix)

### 2026-05-16 (v20.2.3, transactional skill installation)

- Made `init` preflight resolved install targets before writing files or creating directories
- Skill install targets are derived from `AgentDefaults` and skill scope, not from previously installed agents or existing workspace directories
- Top-level skills for agents that do not read `.agents/skills/` continue to route to the selected agent's native `skill_dir`
- Existing `.agents/skills/` files are treated as shared targets: identical tracked files refresh tracker metadata without copying, while untracked, modified, or different tracked files stop the install before any writes
- Cross-client skill adoption now skips native targets already scheduled from the current template set, preventing duplicate target errors
- Added regression coverage for AgentDefaults-based routing, shared skill conflicts, and atomic preflight failure behavior
- Version bump: 20.2.2 → 20.2.3 (PATCH — skill routing and install transaction bug fix)

### 2026-05-14 (v20.2.2, commit body bullet guidance)

- Clarified commit message guidance so every commit body item uses a bullet, even when the body contains only one item
- Mirrored the convention into the git workflow skill sources so future agents do not interpret prose bodies as acceptable
- Rationale: commit formatting should be deterministic and match the project skill guidance exactly

### 2026-05-14 (v20.2.2, Windows absolute marker test)

- Fixed `test_parse_agent_catalog_rejects_absolute_marker` failing on Windows because the test fixture used Unix-only `/tmp/invalid` as its absolute marker path
- The test now uses a marker under the Windows `TEMP` or `TMP` directory on Windows and a Unix absolute marker elsewhere
- Marker validation now checks `Path::is_absolute()` before the colon rule, so Windows drive-qualified absolute markers report the intended "must be relative" error
- Version bump: 20.2.1 → 20.2.2 (PATCH — cross-platform test fix)

### 2026-05-14 (v20.2.1, single verify failure summary)

- Fixed `slopctl templates --verify` and `slopctl agents --verify` printing duplicate `Verification found N issue(s)` summaries on failure
- Verification routines now print section details and return the summary error, leaving the top-level CLI error handler as the single place that prints the final failure line
- Rationale: failed verification output should be clear and non-redundant while preserving the existing non-zero exit behavior
- Version bump: 20.2.0 → 20.2.1 (PATCH — user-facing output fix)

### 2026-05-14 (v20.2.0, agent marker directory creation)

- Simplified `templates/v5/agent-defaults.yml` marker declarations from `workspace_markers` objects to workspace-relative `markers` directory paths
- `slopctl init --agent <name>` now creates the selected agent's marker directory, so later detection-based commands can identify the installed agent even when the agent template has no prompts or skills
- Changed OpenCode's slopctl detection marker from `opencode.json` to `.opencode` to avoid fabricating agent config files
- Added strict marker validation: markers must be relative directory paths and must not contain placeholders, absolute paths, parent-directory escapes, or file extensions
- Updated docs to clarify that agent markers are safe slopctl-created directories, not agent config files
- Version bump: 20.1.0 → 20.2.0 (MINOR — agent init gains a visible marker-directory side effect)

### 2026-05-14 (v20.1.0, YAML-backed agent defaults)

- Added `templates/v5/agent-defaults.yml` as the data source for agent filesystem conventions: workspace markers, prompt directories, skill directories, userprofile skill directories, and cross-client skill support
- Refactored `src/agent_defaults.rs` to load the cached `agent-defaults.yml` catalog with an embedded fallback, while preserving the existing borrowed lookup helper API for current call sites
- Added `slopctl agents` as a catalog-management subcommand mirroring `slopctl templates`: `--update`, `--verify`, `--list`, `--from`, and `--dry-run`
- Added `agents.uri` and `agents.fallbackUri` config keys so agent defaults can be updated independently from templates
- `slopctl templates --update` now bootstraps `agent-defaults.yml` only when the cached file is missing; existing agent defaults are left untouched so `slopctl agents --update` remains the normal update path
- Rationale: coding-agent filesystem conventions change independently from slopctl releases, so they should be data-driven and updateable without recompiling the CLI
- Version bump: 20.0.0 → 20.1.0 (MINOR — new `agents` subcommand and runtime-updateable agent defaults)

### 2026-05-14 (v20.0.0, remove workspace_skill_dir override)

- Removed the `workspace_skill_dir` field from `AgentDefaults`
- Removed the now-redundant `get_effective_workspace_skill_dir()` helper
- Rationale: slopctl installs agent-scoped files into the workspace by default whenever the agent supports workspace-local artifacts; userprofile installs are the explicit exception for global or corporate policy use cases
- `skill_dir` is now the native workspace skill directory for all known agents, while `userprofile_skill_dir` remains available only for explicit `target: '$userprofile'` skill definitions
- Updated README skill-routing documentation to distinguish agent-specific native workspace skills from cross-client language and top-level skills
- Version bump: 19.1.1 → 20.0.0 (MAJOR — public `AgentDefaults` field and helper removal)

### 2026-05-14 (v19.1.1, workspace-local Codex defaults)

- Fixed Codex defaults in `agent_defaults.rs` to use workspace-local prompt and skill directories: `$workspace/.codex/prompts` and `$workspace/.codex/skills`
- Kept Codex's userprofile skill directory available via explicit `target: '$userprofile'` as `$userprofile/.codex/skills`
- Rationale: Codex supports project-local prompts and native project-local skills, so agent-specific Codex artifacts should install into the workspace by default
- Updated regression coverage for Codex default directories and workspace skill search directories
- Version bump: 19.1.0 → 19.1.1 (PATCH — corrected Codex path defaults)

### 2026-05-14 (v19.1.0, init-session parity for Codex, Vibe, and OpenCode)

- Added an `init-session` Agent Skill in `templates/v5/skills/init-session/` and attached it as an agent-specific skill for Codex and Mistral Vibe
- Rationale: Codex discourages predefined prompts in favor of skills, and Vibe's prompt support is system-prompt oriented rather than a direct user-invoked command flow
- Added an OpenCode custom command template at `templates/v5/opencode/commands/init-session.md`
- Updated OpenCode's `prompt_dir` in `agent_defaults.rs` from `$workspace/.opencode` to `$workspace/.opencode/commands` so workspace adoption targets the documented command directory
- Updated `docs/coding-agent-config-locations-v3.md` to include OpenCode command locations
- Version bump: 19.0.0 → 19.1.0 (MINOR — new agent-visible init-session support)

### 2026-05-14 (v19.0.0, remove ad-hoc skill CLI flags)

- **BREAKING**: removed the `--skill` option from `init`, `merge`, and `remove`
- Rationale: ad-hoc skill CLI support was introduced before skills were first-class entries in `templates.yml`; now that templates support agent, language, shared, and top-level skills with explicit `target` routing, the parallel CLI path duplicated behavior and complicated install/remove semantics
- `init` now requires `--lang` and/or `--agent`; skills are installed only from `templates.yml` as part of the selected language, agent, shared includes, or top-level template set
- Removed standalone skill install plumbing: `UpdateOptions.skills`, `TemplateEngine::resolve_adhoc_skills()`, `TemplateEngine::install_skills_only()`, the `TemplateManager::install_skills()` wrapper, and the unused GitHub shorthand expansion helper
- Removed `MergeOptions.skills`; `merge` now compares only the resolved template set selected by `--lang`, `--agent`, and `--mission`
- Removed named skill deletion from `remove`; skill lifecycle is now tied to the owning template scope:
- `remove --agent <name>` removes agent files and that agent's skill files
- `remove --lang <name>` removes language disk files and language-associated skill directories (including skills inherited via `includes`)
- `remove --all` and `remove --purge` continue to remove all workspace-scoped skills
- Documented the security rationale for requiring full GitHub URLs in `templates.yml` skill sources: slopctl must not silently reinterpret a missing local path as a remote repository because that creates supply-chain attack risk
- Added regression coverage for `remove --lang` discovering and deleting template-defined language skill directories
- Updated README.md to remove all `--skill` usage examples and replace them with templates.yml-based skill guidance
- Version bump: 18.7.0 → 19.0.0 (MAJOR — incompatible CLI flag removal)

### 2026-05-14 (v18.7.0, unified skill routing for cross-client agents)

- Fixed top-level skills (`config.skills`) and ad-hoc skills (`--skill`) being incorrectly routed to an agent's native skill directory instead of `.agents/skills/` for cross-client agents (Cursor, Codex, Copilot, OpenCode)
- Root cause: only language skills used the `lang_skill_dir` (cross-client-aware) logic; the top-level and ad-hoc call sites still used `agent_skill_dir` as the default, which for Cursor resolved to `.cursor/skills` and for Codex resolved to `~/.codex/skills`
- Fix: renamed `lang_skill_dir` → `non_agent_skill_dir` and applied it uniformly to all three non-agent-specific skill call sites (language, top-level, ad-hoc) in `resolve_all_files()`
- Fixed `install_skills_only()` (standalone `slopctl init --skill foo/bar`) with the same error: it used `get_skill_dir()` for each installed agent (wrong native dirs for cross-client agents); replaced with `reads_cross_client_skills()`-aware lookup that routes cross-client agents to `.agents/skills/` and deduplicates the target dirs so skills are not installed multiple times when e.g. Cursor + Codex are both installed
- Routing rules are now consistent across all install paths:
- **Cross-client agents** (Cursor, Codex, Copilot, OpenCode): all non-agent-specific skills → `.agents/skills/` (the agentskills.io standard; avoids duplicates since these agents scan that dir)
- **Native-only agents** (Claude, Vibe): all non-agent-specific skills → agent's native skill dir (they don't read `.agents/skills/`)
- **Agent-specific skills** (`agents.<name>.skills:` in templates.yml): always go to the agent's native skill dir regardless of cross-client support
- Fixed `resolve_skill_target()` in `template_engine.rs`: bare `'$workspace'` previously called `get_effective_workspace_skill_dir(agent)` which returned the native workspace dir (e.g. `.cursor/skills` for Cursor), inconsistent with the `None` default; now returns `default` directly so `target: '$workspace'` is semantically equivalent to omitting `target`
- `target` field semantics in `templates.yml` skill definitions:
- `target: '$workspace'` — workspace-scoped install using the smart default (cross-client dir for cross-client agents, native dir for native-only agents); explicit but identical to no `target`
- `target: '$userprofile'` — userprofile-scoped install (e.g. `~/.codex/skills` for Codex); use when you explicitly want a user-global skill rather than a per-workspace one
- full path (e.g. `'$workspace/.agents/skills'`) — resolved literally, bypasses smart routing
- omitted — same as `target: '$workspace'`
- Fixed latent bug in `agent_defaults.rs`: Cursor's `userprofile_skill_dir` was incorrectly set to `$userprofile/.claude/skills` (copy-paste from the Claude entry); corrected to `None` (Cursor has no userprofile-scoped skill directory)
- Added 2 new regression tests: `test_toplevel_skills_route_to_cross_client_for_codex` and `test_toplevel_skills_route_to_native_dir_for_claude`; added a second test helper `setup_toplevel_skill_routing_config` for top-level skill routing tests
- Cleaned up `setup_skill_routing_config` test helper: removed the stale `name:` field from its YAML (field was removed from `SkillDefinition` in v18.6.0; serde ignored it silently but it was confusing)
- Version bump: 18.6.0 → 18.7.0 (MINOR — corrected skill routing across all install paths)

### 2026-05-14 (v18.6.0, skill target field + name derivation)

- Added `target: Option<String>` field to `SkillDefinition` in `src/bom.rs`; skill install directory can now be declared explicitly in `templates.yml`
- `"$workspace"` and `"$userprofile"` act as smart shorthands in `target` (semantics corrected in v18.7.0; see that entry for final behaviour)
- Removed `name: String` from `SkillDefinition`; the skill name is now derived from the last path component of `source` via the new `derive_name()` method (matches the SKILL.md `name` frontmatter per agentskills.io spec)
- Extended `AgentDefaults` in `src/agent_defaults.rs` with two new fields: `workspace_skill_dir: Option<&'static str>` and `userprofile_skill_dir: Option<&'static str>`; populated for all six known agents
- Added `get_effective_workspace_skill_dir(agent)` and `get_effective_userprofile_skill_dir(agent)` public helpers
- Added `resolve_skill_target()` and `group_skills_by_target()` private helpers on `TemplateEngine`
- Updated the three `install_skills()` call sites in `resolve_all_files()` to use the new grouping and `derive_name()`
- Removed all `name:` fields from `templates/v5/templates.yml`; added `target: '$workspace'` to the two top-level skills (`git-workflow`, `semantic-versioning`)
- All 304 tests pass; no breaking CLI changes
- Version bump: 18.5.2 → 18.6.0 (MINOR — new `target` field and `derive_name()` API)

### 2026-05-14 (v18.5.2, agentskills.io spec compliance for bundled skills)

- Added YAML frontmatter (`name`, `description`, `license`, `metadata`) to all 10 bundled skill files in `templates/v5/skills/` to conform to the [agentskills.io specification](https://agentskills.io/specification)
- Renamed directory `templates/v5/skills/c++-coding-conventions` to `cpp-coding-conventions` — the `+` character is not allowed in the `name` field (only lowercase letters, numbers, and hyphens); `name` must also match the parent directory name
- Updated `templates/v5/templates.yml` to reference the renamed skill (`cpp-coding-conventions`) under the `c++` language section
- All skill names are lowercase, hyphen-separated, and match their parent directory names as required by the spec
- No Rust source changes; no CLI behavior changes
- Version bump: 18.5.1 to 18.5.2 (PATCH — template file conformance fix)

### 2026-05-09 (v18.5.1, bug fixes)

- Fixed `templates --update` not downloading `preamble` files — `preamble` loop was missing from `download_templates_from_url` in `download_manager.rs`
- Fixed `test_adopt_cross_client_skills_to_claude` failing on Windows and macOS symlinked TempDirs — replaced `to_string_lossy().contains("forward/slash")` with `Path::ends_with` / `ancestors()` which match by path components and are separator- and symlink-agnostic
- Version bump: 18.5.0 to 18.5.1 (PATCH - bug fixes)

### 2026-05-09 (v18.5.0, guard .agents/skills/ in remove --agent)

- Extended `remove --agent <name>` to manage `.agents/skills/` correctly when removing a cross-client agent (`reads_cross_client_skills == true`)
- New behavior: after collecting the agent's native skill files, detect which other installed agents also support `.agents/skills/`
  - If **none remain**: also collect `.agents/skills/` contents for deletion — prevents orphaned cross-client skills accumulating when the last cross-client agent is removed
  - If **others remain**: skip `.agents/skills/` deletion and print `→ Keeping .agents/skills/ (still in use by: <agents>)` — explicit guard so other agents' shared skills are not destroyed
- Non-cross-client agents (Claude, Vibe) are unaffected; their skills live only in their native directory
- `remove --all` and `remove --purge` already delete `.agents/skills/` via `get_workspace_skill_search_dirs` and are unchanged
- Added 2 regression tests: `test_remove_cross_client_agent_preserves_cross_client_skills_when_other_agent_installed` and `test_remove_cross_client_agent_cleans_cross_client_skills_when_last_agent`
- Version bump: 18.4.0 to 18.5.0 (MINOR — new cleanup + guard behaviour in `remove --agent`)

### 2026-05-09 (v18.4.0, cross-client skill routing for non-compliant agents)

- Added `reads_cross_client_skills: bool` field to `AgentDefaults` in `agent_defaults.rs`
  - `true` (read `.agents/skills/`): Cursor, Codex, Copilot, OpenCode
  - `false` (native dir only): Claude Code, Mistral Vibe
- Added `reads_cross_client_skills(agent: &str) -> bool` public helper; unknown agents default to `true`
- Updated `CROSS_CLIENT_SKILL_DIR` doc comment to clarify it is not universal
- Changed language skill routing in `resolve_all_files` (`template_engine.rs`):
  - Previously lang skills always went to `.agents/skills/` regardless of agent
  - Now: if `--agent` is specified and the agent has `reads_cross_client_skills = false`, lang skills go to the agent's native skill dir (e.g. `.claude/skills/`, `.vibe/skills/`)
  - Cursor, Codex, Copilot, OpenCode: unchanged — lang skills still go to `.agents/skills/`
- Added cross-client adoption step in `resolve_all_files`: when installing an agent that doesn't read cross-client, any existing skill directories in `.agents/skills/` are copied into the agent's native skill dir (skipping files already present); source files remain in `.agents/skills/` for other agents that do read it
- Reference: `docs/coding-agent-config-locations-v3.md` — cross-agent standards section
- Added 4 new unit tests: `test_reads_cross_client_skills_per_agent`, `test_lang_skills_route_to_native_dir_for_claude`, `test_lang_skills_route_to_cross_client_for_cursor`, `test_adopt_cross_client_skills_to_claude`
- Version bump: 18.3.0 → 18.4.0 (MINOR — new routing behaviour, no CLI changes)

### 2026-05-09 (v18.3.0, new agents + preamble + simplified instruction model)

- Added **Mistral Vibe** and **OpenCode** agents to `agent_defaults.rs` and `templates/v5/templates.yml`
  - Vibe: detected via `.vibe/` directory; skills at `$workspace/.vibe/skills`; prompts at `$userprofile/.vibe/prompts`
  - OpenCode: detected via `opencode.json`; skills at `$workspace/.opencode/skills`
- Removed agent-specific instruction stubs (`CLAUDE.md`, `.cursorrules`) from the sample templates — all agents in the spec now read `AGENTS.md` natively; stubs were identical boilerplate
- Introduced `<!-- {preamble} -->` as a new AGENTS.md insertion point processed before `<!-- {mission} -->`; backed by `preamble.md` template fragment, `preamble:` section in `templates.yml`, new `preamble` field on `TemplateConfig` in `bom.rs`, and a new loop in `resolve_all_files` in `template_engine.rs`; the `/init-session` guard moves from per-agent stubs into this shared preamble fragment
- Kept `copilot-instructions.md` (★-stable Copilot instruction path) but replaced the init-session guard with a minimal reference to AGENTS.md; content is now a clean hook for future Copilot-specific overrides
- Renamed `InstructionFile` → `WorkspaceMarker` and `instruction_files` → `workspace_markers` throughout `agent_defaults.rs`; detection markers are now native agent-created paths (directories or config files) rather than slopctl-installed files:
  - Claude: `.claude/` directory (Claude Code creates this)
  - Cursor: `.cursor/` directory (Cursor IDE creates this)
  - Copilot: `.github/copilot-instructions.md` (slopctl-installed; Copilot has no native marker)
  - Codex: `.codex/` directory (Codex creates this)
  - Vibe: `.vibe/` directory (Vibe creates this)
  - OpenCode: `opencode.json` (OpenCode creates this)
- Updated `adopt_untracked_files` in `file_tracker.rs` to use `workspace_markers` and `is_file()` guard so directory markers are not mistakenly adopted as managed files
- Reference: `docs/coding-agent-config-locations-v3.md`
- Version bump: 18.2.1 → 18.3.0 (MINOR — new agents, simplified template model, no CLI changes)

### 2026-05-09 (v18.2.1, relax cross-language verify duplicates)

- Fixed `templates --verify` incorrectly treating duplicate workspace targets across different languages as catalog errors
- Rationale: `init` and `merge` operate on one language at a time, so `rust` and `swift` both targeting `$workspace/.editorconfig` is valid template catalog data; the conflict is only real when a single resolved language install set contains the duplicate
- `collect_duplicate_target_issues()` now combines non-language duplicate checks with per-language checks driven by `bom::resolve_language_files(lang, config)`, which expands shared includes and preserves the real same-language duplicate validation used during install
- `$instructions` remains exempt because it is a cumulative AGENTS.md fragment target
- Added regression tests covering allowed cross-language duplicate targets and rejected same-language duplicate targets
- Version bump: 18.2.0 to 18.2.1 (PATCH - verifier bug fix)

### 2026-05-09 (v18.2.0, guard init against second language)

- Added explicit policy for language installation conflicts: `init` remains single-language and does not silently add a second language to an already initialized workspace
- Rationale: language templates can write exclusive workspace files such as `.editorconfig`, `.gitignore`, `.clang-format`, `.rustfmt.toml`, and `.swift-format`; these files can contain singleton or contradictory configuration and should not be merged by appending or resolved by implicit first-wins ordering
- `TemplateManager::update()` now checks the workspace-local `FileTracker` after migration/adoption and before template resolution; if `options.lang` differs from the tracked installed language, it returns actionable guidance instead of writing files
- Guidance points users to `slopctl merge --lang <new>` for AI-assisted conflict resolution when adding another language, or `slopctl remove --lang <old>` before replacing the language
- Same-language re-init remains allowed; agent-only and skill-only flows are unchanged; tracker entries with `lang: none` do not block language init
- Kept `--lang` as a single-value option on both `init` and `merge`; no repeatable multi-language CLI was introduced
- Added tests for blocking a different installed language, allowing the same language, and ignoring `lang: none` entries
- Version bump: 18.1.0 to 18.2.0 (MINOR - new user-facing init guard and policy)

### 2026-05-09 (v18.1.0, templates --verify)

- Added `--verify` (`-V`) flag to the `templates` subcommand
- Performs three sequential checks printed with colored output:
  - **C – YAML structure**: parses `templates.yml`, validates version in `2..=5`, checks `main.source` is set, checks for duplicate targets across all sections
  - **A – Local file integrity**: every non-URL `source` file referenced in `templates.yml` (main, agent instructions/prompts, language files, shared groups, integration files, principles, mission) and every local-path skill directory must exist in the local template cache; URL-based sources are skipped (fetched at install time)
  - **B – Source freshness**: fetches `templates.yml` from the configured source (GitHub URL or local path) and byte-compares it with the local copy; a mismatch recommends `slopctl templates --update`; network failures are reported as warnings, not hard errors
- Returns non-zero exit code if any issue is found (useful for CI)
- `--from` flag now applies to both `--update` and `--verify` (manual guard in `main.rs` replaces the clap `requires = "update"` attribute)
- All three flags (`--update`, `--verify`, `--list`) can be combined freely; execution order is `--update` → `--verify` → `--list`
- New `src/template_manager/verify.rs` with `verify()`, `verify_yaml_structure()`, `verify_local_integrity()`, `verify_source_freshness()` on `TemplateManager`, plus free functions `collect_duplicate_target_issues`, `fetch_remote_templates_yml`, `check_source_file`, `check_source_skill`
- 9 new unit tests covering all sections
- Version bump: 18.0.0 to 18.1.0 (MINOR - new CLI flag)

### 2026-05-09 (v18.0.0, merge purge subcommand into remove --purge)

- **BREAKING**: removed the `purge` subcommand; its functionality is now `slopctl remove --purge`
- Design rationale: `remove --all` and `purge` were nearly identical; the only difference is that `purge` also removes AGENTS.md. Adding `--purge` to `remove` makes the relationship explicit in a single command with layered semantics: `--all` removes agent files and skills (keeps AGENTS.md); `--purge` removes everything including AGENTS.md (customized AGENTS.md is preserved unless `--force` is also given)
- `--purge` is mutually exclusive with `--agent`, `--lang`, `--skill`, and `--all` (enforced by clap `conflicts_with`)
- `--force` semantics are now layered: alone it skips the confirmation prompt; combined with `--purge` it additionally overrides the customized-AGENTS.md preservation guard
- Implementation: deleted `src/template_manager/purge.rs`; `remove_purge()` and `collect_purge_targets()` moved into `src/template_manager/remove.rs`; `mod purge` removed from `mod.rs`; `Purge` variant removed from `cli.rs`; `Commands::Purge` dispatch arm removed from `main.rs`
- All purge tests ported to `remove.rs` under `test_remove_purge_*` names
- `init-session` decision: keep as custom prompt/command (not converted to skill) — the `/init-session` slash command UX in Cursor and Claude Code is better than skill invocation for a user-triggered session-start ritual; agent-specific variations (Cursor vs Claude vs Copilot) are also natural in the command format
- Version bump: 17.1.1 to 18.0.0 (MAJOR - breaking CLI change: subcommand removed)

### 2026-05-05 (v17.1.1, fix purge silently deleting customized AGENTS.md)

- Fixed `purge` deleting a customized (user-modified) AGENTS.md while simultaneously printing the "AGENTS.md has been customized and was not deleted" preservation message
- Root cause: AGENTS.md is normally tracked in `FileTracker` (and may also appear in the BoM agent-file sweep), so it was added to `files_to_purge` *before* the AGENTS.md skip-decision block ran. The skip block only set the `agents_md_skipped` flag and never removed the file from the deletion queue, so the deletion loop happily unlinked the customized file and the user got a contradictory success message
- Also fixed an incidental brittleness: the prior "already in list?" check used `f.ends_with("AGENTS.md")` which would match any path whose final component happens to be `AGENTS.md` (e.g. nested workspace files); replaced with canonical-path equality so symlinked workspace roots (macOS `/var` -> `/private/var`) and unrelated `AGENTS.md` files behave correctly
- Implementation in [src/template_manager/purge.rs](src/template_manager/purge.rs):
  - Extracted file-collection + AGENTS.md decision into a new private helper `TemplateManager::collect_purge_targets(current_dir, force) -> Result<(Vec<PathBuf>, bool, PathBuf)>` returning `(files_to_purge, agents_md_skipped, agents_md_path)`. Splitting collection from deletion makes the logic unit-testable without hitting the interactive `confirm_action` stdin prompt that `purge(false, false)` would otherwise trigger
  - When `agents_md_customized == true && force == false`: set `agents_md_skipped = true` AND `files_to_purge.retain(|f| canonical(f) != canonical(agents_md))` so any prior tracker/BoM-sourced entry is dropped
  - When AGENTS.md is *not* being skipped, the "already in list?" guard uses canonical-path equality instead of `ends_with`
  - Canonicalization wrapped with `unwrap_or_else(|_| path.clone())` so a missing/inaccessible file does not panic; it simply falls through to an unequal comparison
- Added regression test `test_purge_preserves_customized_agents_md_when_tracked`: writes a customized AGENTS.md (no `TEMPLATE_MARKER`), records it in `FileTracker`, then asserts that `collect_purge_targets(force=false)` returns `agents_md_skipped == true` AND no canonical match for AGENTS.md in the queue; also asserts `force=true` queues the file as expected. Verified to fail under the buggy code and pass under the fix
- Test uses the helper directly to avoid the `confirm_action` stdin read that would otherwise short-circuit `purge(false, false)` to "Operation cancelled" before reaching the deletion loop, masking the bug
- No CLI flags, options, or output formats changed; `--dry-run` output is also corrected as a side effect (previously listed AGENTS.md under "Files that would be deleted" *and* under the skip line)
- Version bump: 17.1.0 to 17.1.1 (PATCH - bug fix)

### 2026-05-05 (v17.1.0, skill-aware AGENTS.md merge)

- Extended the `merge` command to make AGENTS.md skill-aware: when AGENTS.md is diverged, the LLM additionally receives every SKILL.md in the resolved template set and is instructed to drop AGENTS.md content already covered by a skill (skill becomes the canonical source)
- Rationale: as more conventions migrate from inline AGENTS.md prose into skills (per the 2026-04-03 templates-to-skills migration), users' customised AGENTS.md files keep duplicating content the skills now own; the merge step is the natural place to deduplicate
- Behaviour is purely additive: all existing merge functionality (classification, changelog marker handling, streaming, `--preview`/`--dry-run`/`--verbose`, partial recovery, token accounting, FileTracker updates) is unchanged; non-AGENTS.md diverged files still use the legacy prompt verbatim
- Implementation in [src/template_manager/merge.rs](src/template_manager/merge.rs):
  - New free fn `collect_skills(content_map)` filters entries whose target file name is `SKILL.md`, takes the parent directory name as the skill name, and returns sorted `(name, content)` pairs
  - Added `is_main: bool` field to `FileClass::Diverged`; set inside `classify_files()` via `target.file_name() == Some("AGENTS.md")`
  - `build_merge_messages()` signature changed to take `skills: &[(String, String)]`; an empty slice produces a byte-identical message to v17.0.4 (proven by `test_build_merge_messages_no_skills_matches_legacy`); a non-empty slice appends an `<available_skills>` block listing each `### name` plus full SKILL.md content and a closing instruction to remove duplicates
  - Added rule 9 to `MERGE_SYSTEM_PROMPT` describing skill-priority deduplication; tweaked rule 1's parenthetical to permit removals when content is now covered by a skill while reaffirming rule 8's append-only changelog guarantee
  - In `merge()` loop: `collect_skills()` is called once after `classify_files()`; the diverged arm passes `&skills` only when `is_main == true`, otherwise `&[]`
- Decisions (from clarifying questions): scope = AGENTS.md only; skills considered = every SKILL.md in the resolved template set (regardless of disk state); skill payload = full SKILL.md content per skill (no referenced sub-files)
- Added 5 new tests: `test_collect_skills_filters_skill_md_only`, `test_collect_skills_extracts_parent_dir_name`, `test_collect_skills_empty_map_returns_empty`, `test_build_merge_messages_includes_skills_block`, `test_build_merge_messages_no_skills_matches_legacy`, `test_classify_files_marks_agents_md_as_main`
- No CLI flags, options, or output formats changed
- Version bump: 17.0.4 to 17.1.0 (MINOR - additive merge behaviour, fully backwards compatible)

### 2026-05-01 (v17.0.4, fix multi-m commit body formatting guidance)

- Fixed misleading guidance in the Windows/PowerShell section that recommended `git commit -m subject -m bullet1 -m bullet2 -m bullet3`; each `-m` flag creates a separate paragraph with a blank line between it and the next, which breaks bullet lists in the body
- Replaced with: subject in the first `-m`, **entire body** with embedded newlines in a second `-m` (PowerShell here-string `@"..."@`, or `git commit -F <file>` for cross-shell safety)
- Mirrored the fix into [templates/v5/skills/git-workflow/SKILL.md](templates/v5/skills/git-workflow/SKILL.md) under a new "Invoking git commit safely" subsection covering zsh/bash (`$'...'`), PowerShell (here-string), and cross-shell (`-F file`) approaches
- Triggered by an actual occurrence: commit `a159c5c` (later amended to `634a2c8`) had blank lines between every bullet because the guidance was followed literally
- Documentation/convention only; no Rust source changes
- Version bump: 17.0.3 to 17.0.4 (PATCH - documentation fix)

### 2026-05-01 (v17.0.3, prefer Option over sentinel enum variants)

- Added new convention to the Enums and Pattern Matching section: prefer `Option<T>` over adding `Invalid`/`Unknown`/`None` sentinel variants to enums
- Rationale: `Option<T>` is niche-optimized (zero runtime cost for most enums) and forces callers to handle absence at compile time; sentinel variants move that guarantee to a runtime convention and pollute every match site with a defensive arm, working against Rust's "make illegal states unrepresentable" principle
- Documented narrow exception: when "unknown" is a meaningful domain state (e.g. forward-compatible protocol parsing where unrecognized variants must round-trip), model it explicitly with a payload-carrying variant like `HttpVersion::Unknown(String)`
- Mirrored the rule into [templates/v5/skills/rust-coding-conventions/SKILL.md](templates/v5/skills/rust-coding-conventions/SKILL.md) so future installs receive it
- Documentation/convention only; no Rust source changes
- Version bump: 17.0.2 to 17.0.3 (PATCH - convention addition, no behavior change)

### 2026-05-01 (v17.0.2, fix TempDir dropped before GitHub-sourced files copied)

- Fixed `init` (and `merge`) failing with bare `os error 2` (No such file or directory) whenever a skill or template entry was sourced from a GitHub URL
- Root cause: `TemplateEngine::resolve_all_files()` created a `tempfile::TempDir`, downloaded GitHub sources into it, pushed the temp paths into `ResolvedFiles.files`, and then returned. The `TempDir` was dropped at function exit, deleting all downloaded files before `copy_files_with_tracking()` ran. The same flaw silently truncated `build_target_content_map()` (used by `merge`), which skipped GitHub-sourced entries via `if entry.source.exists()`
- Reproduced with `slopctl init --lang swift`: local skills (`swift-coding-conventions`, `swift-build-commands`) succeeded because they live in `config_dir`, but the GitHub-fetched `swift-concurrency-pro` skill failed at copy time
- Fix: added `_temp_dir: tempfile::TempDir` field to `ResolvedFiles` so the temp directory is owned by the result struct and lives until the consumer (init or merge) finishes. RAII guard with leading underscore signals "holds resource alive, never read"
- Hardened `utils::copy_file_with_mkdir` to wrap `fs::create_dir_all` and `fs::copy` errors with `anyhow::anyhow!` context including the source and target paths, so future failures show which file failed instead of a bare ENOENT
- Added test injection infrastructure for GitHub HTTP calls in `github.rs`:
  - Two thread-local hooks (`LIST_CONTENTS_HOOK`, `DOWNLOAD_FILE_HOOK`) checked at the top of `list_directory_contents()` and `download_file()` before any real `reqwest` call. In production both stay `None` and the cost is one thread-local read per call
  - `pub fn set_test_hooks(list, download) -> TestHookGuard`: tests install the hooks; the returned RAII guard clears them on drop so they cannot leak between tests
  - Tests can drive the entire GitHub-skill code path (discover_skills, download_directory_from_entries, download_file) without network I/O
- Added regression test `test_resolve_all_files_keeps_github_skill_temp_files_alive` that mocks the GitHub Contents API and raw download endpoint, calls `resolve_all_files()` with a `--skill foo/bar` ad-hoc skill, and asserts every GitHub-sourced `entry.source.exists()` is `true` after the function returns. Verified to fail loudly under the buggy code (panics with the temp path that no longer exists) and pass under the fix
- Test isolation: uses `CWD_LOCK` and an inline `CwdGuard` Drop helper to restore cwd even on assertion panic
- Pre-existing test-suite flakiness (~25% failure rate under parallel execution due to other tests mutating process-global cwd/env without consistent locking) is unchanged by this work and remains a known issue
- Version bump: 17.0.1 to 17.0.2 (PATCH - bug fix)

### 2026-04-25 (v17.0.1, fix CI flaky test + shared ENV_LOCK)

- Fixed `test_resolve_provider_auto_detects_from_env` failing in CI when the runner has API keys or a global config with `merge.provider` set
- Root cause: the test relied on the host environment (ambient env vars and config files) to predict expected outcome, violating test isolation
- Replaced with two fully deterministic tests that control their own environment:
  - `test_resolve_provider_no_env_no_config_returns_error`: CWD to temp dir + clear all API key env vars, asserts `Err` with "No LLM provider" message
  - `test_resolve_provider_detects_openai_from_env`: CWD to temp dir + set `OPENAI_API_KEY`, asserts `Ok` with provider "openai"
- Both tests acquire `CWD_LOCK` then `ENV_LOCK` (consistent order to prevent deadlocks), save/restore all process-global state
- Promoted `ENV_LOCK` from `llm.rs` test-local static to shared `pub(crate) static ENV_LOCK` in `lib.rs`; all env-var-manipulating tests now use the same lock across modules
- Updated 4 tests in `llm.rs` to use `crate::ENV_LOCK` instead of the removed local static
- Version bump: 17.0.0 to 17.0.1 (PATCH - test fix)

### 2026-04-25 (v17.0.0, config overhaul: key renames + workspace-scoped config)

**Config key renames:**

- **BREAKING**: renamed config keys `source.url` and `source.fallback` to `templates.uri` and `templates.fallbackUri`
- Established convention: all configuration keys follow `<command>.<parameter>`, aligning the prefix with the subcommand that consumes it (`templates.uri` is consumed by `templates`, `merge.provider` by `merge`)
- Chose `uri` (not `url`) and `fallbackUri` because both values can be either a remote URL (`https://...`) or a local filesystem path (`/path/to/templates`); `URI` is the umbrella term that covers both
- Renamed `Config.source` field to `Config.templates` and `SourceConfig` struct to `TemplatesConfig` in `src/config.rs`; renamed `TemplatesConfig.url` -> `uri` and `TemplatesConfig.fallback` -> `fallback_uri` (with `#[serde(rename = "fallbackUri")]` so the on-disk YAML key matches the CLI key exactly)
- No automatic migration: existing `~/.config/slopctl/config.yml` files with a `source:` stanza are silently ignored on load (serde drops unknown fields). Users with a configured `source.url` must re-set it with `slopctl config --set templates.uri <value>`

**Workspace-scoped config:**

- **BREAKING**: `slopctl config` now defaults to the **workspace** config (`.slopctl/config.yml`) for writes (`--set`, `--delete`). Pass `--global` (`-g`) to target the global config (`~/.config/slopctl/config.yml`)
- Reads (`<key>` get, `--list`) without `--global` return the effective merged view: for each key, the workspace value wins; if not set there, the global value is used. With `--global`, only the global file is read
- `--list` (without `--global`) annotates each key with `[workspace]` or `[global]` to show its origin
- `--delete` prints a cross-scope hint when the key is not found in the targeted scope but exists in the other scope
- New `ConfigScope` enum and `EffectiveConfig` struct in `src/config.rs`: `EffectiveConfig::load(workspace)` returns both files merged; `get_with_origin` returns the value and its scope; `list_with_origin` returns a deterministic `BTreeMap`
- `Config::load`/`save` split into `load_global`/`save_global`/`load_workspace`/`save_workspace`; old `load`/`save` kept as compatibility shims delegating to the global variants
- Switched all consumer call sites to `EffectiveConfig`: `main.rs::resolve_source`, `merge.rs::resolve_provider_and_model`, `merge.rs::list_models`
- `.slopctl/config.yml` is committed to the repo alongside `.slopctl/tracker.yml`
**Tracker format switch (JSON to YAML):**

- Switched FileTracker storage from `.slopctl/tracker.json` (JSON) to `.slopctl/tracker.yml` (YAML) so all slopctl-managed files use a single format (templates YAML, config YAML, tracker YAML)
- Changed `TRACKER_FILE` constant, `serde_json` calls to `serde_yaml` in `FileTracker::new()` and `save()`
- Updated `TemplateManager::is_workspace_initialized()` to check for `tracker.yml`
- No auto-migration: existing workspaces with `tracker.json` need manual conversion
- Legacy global tracker (`installed_files.json`) migration path remains JSON-based
- Version bump: 16.1.1 to 17.0.0 (MAJOR - breaking config key rename + scope default change + tracker format change)

**File provenance: `lang` and `agent` fields on tracked files:**

- `FileMetadata.lang` changed from `Option<String>` to `String`; new `FileMetadata.agent: String` field added
- Sentinel constants `LANG_NONE` ("none") and `AGENT_ALL` ("all") replace `None`/`Some` for language-agnostic and agent-agnostic files respectively
- New `ResolvedFile` struct carries `source`, `target`, `lang`, `agent` through the template resolution pipeline; `ResolvedFiles.files` changed from `Vec<(PathBuf, PathBuf)>` to `Vec<ResolvedFile>`
- New `ResolvedContent` struct wraps content + `lang` + `agent` in `build_target_content_map()` return value; merge command's `classify_files()` and both `record_installation` call sites now use per-file provenance instead of blindly stamping `options.lang`
- `record_installation`, `try_adopt`, `migrate_from_global` signatures updated to accept `lang: String` and `agent: String`
- `get_installed_language()` now checks `meta.lang != LANG_NONE` instead of `meta.lang.is_some()`
- `remove --lang` guard updated to compare `meta.lang == lang_name` (String equality) instead of `meta.lang.as_deref() == Some(lang_name)`
- Fixed `.slopctl/tracker.yml`: corrected `lang` on language-agnostic skills (`git-workflow`, `semantic-versioning` → `lang: none`), replaced `lang: null` with `lang: none`, added `agent` field to all entries
- `validate_no_duplicate_targets`, `show_dry_run_files`, `copy_files_with_tracking`, `install_skills`, `collect_local_skill_files` updated to work with `ResolvedFile`

### 2026-04-25 (v16.1.1, config CLI option rename)

- Renamed `--add` (`-a`) to `--set` (`-s`) and `--remove` (`-r`) to `--delete` (`-d`) on the `config` subcommand for clearer semantics
- Updated `handle_config` parameters and dispatch destructuring in `src/main.rs` to match the new field names
- Updated inline help text, the empty-config hint, and the post-delete success message
- Updated the LLM provider hint in `src/template_manager/merge.rs` to reference `config --set merge.provider`
- Updated README.md config command section: usage, options table, and all examples
- No behavior changes beyond the option names; follows the same precedent as v13.2.1 (`--unset` to `--remove`)
- Version bump: 16.1.0 to 16.1.1 (PATCH - CLI option rename, matches v13.2.1 precedent)

### 2026-04-25 (v16.1.0, merge --verbose chat tracing)

- Extended `merge --verbose` to dump the full LLM conversation per file in addition to the existing token usage and unchanged-file reporting
- Before each diverged file is sent, prints a "Merging <file>" header followed by an "Outgoing messages" block listing every `ChatMessage` (system + user) tagged by role
- During streaming, the response body is written to stdout chunk-by-chunk instead of the in-line "Merging X... Ns (chars)" progress line; the per-chunk progress line continues to render in non-verbose mode
- After the stream ends, prints an "End response" footer to separate the model output from the next status line
- Added `print_outgoing_messages()` and `print_incoming_footer()` helpers in `src/template_manager/merge.rs`
- Updated CLI help text in `src/cli.rs` to describe the new behavior
- No new dependencies; no changes to non-verbose output
- Version bump: 16.0.0 to 16.1.0 (MINOR - additional verbose behavior, fully backwards compatible)

### 2026-04-19 (v16.0.0, workspace-local file tracker)

- **BREAKING**: FileTracker storage moved from global `installed_files.json` to workspace-local `.slopctl/tracker.yml`
- FileTracker now takes a workspace path instead of global data dir; all paths stored as relative to workspace root
- Removed `workspace` field from `FileMetadata` (no longer needed since tracker is workspace-scoped)
- Removed `is_template_updated` method (unused)
- Renamed workspace-scoped query methods: `get_workspace_entries` to `get_entries`, `get_workspace_entries_by_category` to `get_entries_by_category`, `get_installed_language_for_workspace` to `get_installed_language`
- Added auto-migration: on first command in a workspace, entries are extracted from the global tracker, converted to relative paths, and saved locally; migrated entries are pruned from the global file
- Added adoption of untracked files: after migration, scans workspace for known slopctl-managed files (agent instructions, skills, commands) and adopts any not yet tracked with `template_version: 0`
- Added `TemplateManager::try_migrate_tracker()` called at all command entry points (update, list, doctor, purge, remove, merge, smart)
- Added `TemplateManager::slopctl_dir()` and `is_workspace_initialized()` workspace helpers
- Version bump: 15.4.4 to 16.0.0 (MAJOR - breaking tracker format and storage location)

### 2026-04-19 (v15.4.4, extract shared CLI module and fix man page generation)

- Extracted CLI definitions (Cli, Commands, ShellType) into shared `src/cli.rs` module
- Both `main.rs` and `build.rs` now use the same CLI struct, keeping man pages in sync with the actual CLI
- `build.rs` uses `#[path = "src/cli.rs"]` to include the shared module at build time
- Man pages now generated per-subcommand: `slopctl.1` plus `slopctl-init.1`, `slopctl-merge.1`, etc.
- Previously `build.rs` had a stale duplicate CLI struct missing most subcommands and flags
- Removed `cargo:warning` output during release builds for cleaner build output
- Added `clap_complete` to `[build-dependencies]` (needed by shared `cli.rs`)
- Version bump: 15.4.3 to 15.4.4 (PATCH - internal refactor)

### 2026-04-18 (v15.4.3, fix Anthropic API temperature rejection on newer models)

- Removed `temperature: 0.0` from the Anthropic Messages API request body in `stream_anthropic()`
- Anthropic deprecated sampling parameters (`temperature`, `top_p`, `top_k`) starting with Claude Opus 4.7; any explicit value returns a 400 error
- No replacement parameter exists; Anthropic recommends using prompting to guide model behavior instead
- OpenAI-compatible path (`stream_openai_compatible`) retains `temperature: 0.0` since OpenAI, Mistral, and Ollama still support it
- Updated Anthropic default model from `claude-sonnet-4-20250514` to `claude-sonnet-4-6`
- Version bump: 15.4.2 to 15.4.3 (PATCH - bug fix)

### 2026-04-18 (v15.4.2, protect userprofile skill directories from filesystem scans)

- Fixed `remove`, `purge`, and `list` commands scanning userprofile-based skill directories (e.g. codex `~/.codex/skills`), which picked up agent-internal files (`.system/`) and skills belonging to other workspaces
- Added `get_workspace_skill_search_dirs()` to `agent_defaults.rs`: returns only `$workspace`-prefixed skill directories, excluding `$userprofile`-based ones (currently codex)
- `remove --agent`, `remove --all`, `purge`, and `list` now use the workspace-only function for filesystem scanning; FileTracker continues to cover userprofile skills that slopctl installed
- `remove --agent` additionally checks the `$workspace` prefix before scanning an agent's skill dir
- `remove --skill` still uses `get_all_skill_search_dirs` since it targets a specific skill name (safe)
- Added 3 new tests: `get_workspace_skill_search_dirs_excludes_codex`, `remove_agent_codex_skips_userprofile_skill_scan`, `purge_skips_userprofile_skill_dir_scan`
- Version bump: 15.4.1 to 15.4.2 (PATCH - bug fix)

### 2026-04-18 (v15.4.1, fix remove command not discovering untracked agent skills)

- Fixed `remove --agent` and `remove --all` not discovering untracked/manually placed skill files in agent skill directories
- Root cause: both code paths only consulted the FileTracker for skill files, missing any skills not recorded in the tracker (e.g. manually placed or installed by other tools)
- `remove --agent <name>` now scans the agent's skill directory on the filesystem (e.g. `.cursor/skills/`) via `collect_files_recursive`, matching the approach used by `purge`
- `remove --all` now scans all agent skill directories and the cross-client `.agents/skills/` directory via `get_all_skill_search_dirs`, same as `purge`
- FileTracker sweep is retained as a supplement to catch tracked skill files outside standard directory trees
- `purge` command was already correct (filesystem scan was present since v12.3.2)
- Added 2 new tests: `test_remove_agent_discovers_untracked_skill_files`, `test_remove_all_discovers_untracked_skill_files`
- Version bump: 15.4.0 to 15.4.1 (PATCH - bug fix)

### 2026-04-18 (v15.4.0, merge command optimization: streaming, changelog marker, partial recovery)

- Added `<!-- {changelog} -->` marker to AGENTS.md template and user file to split template-managed content from user-owned changelog
- `classify_files()` now splits at the changelog marker: only the template half is compared, so changelog-only diffs are classified as `Unchanged` (no LLM call)
- When the template half differs, only it is sent to the LLM; the user's changelog is re-attached verbatim after merge, preventing truncation
- Replaced blocking `chat()` with streaming `chat_stream()` on `LlmClient`: tokens arrive incrementally via SSE
- Per-provider SSE parsing: OpenAI/Mistral (`data: {...}` lines with `stream_options.include_usage`), Anthropic (`content_block_delta`/`message_delta` events), Ollama (newline-delimited JSON with `done: true`)
- `chat()` reimplemented as a thin wrapper around `chat_stream()` with a no-op callback (DRY)
- Added `max_tokens: 32768` to all providers (was missing for OpenAI/Mistral, was 16384 for Anthropic)
- Live progress display during merge: character count and elapsed time updated on each streaming chunk
- Partial file recovery: `.partial` sidecar written during streaming; on success it is deleted, on error or truncation it is preserved for user inspection
- Truncation detection: if `stop_reason` indicates `max_tokens`/`length`, the `.partial` file is kept and the target is not overwritten
- Hoisted `LlmClient` construction out of the per-file loop; single client reuses TCP connection pool across all diverged files
- Added 7 new tests: `partial_path`, `split_at_changelog` (present/absent), `reassemble` (with/without changelog), `classify_files_changelog_only_diff_is_unchanged`, `classify_files_template_half_differs_is_diverged`
- Version bump: 15.3.0 to 15.4.0 (MINOR - streaming LLM, changelog marker optimization, partial recovery)

### 2026-04-18 (v15.3.0, merge command redesign: DRY shared pipeline)

- Redesigned merge command to follow the same file-resolution pipeline as init (DRY)
- Extracted `resolve_all_files()` from `TemplateEngine::update()` into a reusable public method; both init and merge now call it
- Added `ResolvedFiles` struct grouping `TemplateContext`, files-to-copy, and directories-to-create
- Added `build_target_content_map()` on `TemplateEngine` that resolves all files and reads sources into `HashMap<PathBuf, String>`
- Moved `generate_fresh_main()` from merge.rs into template_engine.rs as an associated function (pure template logic)
- Refactored `merge_fragments()` to delegate content generation to `generate_fresh_main()`, eliminating duplicate fragment-merging code
- Added `normalize_path()` as a public function in template_engine.rs
- Merge now classifies files into three categories: New (write directly), Unchanged (skip), Diverged (LLM merge)
- New files are created without LLM involvement; only diverged files are sent to the AI
- LLM provider resolution is deferred until diverged files are actually found (no API key needed for new-only merges)
- Deleted ~400 lines of duplicated code from merge.rs: build_target_source_map, find_merge_candidates, generate_fresh_main, insert_source_content, insert_skill_sources, insert_skill_dir_recursive, resolve_target, normalize_path, sha256_string
- Added `categorize_path()` helper for FileTracker category detection during merge
- Added 8 new tests: classify_files (new, unchanged, diverged, mixed, sorted), categorize_path (main, skill, integration, agent, language), plural helper
- All written files (New + Diverged) are now recorded in FileTracker during merge
- Version bump: 15.2.0 to 15.3.0 (MINOR - behavioral redesign of merge command)

### 2026-04-18 (v15.2.0, init/merge redesign: AI-free init, AI-powered merge)

- Removed --smart flag from init command: init is now pure template installation with no AI involvement; users resolve conflicts manually
- Removed --provider and --model CLI flags from merge command: provider/model are resolved only from config (merge.provider, merge.model) and environment API keys (ANTHROPIC_API_KEY, OPENAI_API_KEY, MISTRAL_API_KEY)
- Added --lang, --agent, --mission, --skill options to merge command (mirror init's options): these override the auto-detected installed language, agent, and allow specifying a custom mission or extra skills when generating the fresh template for AI comparison
- Introduced MergeOptions<'a> struct in src/template_manager/merge.rs grouping lang/agent/mission/skills; re-exported via template_manager::MergeOptions and slopctl::MergeOptions
- generate_fresh_main now accepts a mission override that takes precedence over template-defined mission fragments
- build_target_source_map now accepts MergeOptions; lang override falls back to tracker.get_installed_language_for_workspace(); agent override falls back to agent_defaults::detect_all_installed_agents(); extra --skill sources are added to the target→content map (URL-based sources skipped)
- Removed generate_smart_mission from smart.rs (no longer needed); smart.rs now only contains smart_doctor + parse_smart_issues + SmartIssueKind/SmartIssue
- resolve_provider_and_model simplified to take no arguments (priority: config merge.provider > env auto-detect > error)
- collect_workspace_context and its four tests removed (no production callers after generate_smart_mission removal)
- Updated doctor.rs to call smart_doctor() without arguments
- Version bump: 15.1.0 to 15.2.0 (MINOR - behavioural change to merge, CLI flag removals from init and merge, new CLI flags on merge)

### 2026-04-18 (v15.1.0, smart features for init and doctor)

- Added --smart flag to init command: generates mission statement from workspace context using LLM
- Added --smart flag to doctor command: AI-assisted linting of AGENTS.md for contradictions, stale references, and unclear instructions
- New src/template_manager/smart.rs: collect_workspace_context, generate_smart_mission, smart_doctor, parse_smart_issues
- collect_workspace_context gathers directory listing, README.md (2000 chars), and project manifest (500 chars)
- Smart mission generation uses LLM to produce a 2-4 sentence mission paragraph; skipped in dry-run mode
- Smart doctor sends AGENTS.md to LLM and parses JSON array of issues with three kinds: contradiction, stale_reference, unclear_instruction
- JSON parsing is tolerant of surrounding prose in LLM responses
- init --smart and init --mission are mutually exclusive (enforced by clap conflicts_with)
- Provider/model resolution reuses merge command priority chain: CLI > config merge.provider/merge.model > env auto-detect
- resolve_provider_and_model changed to pub(super) for access from smart.rs sibling module
- doctor() restructured to remove early returns; smart analysis always runs at the end when --smart is set
- Added 8 new tests in smart.rs covering context collection, JSON parsing, edge cases
- Version bump: 15.0.0 to 15.1.0 (MINOR - new CLI flags)

### 2026-04-18 (v15.0.0, rebrand to slopctl)

- MAJOR version bump: 14.0.0 to 15.0.0 (breaking: binary, config paths, data paths all renamed)
- Renamed tool from slopcop to slopctl across entire codebase
- Binary name: slopcop to slopctl
- Config path: ~/.config/slopcop/ to ~/.config/slopctl/
- Data path: ~/.local/share/slopcop/templates to ~/.local/share/slopctl/templates
- Template marker: SLOPCOP-TEMPLATE to SLOPCTL-TEMPLATE
- User-Agent header: slopcop to slopctl
- Default template source URL updated to heikopanjas/slopctl (pending GitHub repo rename)
- Updated all CLI help text, error messages, and user-facing strings
- Updated CI workflows (build.yml, release.yml) artifact names
- Updated README.md, ROADMAP.md, and templates/v5/AGENTS.md with new tool name

### 2026-04-18 (v14.0.0, rebrand to slopcop)

- MAJOR version bump: 13.3.0 to 14.0.0 (breaking: binary, config paths, data paths all renamed)
- Renamed tool from vibe-cop to slopcop across entire codebase
- Binary name: vibe-cop to slopcop
- Config path: ~/.config/vibe-cop/ to ~/.config/slopcop/
- Data path: ~/.local/share/vibe-cop/templates to ~/.local/share/slopcop/templates
- Template marker: VIBE-COP-TEMPLATE to SLOPCOP-TEMPLATE
- User-Agent header: vibe-cop to slopcop
- Default template source URL updated to heikopanjas/slopcop (pending GitHub repo rename)
- Updated all CLI help text, error messages, and user-facing strings
- Updated CI workflows (build.yml, release.yml) artifact names
- Updated README.md, ROADMAP.md, and templates/v5/AGENTS.md with new tool name

### 2026-04-10 (v13.3.0, merge --verbose token usage)

- Added `--verbose` (`-v`) flag to the `merge` command for token usage reporting
- New `ChatResponse` struct in `llm.rs` returning content, input/output token counts, and stop reason
- Updated `chat()`, `chat_openai_compatible()`, `chat_anthropic()` to return `ChatResponse` instead of `String`
- Token extraction: Anthropic `usage.input_tokens`/`usage.output_tokens`/`stop_reason`; OpenAI/Mistral `usage.prompt_tokens`/`usage.completion_tokens`/`choices[0].finish_reason`; Ollama `prompt_eval_count`/`eval_count`/`done_reason`
- Merge accumulates token counts across all files; prints summary with `--verbose`
- Detects `max_tokens`/`length` stop reasons and warns about truncated files
- Added `accumulate_usage()` and `format_number()` helpers with 5 new tests
- Version bump: 13.2.3 to 13.3.0 (MINOR - new CLI flag)

### 2026-04-10 (v13.2.3, merge writes to original by default)

- Changed `merge` default behavior: merged content now replaces the original file directly
- Previously, `merge` always wrote `.merged` sidecar files requiring manual review
- Added `--preview` flag to opt into the old sidecar behavior when manual review is desired
- Added HTTP timeouts to the LLM client: 30s connect, 5min read (prevents OS-level TCP timeout killing large requests)
- Updated README.md merge command documentation with examples and new `--preview`/`--list-models` flags
- Version bump: 13.2.2 to 13.2.3 (PATCH - behavioral fix)

### 2026-04-10 (v13.2.2, fix merge command ignoring skills)

- Fixed `merge` command not detecting changes in skill files (e.g. git-workflow)
- Root cause: `find_merge_candidates()` explicitly skipped `category == "skill"` entries, and `build_target_source_map()` never included skill files
- Removed skill exclusion from `find_merge_candidates()`; skills are now treated like any other tracked file
- Added skill file mapping to `build_target_source_map()`: walks local skill source directories for top-level, agent, and language skills and maps each file to its installed workspace target
- Uses `detect_all_installed_agents()` to cover multi-agent workspaces; top-level skills mapped to each agent's skill dir, falling back to cross-client dir when no agents detected
- Added `insert_skill_sources()` helper: resolves skill base dir from placeholder, iterates skill definitions, skips URL-based sources (not cached locally)
- Added `insert_skill_dir_recursive()` helper: recursively reads skill source directories and inserts file content into the target-source map
- Added 4 new tests: recursive dir mapping, subdirectory handling, URL skip, local skill inclusion
- Fixed merge ignoring untracked files (e.g. AGENTS.md customized before tracking, or skipped by init); merge now also checks files from the target-source map that exist on disk but are not in the FileTracker
- For untracked files, merge compares current file SHA against template SHA directly (no original_sha needed)
- Known limitation: ad-hoc CLI skills (`--skill user/repo`) have no template source in templates.yml, so they cannot be merge candidates
- Version bump: 13.2.1 to 13.2.2 (PATCH - bug fix)

### 2026-04-10 (v13.2.1, config CLI option rename)

- Replaced positional `<key> <value>` set syntax with `--add <key> <value>` (`-a`) flag
- Renamed `--unset` (`-u`) to `--remove` (`-r`) for consistency
- Updated `handle_config` function, CLI struct, dispatch, and inline help text
- Updated README.md config command documentation and examples
- Version bump: 13.2.0 to 13.2.1 (PATCH - CLI option rename)

### 2026-04-10 (v13.2.0, merge --list-models)

- Added `--list-models` (`-L`) flag to the `merge` command for querying available models from the selected LLM provider
- Added `Provider::models_endpoint()` returning the model listing URL per provider
  - OpenAI: `GET /v1/models` (Bearer auth, `data[].id`)
  - Anthropic: `GET /v1/models` (`x-api-key` + `anthropic-version` headers, `data[].id`)
  - Mistral: `GET /v1/models` (Bearer auth, `data[].id`)
  - Ollama: `GET /api/tags` (no auth, `models[].name`)
- Added `LlmClient::list_models()` with three parsing paths: OpenAI-compatible, Anthropic, and Ollama
- Added `TemplateManager::list_models()` encapsulating provider resolution and API call
- Output lists models alphabetically; the active default model is marked with `(default)`
- Added `test_provider_models_endpoint` unit test
- Version bump: 13.1.0 to 13.2.0 (MINOR - new CLI flag)

### 2026-04-10 (v13.1.0, AI-assisted merge command)

- Implemented `merge` command: LLM-assisted merge of customized workspace files with updated templates
- New `src/llm.rs`: LLM provider abstraction supporting OpenAI, Anthropic, Ollama, and Mistral
- Auto-detection of LLM provider from environment API key variables
  - Priority: CLI `--provider` > config `merge.provider` > env auto-detect > error
  - Checks `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `MISTRAL_API_KEY` in order
  - Ollama not auto-detected (requires no key, would always match)
  - `Provider` enum with `from_name()`, `default_model()`, `endpoint()`, API key env var lookup
  - `LlmClient` struct with `chat()` method; OpenAI-compatible path for OpenAI/Ollama/Mistral, dedicated Anthropic Messages API path
  - API keys read from environment variables (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `MISTRAL_API_KEY`); Ollama requires no key
  - Temperature fixed at 0.0 for deterministic merge output
- New `src/template_manager/merge.rs`: merge command logic
  - Finds merge candidates: tracked files that are both user-modified AND have updated template sources
  - Generates fresh AGENTS.md by re-merging base template with all fragments (principles, mission, languages, integration)
  - Builds target-to-source map from templates.yml for non-main files (agent, language, integration entries)
  - Writes `.merged` sidecar files; skips if sidecar already exists
  - Dry-run mode shows candidates without calling the LLM
- Extended `Config` with `merge.provider` and `merge.model` keys
  - New `MergeConfig` struct in `config.rs` with `provider` and `model` fields
  - Priority: CLI `--provider`/`--model` > config values > error (provider required)
- Added `resolve_target()` public method on `TemplateEngine` (exposes placeholder resolution for merge module)
- Wired merge dispatch in `main.rs`: passes CLI args to `TemplateManager::merge()`
- Added 21 new tests across `llm.rs`, `merge.rs`, and `config.rs`
- Version bump: 13.0.0 to 13.1.0 (MINOR - new feature)

### 2026-04-10 (v13.0.0, Codex modernization, CLI rename, merge skeleton)

- MAJOR version bump: 12.4.0 to 13.0.0 (breaking CLI rename, template changes)
- Renamed `install` command to `init` across CLI, source, README, and user-facing strings
- Removed stale Codex template files: `codex/CODEX.md` and `codex/prompts/init-session.md`
- Codex reads AGENTS.md natively; redirect file and prompt are no longer needed
- Codex agent entry in templates.yml is now empty (`codex: {}`)
- Added Session Protocol section to AGENTS.md template for agents that read it directly
- Added `merge` command skeleton with `--provider`, `--model`, `--dry-run` flags (not yet implemented)
- Updated README.md: migration guide v12-to-v13, removed Codex directory from repo tree, added merge command docs
- Updated ROADMAP.md with completed items and future considerations

### 2026-04-10 (v12.4.0, CLI rework: templates and status commands)

- Replaced `update` command with `templates` command that consolidates global template management
- `templates --update` downloads/updates global templates (replaces `slopctl update`)
- `templates --list` shows available agents, languages, and skills (replaces `slopctl list --global`)
- Both flags can be combined: `templates --update --list` updates then shows the catalog
- Running `slopctl templates` with neither flag prints an error with usage examples
- `--from` and `--dry-run` now require `--update` (enforced by clap)
- Renamed `list` command back to `status` (workspace-only; `--global` moved to `templates --list`)
- Made `list_global()` public on `TemplateManager` for use by the templates command path
- Updated all user-facing strings referencing `slopctl update` and `slopctl list` across codebase
- Updated README.md CLI docs and examples
- Version bump: 12.3.4 to 12.4.0 (MINOR - new commands, removed old commands)

### 2026-04-10 (docs update, CI badge and AGENTS.md placeholders)

- Added CI status badge to README.md linking to the Build and Test workflow on develop branch
- Updated README.md footer version from v12.2.0 to v12.3.4
- Filled in all placeholder sections in the project AGENTS.md with actual project information:
  - Mission Statement: describes slopctl purpose and supported agents
  - Technology Stack: Rust 2024, clap, reqwest, serde, GitHub Actions CI/CD, MIT license
  - Development Guidelines: debug builds, branch model, dry-run testing, module organization
  - Code Review: cargo fmt, clippy, and test before committing
  - Security: environment-only token access, template marker protection
  - Testing: in-file unit tests, CWD_LOCK mutex, cross-platform CI
  - Documentation: doc comments, cargo doc, README update policy, changelog location

### 2026-04-09 (v12.3.4, fix skill directories not downloaded during update)

- Fixed `download_templates_from_url` not downloading skill directories from the remote repository
- Root cause: download loops processed `files` entries for all sections but never iterated over `skills` entries
- Local-path skills (e.g. `skills/rust-coding-conventions`) were missing from the global template cache after `update`, causing "Skill source not found" errors at install time
- Added `collect_local_skill_sources()`: gathers deduplicated local-path skill sources from all config sections (top-level, agents, languages, shared); skips URL-based skills (fetched at install time)
- Added `download_skill_directory()`: uses GitHub Contents API to download a skill directory tree into the global cache, preserving directory structure
- Added `download_skill_entries()`: recursive helper for downloading nested skill directory contents
- Added `Default` derive to `AgentConfig`, `LanguageConfig`, `SharedConfig` for test ergonomics
- Added 5 unit tests: empty config, top-level skills, URL filtering, deduplication, all-sections collection
- Version bump: 12.3.3 to 12.3.4 (PATCH - bug fix)

### 2026-04-09 (v12.3.3, clippy collapsible-if fix)

- Collapsed nested `if let` into a single let-chain in `template_engine.rs` update() agent config block
- Resolves clippy `collapsible_if` warning using idiomatic Rust 2024 let-chain syntax
- Version bump: 12.3.2 to 12.3.3 (PATCH - lint fix)

### 2026-04-07 (v12.3.2, fix purge path dedup and skill discovery)

- Fixed `purge` and `remove --all` attempting to delete the same file twice when it appeared in both BoM (relative path) and FileTracker (absolute path)
- Root cause: BoM returns relative paths (e.g. `./.cursorrules`), FileTracker returns absolute paths; `sort()` + `dedup()` could not reconcile the two formats
- BoM-sourced paths are now canonicalized to absolute paths before collection in both `purge.rs` and `remove.rs` (`--agent` and `--all` branches)
- Added filesystem skill directory scanning to `purge` via `get_all_skill_search_dirs` + `collect_files_recursive`, matching the behavior already present in `list` (v12.2.1) and `remove --skill` (v11.6.0)
- Previously, manually placed or untracked skills survived `purge`; they are now discovered and removed
- Added 3 new purge tests: empty workspace dry-run, BoM/tracker deduplication, untracked skill discovery
- Consolidated CWD_LOCK mutex from per-module statics in purge and remove tests to a single shared static in `template_manager/mod.rs`, preventing test race conditions on `set_current_dir`
- Version bump: 12.3.1 to 12.3.2 (PATCH - bug fix)

### 2026-04-06 (v12.3.1, remove falls back to FileTracker)

- Made `remove --agent` and `remove --lang` fall back to FileTracker when the entry no longer exists in templates.yml
- Previously, removing an agent/language that was deleted from templates.yml after installation returned a hard error, orphaning installed files
- `remove --agent`: tries BoM first; if agent not found, queries FileTracker for category "agent" entries filtered by `path_belongs_to_agent`
- `remove --lang`: tries templates.yml first; if language not found, queries FileTracker for entries where `meta.lang` matches, excluding "main" and "skill" categories
- `remove --all`: now supplements BoM agent files with FileTracker-tracked agent entries, catching agents no longer in BoM
- Removed hard `require!(config_file.exists())` guards; BoM loading is now optional/graceful
- Renamed test `test_remove_lang_unknown_errors` to `test_remove_lang_unknown_no_error` (no longer an error)
- Added 3 new tests: agent fallback to tracker, lang fallback to tracker, lang fallback excludes main/skill
- Added CWD_LOCK mutex for test serialization (process-global `set_current_dir` safety)
- Version bump: 12.3.0 to 12.3.1 (PATCH - bug fix)

### 2026-04-06 (v12.3.0, validate agent and language before install)

- Added early validation in `TemplateEngine::update()` that rejects unknown agent/language names before any work begins
- Previously, unknown agent printed a soft warning and continued the install (main template, principles, integration still installed)
- Unknown language was caught by `resolve_language_files` but only after principles/mission had already been processed
- Both now fail immediately after loading templates.yml, listing available names in the error message
- Removed the unreachable soft-warning `else` branch for unknown agents
- Error format matches existing `remove --lang` pattern with newline-separated available list
- Added 4 new tests: unknown agent rejected, unknown language rejected, known agent accepted, known language accepted
- Version bump: 12.2.1 to 12.3.0 (MINOR - new validation behavior)

### 2026-04-06 (v12.2.1, filesystem skill detection in list)

- Enhanced `list` (workspace mode) to discover installed skills by scanning agent skill directories on disk
- Previously relied solely on FileTracker, missing manually placed or externally installed skills
- Uses `agent_defaults::get_all_skill_search_dirs` to find all skill directories for installed agents + cross-client dir
- Enumerates subdirectories in each skill dir; merges with FileTracker entries as fallback
- Added "No skills installed" message when no skills found (consistent with agents/language sections)
- Fixed `continue` guard in skill detection loop to use combined conditions per coding conventions
- Version bump: 12.2.0 to 12.2.1 (PATCH - improved skill detection)

### 2026-04-06 (v12.2.0, agent directories)

- Added `DirectoryEntry` struct with `target` field in `bom.rs`
- Added `directories: Vec<DirectoryEntry>` to `AgentConfig` for agent-declared workspace directories
- Agent directories created with `create_dir_all` during install
- Dry-run output now shows directories that would be created
- Updated `templates/v5/templates.yml`: cursor agent gets `directories` with `.cursor/plans`
- Added 3 new tests: DirectoryEntry serde, AgentConfig directories defaults and parsing
- Version bump: 12.1.1 to 12.2.0 (MINOR - new feature)

### 2026-04-06 (v12.1.1, fix workspace scoping in FileTracker)

- Fixed `list`, `purge`, `remove`, and `doctor` commands matching files from other workspaces when run from a parent directory (e.g. home)
- Root cause: `get_workspace_entries` used `Path::starts_with` prefix matching, so `/Users/me` matched entries from `/Users/me/projects/app/`
- Added `workspace: Option<String>` field to `FileMetadata` to record the exact workspace root at install time
- Changed `record_installation()` to accept a `workspace: &Path` parameter and store its canonicalized path
- Changed `get_workspace_entries()`, `get_workspace_entries_by_category()`, and `get_installed_language_for_workspace()` to exact-match on `meta.workspace` instead of `starts_with`
- Legacy entries without workspace field (`None`) are silently skipped; they get a workspace assigned on next `install` or `update`
- `workspace` field uses `serde(default, skip_serializing_if)` for backwards-compatible JSON serialization
- Added 2 new tests: parent dir exclusion and legacy entry handling
- Version bump: 12.1.0 to 12.1.1 (PATCH - bug fix)

### 2026-04-06 (v12.1.0, merge list and status commands)

- Removed `status` command; `list` now serves both roles
- `list` (default): shows workspace state (global templates, AGENTS.md, installed agents/language/skills, managed files with `-v`)
- `list --global` / `list -g`: shows available template catalog (agents, languages, skills from templates.yml)
- Added `--global` (`-g`) and `--verbose` (`-v`) flags to `List` command
- Enhanced `--global` view to show language/shared-group skill names inline under each language
- Deleted `src/template_manager/status.rs`; moved logic into `list.rs` split across `list_workspace()` and `list_global()` helpers
- Updated README.md references from `slopctl status` to `slopctl list`
- Version bump: 12.0.0 to 12.1.0 (MINOR - merged commands, new --global flag)

### 2026-04-06 (v12.0.0, template version V5)

- MAJOR version bump: 11.11.0 to 12.0.0 (template format version change)
- Bumped template version from 4 to 5
- Renamed `templates/v4` directory to `templates/v5`
- Updated default source URL, migration error message, and accepted version range (2..=5)
- Updated `default_version()` return value and all related tests
- Updated all V4/v4 references in README.md to V5/v5
- No migration path from V4 provided

### 2026-04-06 (v11.11.0, short CLI options)

- Added short option aliases to all CLI flags across every command
- install: `-l` (lang), `-a` (agent), `-m` (mission), `-s` (skill), `-f` (force), `-n` (dry-run)
- update: `-f` (from), `-n` (dry-run)
- purge: `-f` (force), `-n` (dry-run)
- remove: `-a` (agent), `-l` (lang), `-s` (skill), `-f` (force), `-n` (dry-run); `--all` stays long-only (dangerous operation)
- doctor: `-f` (fix), `-n` (dry-run), `-v` (verbose)
- status: `-v` (verbose)
- config: `-l` (list), `-u` (unset)
- Version bump: 11.10.0 to 11.11.0 (MINOR - new CLI ergonomics)

### 2026-04-06 (v11.10.0, status --verbose flag)

- Managed file list in `status` command is now hidden by default; shown only with `--verbose`
- Added `--verbose` flag to `Status` variant in `main.rs`
- Changed `status()` signature to accept `verbose: bool`
- Moved managed file collection and display into a `verbose`-gated block
- Separated agent detection from file collection to avoid dead writes when non-verbose
- Version bump: 11.9.0 to 11.10.0 (MINOR - new CLI option)

### 2026-04-03 (templates-to-skills migration)

- Converted all coding-convention files to skills to reduce AGENTS.md context pressure
- Created `templates/v4/skills/` with 10 skill directories: `rust-coding-conventions`, `c-coding-conventions`, `c++-coding-conventions`, `swift-coding-conventions`, `rust-build-commands`, `cmake-build-commands`, `swift-build-commands`, `make-build-commands`, `git-workflow`, `semantic-versioning`
- Removed all `$instructions` entries for coding-conventions and build-commands from `templates.yml`; replaced with `skills:` entries on their respective languages and shared groups
- For `git-workflow` and `semantic-versioning` (Tier 3): kept slim anchor fragments (`git-workflow-summary.md`, `semantic-versioning-summary.md`) as `$instructions`; added full-detail skills to top-level `skills:` section
- Added `make-build-commands` skill to top-level `skills:` section (was not previously in templates.yml)
- AGENTS.md template now receives no language convention blocks; agents load conventions on demand via the skill system
- Context window savings: ~81 KB from coding conventions alone removed from AGENTS.md per install

### 2026-04-02 (v11.9.0, language-to-language skill propagation)

- Changed `resolve_language_skills` to propagate skills from included *languages* in addition to shared groups
- Extracted `resolve_language_skills_inner` recursive helper with cycle detection (mirrors `resolve_language_files_inner`)
- A language that `includes` another language now inherits its skills depth-first; own skills always come last
- Updated test `test_resolve_language_skills_no_inherit_from_language` → `test_resolve_language_skills_inherit_from_language` to assert propagation
- Added `test_resolve_language_skills_multilevel_language_inherit` (3-level chain) and `test_resolve_language_skills_cycle_detection`
- Updated README.md and AGENTS.md to reflect new behaviour
- Version bump: 11.8.0 to 11.9.0 (MINOR - new skill propagation feature)

### 2026-04-02 (v11.8.0, remove --lang flag)

- Added `--lang <name>` option to the `remove` subcommand
- Resolves the language's full file list via `bom::resolve_language_files` (honours `includes` chains)
- Skips `$instructions` fragments (merged into AGENTS.md) and `$userprofile` paths (user-global)
- Validates that the given language name exists in templates.yml; reports available languages on error
- `--all` is now mutually exclusive with both `--agent` and `--lang`
- Made `BillOfMaterials::resolve_workspace_path` public for reuse in remove.rs
- Added 4 new tests: instructions/userprofile skipping, workspace path resolution, unknown lang error
- Version bump: 11.7.0 to 11.8.0 (MINOR - new flag)

### 2026-04-02 (v11.7.0, doctor command)

- Added `doctor` subcommand to check workspace for stale or broken managed files
- Detects three issue categories: missing files (tracker entry exists, file deleted), unmerged templates (main file still has TEMPLATE_MARKER), and modified files (SHA changed since install, informational)
- Added `--fix` flag: prunes stale FileTracker entries for missing files and strips TEMPLATE_MARKER from unmerged files
- Added `--dry-run` flag: shows what would be fixed without applying changes; works independently of `--fix`
- Created `src/template_manager/doctor.rs` with `DoctorIssue`, `IssueKind`, `collect_issues`, `fix_unmerged_template`, and `doctor()` on `TemplateManager`
- Added `Doctor { fix, dry_run }` variant to `Commands` enum in `main.rs` with dispatch arm
- Added 5 unit tests covering: marker stripping, content preservation, empty tracker, missing file detection, unmerged template detection
- Version bump: 11.6.1 to 11.7.0 (MINOR - new command)

### 2026-04-02 (v11.6.1, fix phantom skills in status)

- Fixed `status` reporting phantom skill names (e.g. `.agents`) from stale FileTracker entries whose files no longer exist on disk
- `status` now filters both skill name extraction and managed file listing by `path.exists()`
- Fixed `remove --skill <name>` to silently prune stale tracker entries (tracked but missing from disk) for the given skill name; previously stale entries were never cleaned up because `path.exists()` was false
- Stale entries are cleaned whether or not real files are also being removed: when there are no real files to delete, the stale entries are pruned directly; when there ARE real files, stale entries are pruned alongside them
- Version bump: 11.6.0 to 11.6.1 (PATCH - bug fixes)

### 2026-04-02 (v11.6.0, multi-agent skill remove)

- Changed `remove --skill <name>` to scan the filesystem in every installed agent's skill directory AND the cross-client `.agents/skills/` directory
- Previously only the FileTracker was consulted, missing untracked or manually placed skill files
- Added `resolve_placeholder_path()` free function to `agent_defaults.rs` (extracts logic from the private `TemplateEngine::resolve_placeholder` method)
- Added `get_all_skill_search_dirs(workspace, userprofile) -> Vec<PathBuf>` to `agent_defaults.rs`: returns agent skill dirs for all detected agents + cross-client dir, deduplicated
- Added `collect_files_recursive(dir, files)` to `utils.rs` and exported from `lib.rs`
- Updated `remove.rs` skill block: for each skill name, scans `<search_dir>/<skill_name>/` on disk in all candidate dirs; falls back to FileTracker sweep for any tracked files outside standard dirs; deduplicates before removal
- Added 7 new tests: `resolve_placeholder_path` (workspace, userprofile, literal), `get_all_skill_search_dirs` (no agents, with agent), `collect_files_recursive` (flat, nested)
- Version bump: 11.5.0 to 11.6.0 (MINOR - new multi-agent skill removal)

### 2026-04-02 (v11.5.0, multi-agent skill install)

- Changed `install --skill` (without `--agent`) to detect all installed agents in the workspace
- Skills are now installed into each detected agent's skill directory (e.g. `.cursor/skills/`, `.claude/skills/`)
- Falls back to cross-client `.agents/skills/` only when no agents are detected
- Added `detect_all_installed_agents()` to `agent_defaults.rs`; returns all agents whose instruction files exist (vs. `detect_installed_agent` which returns only the first)
- Updated `install_skills_only()` in `template_engine.rs` to iterate over all detected agent skill dirs
- Updated skill-only log message in `main.rs` from "to cross-client directory" to generic "Installing skills"
- Added 3 new tests: `test_detect_all_installed_agents_none`, `_single`, `_multiple`
- Version bump: 11.4.0 to 11.5.0 (MINOR - new multi-agent skill install behavior)

### 2026-03-26 (v11.4.0, shared group skills propagation)

- Introduced `SharedConfig` struct in `bom.rs` with `files` and `skills` fields
- Changed `TemplateConfig.shared` from `HashMap<String, Vec<FileMapping>>` to `HashMap<String, SharedConfig>`
- Skills defined on shared groups propagate to including languages via `includes`
- Added `resolve_language_skills()` function: collects language own skills + shared group skills
- Skills from included *languages* are still NOT propagated (only shared groups)
- Updated `template_engine.rs` to use `resolve_language_skills` for language skill install
- Updated `download_manager.rs` shared download loop for new `SharedConfig` format
- Updated `list.rs` to use `resolve_language_skills` for accurate skill counts
- Updated `templates/v4/templates.yml` shared section to use `files:` key
- Added `make_shared()` test helper in `bom.rs`
- Added tests: `SharedConfig` serde, `resolve_language_skills` (own, shared, combined, no-inherit, not-found)
- Version bump: 11.3.0 to 11.4.0 (MINOR - shared skills feature)

### 2026-03-26 (v11.3.0, V4 template format with agent/language skills)

- Bumped template version from 3 to 4 (V4 format)
- Renamed `templates/v3` directory to `templates/v4`; updated default source URL
- Added `skills: Vec<SkillDefinition>` to `LanguageConfig` for language-associated skills
- Changed `AgentConfig.skills` from `Vec<FileMapping>` to `Vec<SkillDefinition>` (name+source instead of source+target)
- Agent skills install to agent-specific directory (e.g. `.cursor/skills/`)
- Language skills install to cross-client `.agents/skills/` directory; NOT inherited via `includes`
- Top-level and ad-hoc skills continue using existing logic (agent dir if agent specified, cross-client otherwise)
- Removed agent skills from `BillOfMaterials` file chain (skills tracked via `FileTracker` instead)
- Removed agent skills from `download_templates_from_url` (skills resolved at install time, not during update)
- Updated `list` command to show language skill counts alongside agent skill counts
- Updated version match in `update.rs` to accept `2..=4`
- Added `make_lang()` test helper in `bom.rs` for concise `LanguageConfig` construction
- Added tests for `LanguageConfig` skills serde, `AgentConfig` skills as `SkillDefinition`, and full V4 round-trip
- Updated all version references from 3 to 4 across tests and source
- Version bump: 11.2.0 to 11.3.0 (MINOR - V4 template format)

### 2026-03-26 (v11.2.0, independent skill installation)

- Made `--skill` independent from `--lang` and `--agent` in the `install` command
- `--skill` alone now installs skills without requiring global templates, AGENTS.md, or an agent
- Skills installed without `--agent` go to the cross-client `$workspace/.agents/skills/` directory per the agentskills.io specification
- Skills installed with `--agent` continue using the agent-specific path (e.g. `.cursor/skills/`)
- When `--skill` is used with `--lang` (no agent), skills also use the cross-client path
- Added `CROSS_CLIENT_SKILL_DIR` constant in `agent_defaults.rs`
- Added `install_skills_only()` method to `TemplateEngine` for standalone skill installation
- Added `install_skills()` method to `TemplateManager` for skill-only routing
- Refactored `install_skills()` to accept `skill_base_dir` directly instead of deriving from agent name (DRY)
- Refactored `copy_files_with_tracking()` to accept `template_version: u32` instead of `&TemplateContext`
- Extracted `resolve_adhoc_skills()` helper to eliminate duplication between `update()` and `install_skills_only()`
- Updated `main.rs` to route skill-only mode directly, skipping template download
- Added 8 new tests covering cross-client dir, resolve_adhoc_skills, and install_skills
- Version bump: 11.1.1 to 11.2.0 (MINOR - independent skill install feature)

### 2026-03-21 (Windows/PowerShell guidelines)

- Added "Windows / PowerShell Guidelines" section to AGENTS.md
- Covers shell syntax (no bash heredocs, use PowerShell here-strings or multi -m flags)
- Covers path handling (drive letters required for absolute, cfg-gated test assertions)
- Covers line ending awareness (CRLF vs LF, .gitattributes)
- Prevents agents from attempting bash-only syntax in PowerShell terminals

### 2026-03-21 (v11.1.1, fix Windows CI test failure)

- Fixed `test_resolve_local_skill_path_absolute` failing on Windows CI
- Unix-style `/opt/skills/my-skill` is not absolute on Windows (no drive letter), causing path resolution to prepend cwd
- Test now uses `#[cfg(windows)]` / `#[cfg(not(windows))]` with platform-appropriate absolute paths
- Version bump: 11.1.0 to 11.1.1 (PATCH - test fix)

### 2026-03-21 (v11.1.0, local ad-hoc skill installation)

- Added support for installing skills from local filesystem paths via `--skill`
- Previously `--skill` only accepted GitHub URLs and `user/repo` shorthand
- Now also accepts absolute paths (`/path/to/skill`), relative paths (`./skill`, `../skill`), and home-relative paths (`~/skills/my-skill`)
- Added `is_local_path()` to detect filesystem path syntax before GitHub shorthand expansion
- Added `resolve_local_skill_path()` to expand `~`, resolve relative paths against cwd
- In `install_skills()`, absolute source paths are used directly instead of joining with config_dir
- Updated CLI help text and `UpdateOptions` doc comment
- Added 10 unit tests covering path detection, resolution, and edge cases
- Version bump: 11.0.2 to 11.1.0 (MINOR - new feature)

### 2026-03-20 (v11.0.2, cross-section duplicate target detection)

- Added `validate_no_duplicate_targets()` in `template_engine.rs` to catch cross-section conflicts
- Previously, if two sections (e.g. language + integration) targeted the same workspace file, the last one silently overwrote the first
- Now returns a clear error naming both sources and the conflicting target path
- Extracted as standalone public function for testability
- Added 4 unit tests covering empty, unique, duplicate, and same-source-different-target cases
- Version bump: 11.0.1 to 11.0.2 (PATCH - defensive validation)

### 2026-03-20 (v11.0.1, fix shared template download)

- Fixed `download_templates_from_url` in `download_manager.rs` skipping `shared` section of templates.yml
- Shared file groups (e.g. cmake files used by C and C++ via `includes`) were never downloaded from remote
- This caused `resolve_language_files` to silently skip shared files during install (source not found on disk)
- Added download loop for `config.shared` values before the language download loop
- Version bump: 11.0.0 to 11.0.1 (PATCH - bug fix)

### 2026-03-19 (v11.0.0, rebrand to slopctl)

- MAJOR version bump: 10.0.0 to 11.0.0 (breaking: binary, config paths, data paths all renamed)
- Renamed tool from regulator to slopctl across entire codebase
- Binary name: `regulator` to `slopctl`
- Config path: `~/.config/regulator/` to `~/.config/slopctl/`
- Data path: `~/.local/share/regulator/` to `~/.local/share/slopctl/`
- Template marker: `REGULATOR-TEMPLATE` to `VIBE-COP-TEMPLATE`
- User-Agent header: `regulator` to `slopctl`
- Updated all CLI help text, error messages, and user-facing strings
- Updated CI workflows (build.yml, release.yml) artifact names
- Updated README.md with new tool name
- Man page renamed to slopctl.1

### 2026-03-13 (v10.0.0, rebrand to regulator)

- MAJOR version bump: 9.1.0 to 10.0.0 (breaking: binary, config paths, data paths all renamed)
- Renamed tool from vibe-check to regulator across entire codebase
- Binary name: `vibe-check` to `regulator`
- Config path: `~/.config/vibe-check/` to `~/.config/regulator/`
- Data path: `~/.local/share/vibe-check/` to `~/.local/share/regulator/`
- Template marker: `VIBE-CHECK-TEMPLATE` to `REGULATOR-TEMPLATE`
- User-Agent header: `vibe-check` to `regulator`
- Updated all CLI help text, error messages, and user-facing strings
- Updated CI workflows (build.yml, release.yml) artifact names
- Updated README.md with new tool name
- GitHub repo URL unchanged (rename pending); TODO markers left at URL references
- Template examples in rust-coding-conventions.md made generic (my-app)
- Man page renamed to regulator.1

### 2026-03-07 (v9.1.0, skill-aware subcommands)

- Upgraded status, purge, remove, and list commands to handle all skill sources correctly
- Previously only BoM-defined agent skills (templates.yml) were visible; top-level and ad-hoc skills were missed
- Added `FileTracker::get_workspace_entries()` and `get_workspace_entries_by_category()` query methods
- **status**: uses FileTracker to show all installed skills grouped by name (replaces SKILL.md path heuristic)
- **purge**: merges FileTracker entries into file collection so ad-hoc and top-level skills are also purged
- **remove**: added `--skill <name>` repeatable flag for targeted skill removal
- **remove**: `--agent` now also removes ad-hoc skill files under that agent's skill directory
- **remove**: `--all` now removes all tracked skill files in the workspace
- **list**: shows ad-hoc installed skills from FileTracker marked as "(ad-hoc)"
- Extracted shared `extract_skill_name_from_path()` helper in `template_manager/mod.rs` (DRY)
- Added `path_belongs_to_agent()` helper in `remove.rs` for agent-specific skill matching
- Added 13 new tests covering FileTracker queries, skill name extraction, and agent path matching
- Version bump: 9.0.4 to 9.1.0 (MINOR - new CLI flag, new FileTracker API)

### 2026-03-07 (v9.0.4, reduce GitHub API calls in skill install)

- Eliminated redundant `list_directory_contents` API calls during GitHub skill installation
- `discover_skills()` now carries pre-fetched directory entries in `DiscoveredSkill.entries`
- Added `download_directory_from_entries()` to accept pre-fetched entries, skipping re-listing
- Extracted shared `download_entries()` helper used by both download functions (DRY)
- `install_skills()` passes discovery entries to download phase instead of re-fetching
- Saves N GitHub API calls per install (one per discovered skill), reducing rate-limit pressure
- Version bump: 9.0.3 to 9.0.4 (PATCH - performance fix)

### 2026-03-07 (v9.0.3, fix GitHub skill installation)

- Fixed GitHub skill installation failing for repos without standardized directory structure
- Added `discover_skills()` to `github.rs`: recursively scans for SKILL.md to find skills in repos
- Added `download_directory_recursive()` to `github.rs`: downloads all files including subdirectories
- Added `GitHubUrl::child()` and `GitHubUrl::skill_name()` helper methods
- Fixed `skill_name_from_url` bug: bare `user/repo` shorthand returned branch name instead of repo name
- Reworked `install_skills` in `template_engine.rs` to use discovery + recursive download
- Local skill sources now also copied recursively (supports `scripts/`, `references/`, `assets/` subdirs)
- Added `collect_local_skill_files()` helper for recursive local skill collection
- Added tests for `skill_name`, `child`, and `skill_name_from_url` bare-repo cases
- Version bump: 9.0.2 to 9.0.3 (PATCH - bug fix)

### 2026-02-25 (anyhow migration)

- Migrated error handling from custom `Result<T>` type alias (`Box<dyn Error>`) to `anyhow` crate
- `lib.rs` now re-exports `pub use anyhow::Result;` instead of defining type alias
- Replaced all `Err(format!(...).into())` with `Err(anyhow!(...))`
- Replaced all `Err("literal".into())` with `Err(anyhow!(...))`
- Updated `.ok_or()` patterns for anyhow compatibility
- Updated `file_tracker.rs` signatures from `Box<dyn Error>` to anyhow
- Updated all test return types to `anyhow::Result`
- Fixed config test race condition with static Mutex
- Retrofitted `require!` macro at function-top preconditions across codebase
- Updated AGENTS.md error handling section to reflect anyhow patterns

### 2026-02-24 (require! macro)

- Added `require!(condition, return_expr)` precondition macro in `lib.rs`
- Returns expression when condition is false; works with `Result`, `Option`, and bare values
- Added unit tests for all three return type variants
- Documented convention in AGENTS.md error handling section

### 2026-02-24 (v9.0.2, coding conventions)

- Added "Loop Flow Control" coding convention: avoid `continue` guards, prefer combined conditions
- Added "No Option-wrapped collections" convention: use `Vec<T>` / `HashMap<K,V>` with `serde(default)` instead of `Option<Vec<T>>` / `Option<HashMap<K,V>>`
- Added convention: expose internal `Vec<T>` as `&[T]` slice, not `&Vec<T>`
- Replaced all `.unwrap()` with `?` operator across tests and library code
- Converted all `Option<Vec<T>>` and `Option<HashMap<K,V>>` struct fields to plain collections
- Changed `get_agent_files` return type from `Option<&Vec<PathBuf>>` to `Option<&[PathBuf]>`
- Eliminated all `continue` guard patterns in loop bodies
- Simplified consumers: removed `if let Some(...)` wrappers, used `.chain()` and `if/else if/else`
- Applied `cargo fmt` formatting fixes
- Version bump: 9.0.1 to 9.0.2 (PATCH - conventions and internal refactor)

### 2026-02-24 (v9.0.1)

- Decoupled `--lang` and `--agent` CLI flags: each now operates independently
- Removed `--no-lang` flag (redundant: omitting `--lang` has the same effect)
- Changed `UpdateOptions.lang` from `&str` to `Option<&str>`; removed `no_lang: bool` field
- Removed auto-resolution of language when only `--agent` is specified
- `--agent cursor` alone now installs only agent files; `--lang rust` alone installs only language files
- Simplified `template_manager/update.rs`: removed lang resolution block, pass options through
- Simplified CLI message branching in `main.rs`
- Version bump: 9.0.0 to 9.0.1 (PATCH - behavioral refinement)

### 2026-02-24 (v9.0.0, post-release)

- Added duplicate disk-file target validation in `resolve_language_files()`
- Two entries targeting the same workspace file now produce a clear error
- Entries targeting `$instructions` (AGENTS.md fragments) are exempt since multiple fragments are expected

### 2026-02-24 (v9.0.0)

- MAJOR version bump: 8.0.0 to 9.0.0 (V1 removed, V3 template format)
- Removed V1 template engine and all V1 templates (deprecated since v7.0.0)
- Deleted `src/template_engine_v1.rs` and entire `templates/v1/` directory (39 files)
- Introduced V3 template format: `shared` file groups and `includes` directive on languages
- New `shared` section in templates.yml for reusable file groups (e.g. cmake files shared by C and C++)
- New `includes` field on `LanguageConfig`: compose shared groups or extend other languages
- Recursive include resolution with cycle detection via `resolve_language_files()` in `bom.rs`
- Merged `template_engine_v2.rs` into `template_engine.rs`: dissolved `TemplateEngine` trait into struct
- Single `TemplateEngine` struct replaces the old trait + `TemplateEngineV2` struct
- Default template version changed from 2 to 3
- V2 templates remain backward-compatible (V3 is a superset)
- Updated `list` command to show includes annotations on composed languages
- DRY: cmake-build-commands.md and cmake-git-ignore.txt now defined once in shared section

### 2026-02-24 (v8.0.0)

- MAJOR version bump: 7.0.0 to 8.0.0 (breaking CLI change)
- Renamed `init` command to `install` for clearer semantics
- Added `--skill` repeatable CLI flag for ad-hoc GitHub skill installation
- Supports `user/repo` shorthand and full GitHub URLs
- Added GitHub URL support in templates.yml `source` fields (full URLs only, no shorthand)
- New `src/agent_defaults.rs`: single source of truth for agent paths (instructions, prompts, skills)
- New `src/github.rs`: GitHub API integration (Contents API, URL parsing, shorthand expansion)
- New top-level `skills` section in templates.yml for agent-agnostic skills
- Added `SkillDefinition` struct to `bom.rs` and `skills` field to `TemplateConfig`
- Skills downloaded on-the-fly during `install` (no local cache)
- Automatic agent detection via `detect_installed_agent()` when `--agent` not specified
- Moved `tempfile` from dev-dependencies to runtime dependency
- Updated all user-facing messages from `init` to `install`
- DRY refactoring: eliminated duplicate `download_file` and `parse_github_url` from `download_manager.rs` (now uses `github.rs`)
- DRY refactoring: collapsed repeated agent instructions/prompts/skills resolve-and-copy pattern into single loop
- Removed dead code: `github::download_directory()` (install_skills handles it directly)
- Added `skills` field to `UpdateOptions` and refactored all `update()` methods to accept `&UpdateOptions` instead of 7-8 individual parameters
- Removed `#[allow(clippy::too_many_arguments)]` suppressions
- Added DRY principle to Rust coding conventions in AGENTS.md

### 2026-02-17 (evening, v7.0.0)

- MAJOR version bump: 6.6.0 to 7.0.0
- Switched default template version from 1 to 2 (agents.md standard)
- V1 deprecation warning updated: no longer references v7.0.0, says future release
- This was planned since v6.2.0 (2026-01-24)

### 2026-02-17 (evening)

- Added Agent Skills infrastructure to V2 template engine (agentskills.io spec)
- New `skills` field in `AgentConfig` alongside `instructions` and `prompts`
- Skills are agent-specific: defined per-agent in templates.yml, installed to agent-specific locations
- Download, install, track, list, and status commands all support skills
- Skill files tracked with "skill" category in file tracker
- Infrastructure only: no pre-built skills ship yet; users can add their own
- Version bump: 6.5.7 to 6.6.0 (MINOR - new feature)

### 2026-02-17

- Added CLAUDE.md instruction file to V2 templates (references AGENTS.md)
- V2 engine now processes agent `instructions` alongside `prompts`
- Updated V2 templates.yml with claude instructions section
- Fixed misleading comments claiming V2 has no agents section
- Version bump: 6.5.5 to 6.5.6 (PATCH - bug fix, missing CLAUDE.md in V2)
- Added instruction files for all V2 agents: copilot (.github/copilot-instructions.md), cursor (.cursorrules), codex (CODEX.md)
- All instruction files redirect to AGENTS.md as single source of truth
- Version bump: 6.5.6 to 6.5.7 (PATCH - add remaining agent instruction files)

### 2026-02-16

- Introduced `UpdateOptions` struct in `template_engine.rs` to aggregate CLI parameters
- Introduced `TemplateContext` struct to aggregate source, target, and fragments
- Reduced `handle_main_template` from 11 to 6 params, `merge_fragments` from 6 to 3 params
- `copy_files_with_tracking` reduced from 8 to 5 params, `show_dry_run_files` uses both new structs
- v1/v2 engines construct both structs in `update()` and pass through
- Renamed `config_version` to `template_version` and moved into `TemplateContext`
- `handle_main_template` reduced from 6 to 5 params (version now in context)
- `copy_files_with_tracking` param renamed from `config_version` to `template_version`
- Made `TemplateContext` non-optional: fail early if `config.main` missing
- `show_dry_run_files` takes `&TemplateContext` instead of `Option<&TemplateContext>`
- `copy_files_with_tracking` takes `&TemplateContext` instead of `template_version: u32`
- Removed dead `files_to_copy.is_empty() && main_template.is_none()` early return
- Split `template_manager.rs` (713 lines) into directory module with per-command files
- `src/template_manager/mod.rs` holds struct, constructor, and helpers (~100 lines)
- Commands extracted to `update.rs`, `purge.rs`, `remove.rs`, `status.rs`, `list.rs`
- Changed `config_dir` visibility to `pub(crate)` for submodule access
- Version bump: 6.5.0 to 6.5.5 (PATCH - internal refactor, no public API change)
- Fixed `get_installed_language_for_workspace` failing on Windows CI (path separator mismatch)

### 2026-02-15 (evening)

- Major DRY refactoring across the codebase to eliminate 11 code duplication violations
- Introduced `TemplateEngine` trait in new `template_engine.rs` with shared default implementations
- Extracted `load_template_config` and `is_file_customized` as free functions (were triplicated across v1, v2, template_manager)
- Moved `resolve_placeholder`, `merge_fragments`, `show_dry_run_files`, `handle_main_template`, `copy_files_with_tracking`, `show_skipped_files_summary` into trait default methods
- Slimmed `template_engine_v1.rs` and `template_engine_v2.rs` to orchestration-only (removed ~300 duplicate lines)
- Extracted `DEFAULT_SOURCE_URL` const, `resolve_source()`, and `download_with_fallback()` helpers in `main.rs`
- Extracted `resolve_absolute_path()` helper in `file_tracker.rs` (was repeated 5 times)
- Reused `download_entry` closure in `download_manager.rs` for agent files
- Removed redundant `get_template_version()` from `template_manager.rs`
- Version bump: 6.4.2 to 6.5.0 (MINOR - new TemplateEngine trait, internal refactor)
- Fixed `resolve_placeholder` producing mixed path separators on Windows; use `Path::join()` instead of string replace
- Use `Path::starts_with()` instead of string-based prefix check for cross-platform correctness
- Added Rust coding convention: use `Path::starts_with()` for path comparison, not string prefix
- Version bump: 6.4.0 → 6.4.2 (PATCH - bug fixes)

### 2026-02-15

- Added `--no-lang` option to skip language-specific setup (AGENTS.md + agent prompts only, no coding-conventions)
- Use for language-independent setup: `slopctl init --no-lang` or `--no-lang --agent cursor`
- Mutually exclusive with `--lang`; valid with `--agent` for agent prompts without language fragments
- Made `--lang` and `--agent` optional; user must specify at least one of --lang, --agent, or --no-lang
- When only `--agent` specified: prefers existing installation language (e.g. switch Cursor to Claude, keep Rust)
- Fallback: first available language from templates.yml (fresh init with agent only)
- Version bump: 6.3.0 → 6.4.0 (MINOR - new features)
- V1 templates still require both (error if only one specified)
- Version bump: 6.2.0 → 6.3.0 (MINOR - new CLI behavior)

### 2026-01-24

- Added `--mission` option to `init` command for custom mission statements
- Supports inline text or file input via `@filename` syntax (e.g., `--mission @mission.md`)
- Custom mission overrides default template mission statement in AGENTS.md
- Implemented in both v1 and v2 template engines
- Version bump: 6.1.1 → 6.2.0 (MINOR - new feature)
- **Done in v7.0.0:** Switched default template version from 1 to 2 (see `default_version()` in `src/bom.rs`)

### 2025-12-28

- Fixed Swift format template JSON formatting and typos
- Corrected indentation issues on `respectsExistingLineBreaks` and `ValidateDocumentationComments` properties
- Fixed typo: removed erroneous colon from `NeverUseImplicitlyUnwrappedOptionals` property name
- Applied fixes to both v1 and v2 template versions
- Version bump: 6.1.0 → 6.1.1 (PATCH - bug fix)

### 2025-12-23

- Fixed gitattributes line ending conflict with Rust formatting
- Enforced LF line endings for Rust source files (*.rs) in .gitattributes to match rustfmt configuration (newline_style = "Unix")
- Updated both v1 and v2 template versions to prevent future conflicts

### 2025-10-05

- Initial AGENTS.md setup
- Established core coding standards and conventions
- Created agent-specific reference files
- Defined repository structure and governance principles
