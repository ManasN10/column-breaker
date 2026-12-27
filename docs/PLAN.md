# Plan and progress

How to resume: read this file, run `git status` and `git log --oneline -10`, then `make setup` if tools are missing, and continue at the first unchecked box. Times are UTC.

| Milestone | Estimate | Start | End | Waiting |
|---|---|---|---|---|
| Whole build | 1.25 to 1.5 h, plus 30 min unattended | 2026-12-27 17:04 | | |

## M0 Artifacts (gate)
- [x] Repo, hooks, identity
- [ ] Build artifacts for two public projects
- [ ] Workspace, neutral model, manifest and catalog readers
- [ ] Parse all SQL, record the parse rate
- [ ] Output columns match the catalog

## M1 Lineage
- [ ] Scopes, aliases, nested queries, star expansion, usage tags
- [ ] 20 hand-drawn models match

## M2 Diff
- [ ] 60 corpus cases, labeled by `dbt build`
- [ ] Added, removed, renamed, retyped, logic changed

## M3 Impact
- [ ] Graph walk, severity, paths, text / JSON / Markdown
- [ ] AC1, AC2, AC5

## M4 Action
- [ ] Composite action, release binaries, comment with fallback
- [ ] AC6 on a test pull request

## M5 In the wild
- [ ] AC3 public projects, AC4 speed

## M6 Publish
- [ ] README, `make release-check`, tag
