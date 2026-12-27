# Plan and progress

How to resume: read this file, run `git status` and `git log --oneline -10`, then `make setup` if tools are missing, and continue at the first unchecked box. Times are UTC.

| Milestone | Estimate | Start | End | Waiting |
|---|---|---|---|---|
| M0 to M5 | 1.25 to 1.5 h, plus 30 min unattended | 2026-12-27 17:04 | 2026-12-27 17:39 | none |

## M0 Artifacts (gate)
- [x] Repo, hooks, identity
- [x] Build artifacts for two public projects
- [x] Workspace, neutral model, manifest and catalog readers
- [x] Parse all SQL, record the parse rate
- [x] Output columns match the catalog

## M1 Lineage
- [x] Scopes, aliases, nested queries, star expansion, usage tags
- [x] 20 hand-drawn models match

## M2 Diff
- [x] 60 corpus cases, labeled by `dbt build`
- [x] Added, removed, renamed, retyped, logic changed

## M3 Impact
- [x] Graph walk, severity, paths, text / JSON / Markdown
- [x] AC1, AC2, AC5

## M4 Action
- [x] Composite action, release binaries, comment with fallback
- [x] AC6 on a test pull request

## M5 In the wild
- [x] AC3 public projects, AC4 speed

## M6 Publish
- [x] README
- [x] `make release-check` from a fresh clone
- [x] Release builds work for all four targets (Release workflow, run by hand)
- [x] Owner reviewed the project (2026-12-27) and approved going public
- [x] History, workflow logs and pull requests checked for secrets and personal details: none found
- [ ] Owner makes the repo public, then creates the `v1.0.0` release on GitHub: both were refused from the build machine

## State on 2026-12-27

Every Build row in SPEC.md section 5 has evidence in docs/RESULTS.md. What is left belongs to the owner: going public, the `v1.0.0` release, publishing the Action, and AC7.
