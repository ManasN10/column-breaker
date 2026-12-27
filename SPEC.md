# Column Breaker: spec

> A pull-request check for dbt projects that says exactly which downstream models and dashboards a column change will break.

**Project 19 of 30** · Systems · Repo: `column-breaker` · Spec version 3, December 27, 2026

This file is the single source of truth for what to build and what "done" means. How it's built is in `ARCHITECTURE.md`.

## 1. Overview

Someone renames a column in a dbt model. The pull request looks fine. Overnight, a model three steps away fails and a dashboard goes blank. Other tools draw column lineage. This one compares two versions of a project, follows each changed column downstream, and gives a verdict on the pull request.

**The question:** can a fast, static check catch breaking column changes before merge, with few false alarms?

**Output:** a GitHub Action backed by a Rust binary, with measured precision and recall.

**Audience:** analytics engineers, and tooling recruiters.

## 2. Goals

- **G1.** Compare a project at its base and head versions.
- **G2.** Trace columns through SQL, including `SELECT *` and nested queries.
- **G3.** Say what breaks, how badly, and by which path.
- **G4.** Never call an unparsed model safe.
- **G5.** Run in seconds with one small config file.

## 3. Non-goals

- A lineage browser or a web app.
- Running the models. dbt already does that.
- Checking data values.
- Rewriting SQL to fix the break.

## 4. Deliverables

1. Rust command-line tool with text, JSON and Markdown output.
2. GitHub Action with prebuilt binaries.
3. A corpus of 60 labeled cases.
4. Accuracy and speed report.
5. A real pull request on another repository showing the comment.

## 5. Acceptance criteria

The project is done when every row is true, with evidence in `docs/RESULTS.md`. Thresholds are targets to test against, not results. If one is missed, publish the measured value and the reason.

| ID | Must be true | How it is checked | Type |
|---|---|---|---|
| AC1 | Precision and recall are published on 60 labeled cases. Targets: 95% and 90% for errors | `make corpus` | Build |
| AC2 | Verdicts agree with `dbt build` on whether each case really fails | Corpus run on DuckDB | Build |
| AC3 | Parse rate is published over at least 5 public projects, with unsupported SQL listed | `make public` | Build |
| AC4 | A 500-model project finishes in under 5 seconds | Benchmark on a generated project | Build |
| AC5 | A model that can't be parsed is reported as unknown, with everything below it | Test | Build |
| AC6 | The Action posts one comment and updates it on later pushes | Test repository | Build |
| AC7 | Someone else's repository runs it | Link in the README | People |

**People** rows need the owner or someone else. Work that doesn't depend on them carries on. If one is still open at publishing, the README says so.

## 6. Build plan

**Build this as fast as quality allows.** There's no deadline and no padding. It's ready when the rows in section 5 are met, whether that takes 30 minutes or two days, and nothing in section 5 gets cut to save time.

| Part | Estimate |
|---|---|
| Building, including tests and fixes | 1.25 to 1.5 hours |
| Runs unattended | 30 minutes: corpus and speed runs |
| Owner's time | 1 to 2 hours: publishing the Action, finding someone to try it |
| Ready to publish | Same day |

These are estimates made before building. They leave out pauses for usage limits. Building and unattended runs overlap. Actual times go in `docs/PLAN.md`.

**Fastest order:** write the 60 cases early and let `dbt build` label them, since every later step is measured on them.

| ID | Milestone | Work | Done when |
|---|---|---|---|
| M0 | Artifacts | Read the manifest and catalog of two public projects. Parse all their SQL | Every model's output columns match the catalog |
| M1 | Lineage | Scopes, aliases, nested queries, star expansion, usage tags | Edges match 20 hand-drawn models |
| M2 | Diff | Added, removed, renamed, retyped, logic changed | All single-model corpus cases are right |
| M3 | Impact | Graph walk, severity, paths, output formats | AC1, AC2 and AC5 pass |
| M4 | Action | Binary releases, comment, failing check | AC6 passes |
| M5 | In the wild | Public projects, speed, an outside user | AC3 and AC4 pass, and someone has been asked to try it for AC7 |
| M6 | **Publish** | README, final check from a fresh clone, tag `v1.0.0` | Every Build row has evidence, `make release-check` passes, and the owner makes the repo public |

**M0 is a gate.** Go if at least 90% of models in two public projects parse with the chosen SQL parser. If not, add small fixes for the most common failures first, and record the rate.

## 7. Rules for data and claims

- "Unknown" is a valid answer. "Safe" needs proof.
- Compare fairly with existing tools and say what they do better.
- Don't open pull requests or issues on other people's projects without asking them first.

## 8. Changes from the original plan

| Plan said | Now | Why |
|---|---|---|
| Name affected dashboards | Say "may affect" for dashboards | dbt records which models a dashboard uses, not which columns |
| Post a comment | Falls back to the job summary for pull requests from forks | GitHub gives those a read-only token |
| Changed grain is a warning | Limited to changes in `GROUP BY`, `DISTINCT` and join keys | Full grain detection can't be done from SQL alone |

## 9. Decisions open to the owner

None blocking. Dialects in order: DuckDB, Snowflake, BigQuery, Postgres.

## 10. Later versions

The project is complete without these. Each can be added at any time, in any order. `ARCHITECTURE.md` section 13 shows where each kind of change goes.

| Feature | What it adds | Where it plugs in |
|---|---|---|
| More dialects | Beyond the first four | A dialect setting plus corpus cases |
| Suggested fix | Shows the line to change | New field in `Finding` |
| Slack or email note | Tells dashboard owners | New output format |
