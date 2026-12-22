# slopctl Roadmap

**Last updated:** 2026-12-22 (v27.0.0)

The single list of planned and open work for slopctl. Each item names where
its detail lives, so this file stays short: behavior issues are specified in
[SPEC.md](SPEC.md), and shipped work is recorded newest first in
[UPDATES.md](../UPDATES.md). The roadmap never duplicates that history. When
an item ships, remove it here and let the log tell the story.

Tracks are listed in the order they should be worked. Within a track, items
can usually ship alone. Track and item numbers stay fixed when an item is
removed, because `UPDATES.md` and `AGENTS.md` refer to them.

---

## 2. Behavior fixes from the spec

Detail: [SPEC.md, section 11](SPEC.md#11-issue-register) holds every issue
with severity, analysis and fix direction; [section 10](SPEC.md#10-target-model)
describes the model they converge on. Resolved issues stay in the spec and
are not listed here.

### 2.6 Remaining P2

None. SPEC-02, 03, 04, 07, 08, 09, 13, 28, 29, 33, 35, 37, 41, 42, 43, 44, 45, 47, 49, 50 and 51 were resolved in v25.0.0.

## 4. Deterministic sync and the retirement of `merge`

Detail: [MERGE-RETIREMENT-PLAN.md](MERGE-RETIREMENT-PLAN.md) holds the
design, the decisions and a todo list per phase. Worked before track 3.
Items 4.1 to 4.5 shipped in v26.2.0 to v27.0.0.

- **4.6** Retirement warnings become errors (phase 6, v28.0.0), once the
  27.x line has been in use and the soft retirement has been judged

## 3. Feature decisions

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
released changes. The most recent roadmap items to ship were the seven
refactoring phases of [REFACTOR-PLAN.md](REFACTOR-PLAN.md) (former track 1,
v23.4.10 to v23.6.0) and the removal of installs into the home directory
(item 3.1, v24.0.0), item 2.1, one definition of installed (SPEC-31,
SPEC-38, SPEC-19 and SPEC-46, v24.0.1 to v25.0.0), item 2.2, skill
placement as reconciliation (SPEC-20, 21, 23, 24 and 27, v25.0.0), and item
2.3, URL skills and identity (SPEC-05, 06 and 26, v25.0.0), and item 2.4,
AGENTS.md and protected files (SPEC-15, 16, 17 and 36, v25.0.0), and item
2.5, the remaining P1 issues (SPEC-01, 14, 34 and 40; SPEC-12 closed as
superseded, v25.0.0), and item 3.2, the third-party license manifest
attached to every release (v25.0.1), and the `doctor` check deferred since
v22.5.0, which reports provided files whose tracker entry lacks an owner
(v25.1.0), and items 4.1 to 4.5, deterministic AGENTS.md and changelog
header sync, `slopctl diff` and the retirement of `merge`, `doctor --smart`
and the model catalog (SPEC-52, v26.2.0 to v27.0.0).
