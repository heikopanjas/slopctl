---
name: github-workflow
description: Use for all GitHub interactions through the GitHub CLI (gh), including repository setup, pull requests, merges, Actions checks, tags, releases and authentication failures. Use when creating, adapting or reviewing branch-based GitHub Actions builds and automatic releases in any language.
license: MIT
metadata:
  author: Heiko Panjas
  version: "1.0"
---

# GitHub Workflow

## Use gh exclusively

- Use `gh` for every GitHub read and write, including calls from release scripts.
  Prefer dedicated commands. For missing operations use `gh api` (REST or GraphQL).
  Never switch to a connector, browser, SDK, raw HTTP client or direct Git remote
  command. If `gh` cannot perform the operation, report the limitation.
- Keep local inspection, diffs, staging and commits in Git. Follow the project's
  `git-workflow` skill and authorization rules. A setup or review request alone
  does not authorize publishing, merging, deleting releases or changing settings.
- Verify the active account, host and target, especially with forks or multiple
  remotes. Set `repo` to the confirmed `OWNER/REPO`. For Enterprise, select the
  correct host with `GH_HOST` and check which Actions features it supports.
  Adapt variable expansion and quoting in the CLI examples to the runner's shell.

```sh
gh auth status --active --hostname "${GH_HOST:-github.com}"
gh repo view "$repo" --json nameWithOwner,defaultBranchRef,viewerPermission,url
```

If authentication fails, identify the account and credential source without
printing secrets. A GitHub CLI OAuth token may need the `workflow` scope to
merge changes under `.github/workflows/`, even for an admin with green checks.
For a confirmed missing scope, use `gh auth refresh -h github.com -s workflow`
with authorization and recheck access. Adapt the host as needed. Environment
tokens, fine-grained PATs and Actions tokens have separate permissions. Refreshing
stored OAuth credentials cannot repair those. Never bypass a rejection by changing
merge methods, using admin overrides or pushing directly to the base branch.

## Set up or adapt CI

Use these defaults for new setups. Preserve explicit project requirements when
adapting existing pipelines. For an operational request, go directly to the
relevant PR, run or release checks below.

1. Read the repository instructions, documentation, existing workflows and task
   definitions. Use `gh` for remote inspection. Identify trusted branches, tag
   owners and required checks. Preserve unrelated workflows and check names.
   Avoid a second publisher for the same tags.
2. For each releasable component, identify its working directory, supported
   environments, setup commands, checks, version source and expected outputs.
   Reuse the repository's commands and relevant local skills. A repository
   can use several languages or have no build step. Choose tools from repository
   evidence. Add a matrix only for variations the project supports.
3. Keep branch selection, tagging and retention independent of the build tools.
   Pass the tested version and any release files to the publisher. Use existing
   automation tools for offline-testable release logic. Document the required
   permissions, triggers, inputs, retention and retries. Follow local versioning
   and changelog conventions.

### Workflow boundaries

- `.github/workflows/build.yml` is the entry point. Filter both `push` and
  `pull_request` to `branches: [main, develop, 'feature/**']`. PR filters match
  the **base**. Exclude deleted refs. Tags and manual tagging play no part.
  Default to `contents: read` and disable persisted checkout credentials.
- Call `quality.yml` via `workflow_call` for the project's checks. Run any
  setup, build and test commands in their required order. Use `fail-fast: false`
  for independent matrix jobs. Gate publication on all required checks.
- If the release includes files, create each shared output once. Upload the
  tested files as uniquely named artifacts with distinct filenames across
  components and targets. Fail on missing outputs and support reruns.
- For a tag and notes only, call the release workflow directly after checks.
  Skip artifact upload and download only when the expected file list is empty.
- Call `release.yml` via `workflow_call` only after **all** required jobs pass.
  Apply the following guard to the caller job and the called publish job.
  Validate the branch again case-sensitively in the publisher.

```yaml
if: >-
  github.event_name == 'push' && !github.event.deleted &&
  github.ref_type == 'branch' &&
  (github.ref == 'refs/heads/main' || github.ref == 'refs/heads/develop' ||
   startsWith(github.ref, 'refs/heads/feature/'))
```

- Grant `contents: write` only to that call and publish job. Use a runner with
  `gh` and expose `GH_TOKEN: ${{ github.token }}` only to the publisher.
  Ensure pushers to publishing branches are trusted to modify publishing code.
  If they are not, keep publication disabled there until a trusted path exists.
  Never execute PR code with release credentials. Pass refs as data through
  environment variables and quoted arguments, never as inline shell source.
- Serialize publishing per branch with `concurrency.group: publish-${{ github.ref }}`.
  Queue pending publishes where supported (`queue: max`). Avoid cancelling stable
  publishes. Handle out-of-order completion even when jobs are serialized.
- When files are expected, download only this run's release artifacts. Check
  for duplicate filenames before flattening. Verify completeness, nonzero
  sizes and any embedded versions. Publish without rebuilding or executing them.

### Release policy

Resolve `X.Y.Z` from the project's authoritative version source at the tested
commit. If no version source is defined, ask which to use before publishing.
Use the caller's `github.run_number` for `N`, unchanged across attempts.
CI never bumps or commits the version. Each new stable commit needs a fresh
version. The defaults below assume one release stream. For independently
versioned components, preserve distinct tag prefixes and scope ownership
markers and retention to each component. GitHub Latest is repository-wide.

| Push branch | Tag | Release | Keep |
| --- | --- | --- | --- |
| `main` | `vX.Y.Z` | Stable | All |
| `develop` | `vX.Y.Z-develop.N` | Prerelease | Newest five across versions |
| `feature/**` | `vX.Y.Z-feature.<slug>.N` | Prerelease | Newest one per exact branch |

Lowercase the entire suffix after `feature/`, replace runs outside `[a-z0-9-]`
with a hyphen, limit to 80 characters, trim edge hyphens and fall back to
`branch`. Slugs can collide. Start the notes with a project-specific automation
marker containing the encoded **original full branch name**. Record the full
tested SHA. Include usage or installation instructions pinned to the tag
when applicable.

1. Read every page with `gh api "repos/$repo/releases?per_page=100" --paginate --slurp`.
   Flatten the pages. Match exact tag syntax, marker, original branch and release
   type. Exclude drafts. Sort prereleases by **numeric** run number. Skip late
   builds outside the retention window.
2. Check for an existing release and exact tag ref. With
   `gh api "repos/$repo/git/matching-refs/tags/$tag"`, compare the complete
   `refs/tags/$tag`. Resolve annotated tags to commits. Treat API errors as
   errors. Allow a retry of a complete managed release at the same SHA to
   resume cleanup. Stop on a conflict, partial upload, draft or orphaned tag.
   Never overwrite assets or move tags.
3. For a new tag, use `gh release create "$tag" --repo "$repo" --target "$sha"`
   with `--notes-file` and any validated asset paths in the same invocation.
   Target the tested `github.sha` even if the default branch differs. Pass
   `--prerelease --latest=false` for previews. Use `--latest` for the highest
   stable numeric version and `--latest=false` for a late older stable version.
4. Verify publication and assets before pruning. Only retire excess published
   prereleases owned by this automation for this exact branch. Recheck ownership
   and the tag against the recorded SHA immediately before each
   `gh release delete "$old" --repo "$repo" --yes --cleanup-tag`. Stop on drift.
   Preserve stable, manual, draft and unrelated releases and their tags.

### Test before rollout

Lint the workflows and run the project's local checks. Test the publisher
offline with a fake `gh`. Distinguish intentionally empty asset lists from
missing or duplicate files. Cover all three channels, nested branches,
slug collisions, PRs, deleted refs, tag pushes, component isolation where relevant,
pagination, retries, moved tags, conflicting versions and out-of-order runs
(including 9 vs 10). Assert failed publication never triggers cleanup and a
late build cannot displace a newer release. Never test pruning on live releases.

## Pull requests and monitoring

- Check `gh pr list` for an existing PR with the requested head and base before
  using `gh pr create`. Specify `--repo`, `--head` and `--base` explicitly.
  For promotion use `develop` into `main` unless directed otherwise.
- Inspect `gh pr view "$pr" --repo "$repo" --json headRefOid,baseRefName,isDraft,mergeable,mergeStateStatus,reviewDecision,statusCheckRollup`
  and `gh pr checks "$pr" --repo "$repo" --watch`. Distinguish conflicts,
  reviews, required checks and token permissions. A `BLOCKED` status alone
  does not explain the cause. Report the exact evidence and any uncertainty.
- Only when asked to merge, recheck the base and reviewed head. Use the allowed
  merge strategy with `gh pr merge "$pr" --repo "$repo" --match-head-commit "$head"`.
  If queued, wait for the merge. Confirm `state` and `mergeCommit` with
  `gh pr view` before following the resulting base-branch push.
- Select the exact run by workflow, event, branch and SHA. For a PR, match its
  number and current head. For a merge, use the resulting commit on the base.
  Allow for registration delay. A reusable release job belongs to the build run.

```sh
gh run list --repo "$repo" --workflow build.yml --event push --branch "$branch" --commit "$sha"
gh run watch "$id" --repo "$repo" --compact --exit-status
gh run view "$id" --repo "$repo" --json headSha,event,status,conclusion,jobs,url
```

If watching is unavailable, poll `gh run view`. Inspect failures with
`gh run view "$id" --repo "$repo" --log-failed`. Check for skipped jobs.
For a release, verify `gh release view "$tag" --repo "$repo" --json tagName,isDraft,isPrerelease,assets,url`,
the resolved tag SHA and stable Latest via `gh api "repos/$repo/releases/latest"`
when a stable release exists. Report the run URL, commit, job outcomes and
verified release URL or reason publication was skipped.
