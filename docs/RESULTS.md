# Results

Measured results, with the command that produced them. All runs: 2026-12-27, Linux x86_64, 4 cores (a cloud machine), dbt 1.12.8, DuckDB 2.0.1, Rust 1.100.1.

| ID | Result | Command | Evidence |
|---|---|---|---|
| AC1 | Precision 100%, recall 93.75% on 60 cases (30 caught, 2 missed, 0 false alarms). Targets were 95% and 90% | `make corpus` | `results/corpus.json` |
| AC2 | 58 of 60 verdicts agree with `dbt build`. The two that don't are `retyped_into_sum` and `unparsed_model_breaks` | `make corpus` | `results/corpus.json`, `dbt_build` in each `expected.json` |
| AC3 | 394 of 394 models with compiled SQL parsed, in 5 projects. 386 fully understood. No unsupported SQL in these five; the corpus has one unsupported form, DuckDB's `PIVOT` statement | `make public` | `results/public.json` |
| AC4 | 500 models in 1.136 seconds (median of 10), slowest 1.461, with the static Linux build that releases ship. Target was 5 | `CB_BINARY=target/x86_64/x86_64-unknown-linux-musl/release/column-breaker make bench`, after `cargo build --release --target x86_64-unknown-linux-musl --target-dir target/x86_64` | `results/bench.json` |
| AC5 | An unparsed model and its child are both unknown | `cargo test -p cb-cli unparsed` | `crates/cli/tests/cli.rs` |
| AC6 | One comment, created on the first push and updated in place on the second | Pull request 2 in this repository, two pushes | Comment 8126493340: created 17:41:54, updated 17:44:11 UTC. The check failed on the first push and passed on the second. Also `tests/test_comment.py` against a fake GitHub |
| AC7 | Open: needs someone outside the project | | |

Release v1.0.0, checked 2026-12-28: all four downloads match their checksums. `scripts/install.sh v1.0.0 FOLDER` and `latest` both install on Linux x86_64, and the installed file gives the same report as the local build on all 60 corpus cases. The Release workflow started the Intel Mac file and checked the Apple silicon signature. The Apple silicon and ARM Linux files have not been run.

Beyond the acceptance rows: 909 of 909 machine-made changes to jaffle_shop_duckdb and jaffle-shop judged right, 215 failing models and tests all named, 0 false alarms (`make public`, `results/mutations.json`). Only names were changed this way, not types or logic.

## Which models are not in the parse rate

Of 401 models, 7 have no SQL to parse: 4 are Python models in nba-monte-carlo, and 3 in Tuva were excluded because they query a live warehouse while compiling.

## M0 gate

18 of 18 models parsed (gate: 90%): jaffle_shop_duckdb 5 of 5, jaffle-shop 13 of 13. The output columns of all 18 match the names and order in the dbt catalog, with the catalog's own model entries withheld from the tool.

## M1

Edges match 20 models drawn by hand (`cargo test -p cb-lineage --test hand_drawn`). One drawing was wrong and was corrected: in a recursive query, the first branch passes the column along directly, so there are two edges and not one.
