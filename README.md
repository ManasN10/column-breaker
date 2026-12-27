# Column Breaker

**Can a fast, static check catch breaking column changes in a dbt pull request before merge, with few false alarms?** Yes, when the SQL can be read. It compares two versions of a project without touching the warehouse, and says which models will fail, why, and by which path.

- **Precision <!-- n:precision -->100%<!-- /n -->, recall <!-- n:recall -->93.8%<!-- /n -->** on <!-- n:cases -->60<!-- /n --> cases labeled by real `dbt build` runs: <!-- n:caught -->30<!-- /n --> of <!-- n:breaking -->32<!-- /n --> breaking changes caught, <!-- n:false_alarms -->0<!-- /n --> false alarms.
- **<!-- n:changes_right -->909<!-- /n --> of <!-- n:changes -->909<!-- /n --> machine-made changes** to two real projects judged the same way DuckDB does. <!-- n:changes_break -->115<!-- /n --> of them break something.
- **<!-- n:seconds -->0.5<!-- /n --> seconds** for a 500-model project.

The comment it posts looks like this:

> ### ❌ 1 breaking use
>
> **These will fail:**
>
> | Changed column | Breaks | Why | Path |
> |---|---|---|---|
> | `stg_orders.status` removed | `report` | still selects `status`, compiled line 1 | stg_orders.status → int_orders.status → report |

## How it works

```mermaid
flowchart LR
  BASE[base manifest] & HEAD[head manifest] --> L[column lineage] --> D[what changed] --> I[what still uses it] --> C[one PR comment + check]
```

It works out what every name in the compiled SQL refers to, through aliases, CTEs, nested queries and `SELECT *`. A name that worked before the pull request and doesn't now is an error. If the pull request also fixes the use, nothing is reported.

| Result | Meaning |
|---|---|
| Error | `dbt build` will fail: a removed or renamed column is still used, a bare name became ambiguous, a union no longer lines up, or an enforced contract is broken |
| Warning | It builds, but may be wrong: a retyped join key, a recomputed filter column, changed grouping, a name that now means another column, or a dashboard on a model that lost a column |
| Not checked | The SQL couldn't be read, or something above it couldn't. Never reported as safe |

## Use it

Try it on Jaffle Shop (needs Rust and Python 3.12 or newer):

```sh
make setup
make demo
```

In a pull request, compile both versions and hand over the manifests:

```yaml
on: pull_request
permissions:
  contents: read
  pull-requests: write
jobs:
  columns:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
        with: { fetch-depth: 0 }
      - run: pip install dbt-core dbt-duckdb   # your adapter
      - run: |
          git worktree add ../base "origin/$GITHUB_BASE_REF"
          (cd ../base && dbt deps && dbt compile)
          dbt deps && dbt compile
          cp -r ../base/target base-target
      - uses: ManasN10/column-breaker@v1.0.0
        with:
          base-manifest: base-target/manifest.json
          head-manifest: target/manifest.json
          # base-catalog: the catalog.json from your production docs, if you have it
```

A catalog lets `SELECT *` from sources be followed. Without one, models that end in such a star are listed as not checked. Pull requests from forks get a read-only token from GitHub, so the report goes to the job summary instead of a comment.

Settings go in `column-breaker.yml`, all optional:

```yaml
dialect: duckdb            # or snowflake, bigquery, postgres. Default: from the manifest
fail_on: error             # or warning, unknown, never
type_changes: warning      # or error, ignore
ignore: [stg_orders.old_flag]
```

Exit codes: 0 no errors, 1 breaking change found, 2 the comparison could not be made.

## How sure is this

- **The labels are not opinions.** For each corpus case, dbt built the project before and after the change on DuckDB, and the recorded failures are the truth. The cases themselves were chosen by the author of the tool, so they show what it handles, not how often each kind of change happens.
- **The machine-made changes were not chosen.** Every column of every model in two Jaffle Shop projects was removed, renamed, and joined by a new one. That covers names, not types or logic.
- **Two corpus misses are known and stay in the score.** A number that became text still goes into `sum()`: reported as a note, because function signatures aren't modeled. A DuckDB `PIVOT` statement reads a removed column: reported as not checked, because the parser doesn't support it.
- **Parse rate: <!-- n:parsed -->394<!-- /n --> of <!-- n:with_sql -->394<!-- /n --> models (<!-- n:parse_rate -->100%<!-- /n -->)** with compiled SQL in five public DuckDB projects. <!-- n:understood -->386<!-- /n --> were fully understood. The rest select `*` from tables nobody described, or were compiled without the tables their macros ask about.
- **Only DuckDB was checked against a real engine.** Snowflake, BigQuery and Postgres have parsing and name rules with small tests, and no measured accuracy.
- **dbt versions:** 1.7 to 1.12, both ends tested. dbt 2 writes different artifacts and is refused with a message.
- **Not seen:** hooks, semantic models, unit tests, incremental tables that keep old columns, and columns named by data (`PIVOT`, `COLUMNS(...)`).

Details and commands are in [docs/RESULTS.md](docs/RESULTS.md).

## Compared with other tools

| Tool | What it does better | What this adds |
|---|---|---|
| [dbt 2, strict mode](https://docs.getdbt.com/docs/build/about-static-analysis) | Validates whole projects, including types and function signatures, inside dbt itself. Prefer it if your project runs on it | Works with dbt 1.7 to 1.12, explains the change and its path, and warns about changes that still build |
| [Recce](https://pypi.org/project/recce/) | Column lineage to explore, and comparisons of real data | A verdict with no data access or environments to prepare |
| [dbt-guard](https://pypi.org/project/dbt-guard/) | Python, easy to extend. More cautious by default: flags everything below a removed column | Reports only real uses, and follows `SELECT *` using the catalog |
| [whatbreaks](https://pypi.org/project/whatbreaks/) | Comments on fork pull requests through a second workflow. Handles removed models | Detects renames, type and logic changes |

Based on their public pages in December 2026, not on a side-by-side run.

## What went wrong

- **A placeholder looked like SQL.** `dbt_utils` writes a dummy `*` when it can't reach the warehouse, which caused 137 false problems in one project. Such models are now "not checked".
- **dbt corrected a label.** A missing column in an unused `WITH` entry was expected to fail. DuckDB never looks there, so it is a warning.
- **One break gave three findings.** A broken model also got warnings about its rows. Now only the break is shown.

More in [docs/INCIDENTS.md](docs/INCIDENTS.md).

## What could come next

More dialects, a suggested fix for the line to change, and a Slack or email note to dashboard owners.

## Still open

- Nobody outside this project has run it on their own repository yet (AC7).

## Sources

Test projects, at pinned commits and not copied into this repository: [jaffle_shop_duckdb](https://github.com/dbt-labs/jaffle_shop_duckdb), [jaffle-shop](https://github.com/dbt-labs/jaffle-shop), [octocatalog](https://github.com/gwenwindflower/octocatalog), [nba-monte-carlo](https://github.com/matsonj/nba-monte-carlo), [Tuva](https://github.com/tuva-health/tuva). SQL parsing by [sqlparser-rs](https://github.com/apache/datafusion-sqlparser-rs).

## AI assistance

AI coding tools wrote most of this project: Claude (Anthropic) via Claude Code generated the Rust analyzer, the GitHub Action, the 60 test cases and the documentation, working from the specification in this repository.
