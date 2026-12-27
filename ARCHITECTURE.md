# Column Breaker: architecture

> How `SPEC.md` gets built. If the two disagree, `SPEC.md` wins.

Versions were checked on December 27, 2026. Pin exact versions in the lockfile during setup, and use the newest patch release of the version shown.

## 1. System at a glance

```mermaid
flowchart LR
  BASE[base artifacts] & HEAD[head artifacts] --> A[artifact reader] --> M[neutral model]
  M --> L[SQL lineage] --> G[(column graph)]
  M --> D[diff] --> I[impact walk]
  G --> I --> OUT[text / JSON / Markdown] --> C[one PR comment + check]
```

## 2. Tech stack

| Tool | Version | Job, and why this one |
|---|---|---|
| Rust | Current stable | Analyzer. One static binary, fast start |
| sqlparser | 0.64 | SQL for several dialects |
| petgraph | 0.8 | Column graph |
| serde | 1.0 | Artifacts and output |
| dbt Core | 1.12, DuckDB adapter | Creates artifacts and the ground truth |
| GitHub Actions | Composite action | Runs on pull requests |

## 3. Folder tree

```text
column-breaker/
  crates/
    artifacts/   # manifest and catalog readers, one module per schema version
    model/       # neutral types shared by everything else
    lineage/     # scopes, expressions, star expansion
    diff/  impact/  report/  cli/
  action.yml
  corpus/<case>/{before/,after/,expected.json,notes.md}
  scripts/{run_corpus,make_big_project,public_projects}.py
  .github/workflows/{ci,release}.yml
  tests/snapshots/
```

Every repo also has `README.md`, `SPEC.md`, `ARCHITECTURE.md`, `Makefile`, `.env.example`, `.github/workflows/ci.yml`, and `docs/` with `PLAN.md`, `DECISIONS.md`, `INCIDENTS.md` and `RESULTS.md`.

## 4. Data and external services

| Source or service | Access | Limits and traps |
|---|---|---|
| dbt artifacts | `manifest.json` and `catalog.json` from `target/` | The catalog needs `dbt docs generate`, which needs built tables. Without it, stars expand only through models whose columns are known |
| Jaffle Shop and other public dbt projects | GitHub | Pin the commit. Check each license before copying any SQL into the corpus |

## 5. Schemas and interfaces

```rust
struct Column { model: ModelId, name: String }
struct Edge   { from: Column, to: Column, usage: Usage }
enum   Usage  { Select, Expression, JoinKey, Filter, GroupBy, OrderBy }
enum   Change { Added, Removed, Renamed { to: String }, Retyped { from, to }, LogicChanged }
enum   Severity { Error, Warning, Info, Unknown }
struct Finding { severity, column: Column, change: Change, path: Vec<Column>, reason: String }
```
Config `column-breaker.yml`: `dialect`, `fail_on: error`, `ignore: [model.column]`, `type_changes: warning`.

Exit codes: 0 no errors, 1 breaking change found, 2 the tool itself failed.

## 6. Core logic

**Names.** Resolve inner to outer: aliases, then nested queries and `WITH` blocks, then models. Follow each dialect's upper and lower case rules.

**Star.** Expand from the parsed parent if possible, otherwise from the catalog. If neither is available, the model is `Unknown`.

**Rename.** A removed column and an added column with the same normalized expression in the same model.

**Severity**

| Change | Used downstream as | Result |
|---|---|---|
| Removed or renamed | anything, by name | Error |
| Removed or renamed | only through `SELECT *` | Follow it to where it's named |
| Retyped | join key or comparison | Warning |
| Logic changed | join key, filter, group by | Warning |
| `GROUP BY` or join key changed in the model | any | Warning on all its columns |
| Added | through a star in a union | Error |
| Added | otherwise | Info |

A change counts only if the downstream model at **head** still refers to the old name. If the pull request fixes it, there's no finding.

**Unknown** spreads downstream, and is listed separately so it never hides an error.

## 7. Environment variables

"Human" means a person must create the value. Everything else has a working default in `.env.example`.

| Variable | Purpose | Who | Where it goes |
|---|---|---|---|
| `GITHUB_TOKEN` | Posts the comment | Provided by GitHub Actions | Workflow, automatic |
| `CB_LOG` | Log level | Default `warn` | Shell |

## 8. Commands

| Command | What it does |
|---|---|
| `make setup` | Rust, Python with dbt, hooks |
| `make verify` | Format, clippy, unit and snapshot tests, 60 corpus cases |
| `make demo` | Break a column in Jaffle Shop and print the comment |
| `make corpus` | Accuracy against labels and `dbt build` |
| `make public` | Parse rate on pinned public projects |
| `make bench` | 500-model speed test |
| `make release-check` | Fresh clone, full verify, README numbers against result files, AI assistance note, secrets scan |
| `make clean-data` | List downloaded and rebuilt data with sizes, then delete it. Results and fixtures stay |

## 9. Testing

- **Lineage snapshots:** SQL in, edges out, reviewed by hand once.
- **Corpus labels are checked by `dbt build`,** so expected results aren't an opinion.
- **Comment:** golden Markdown, plus an update-in-place test against a fake GitHub API.
- **Fuzz:** random valid SQL never panics.

## 10. Failure handling

| What goes wrong | What the system does |
|---|---|
| SQL doesn't parse | Model is unknown, with the reason and line |
| Artifacts from an unsupported dbt version | Exit 2 with supported versions listed |
| No base artifacts | Explain how to create them; never report "no problems" |
| Comment can't be posted | Write the job summary and keep the check result |

## 11. Decisions already made

| Decision | Why | Reconsider when |
|---|---|---|
| Static analysis only | Fast, and needs no warehouse access |  |
| Neutral model between readers and analysis | dbt 2.0 is changing its artifacts to Parquet |  |
| Hidden marker in the comment | Lets the Action find and update its own comment |  |

## 12. Cost and limits

$0. Public repositories get free Actions minutes. While private, keep corpus runs under 10 minutes.

Downloaded and rebuilt data stays in `data/`, out of git. `make clean-data` frees that space once the results are saved.

## 13. Extension points

New work goes through these, so what already works keeps working.

| To add | Do this | Keep stable |
|---|---|---|
| Dialect | Add a parser setting and 10 cases | "Unknown" never becomes "safe" |
| Severity rule | Edit the table in `impact/` | One case per rule |
| Output | Add a format in `report/` | JSON fields; add, don't rename |
