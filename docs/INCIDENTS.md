# Incidents

Real failures, and the test that now catches each one.

## 137 false problems in one large project

`dbt_utils.union_relations` asks the warehouse for a column list. When dbt compiles without those tables, it writes a bare `*` with a comment instead, and that SQL is not what will run. The first version read the placeholder as real SQL and found missing columns and uneven unions in Tuva. Models with the placeholder are now unknown.
Test: `placeholder_from_dbt_utils_is_unknown`.

## A case was labeled wrong by hand, and dbt corrected it

`removed_in_unused_cte` was written down as a failure. `dbt build` succeeded: DuckDB never looks inside a `WITH` entry that nothing reads. It is now a warning on DuckDB and an error elsewhere.
Tests: corpus case `removed_in_unused_cte`, and `unread_with_entry_only_fails_where_the_warehouse_checks_it`.

## `generate_series(1, 5) AS i` looked broken

DuckDB lets the one column be called `i.i` or `i.generate_series`. Only the first was known, so three models in nba-monte-carlo had a false missing column.
Test: `function_alias_and_function_name_are_the_same_column`.

## One break, three findings

A model that lost its grouping column was reported as broken, as having changed grouping, and as reading another column. Only the first helps. A broken model now gets no warnings about its rows.
Test: corpus case `removed_in_group_by`.

## Linux release builds failed

The SQL parser's default feature pulls in a crate that compiles C, and the static Linux builds have no C compiler. The feature is off now. It guards against very deep SQL, which the tool handles with a large stack and a depth limit: SQL nested past the limit is unknown, not a crash.
Test: `very_deep_sql_is_unknown_and_does_not_crash`, and the Release workflow run by hand before tagging.

## The static Linux build was seven times slower

The benchmark had only timed the ordinary build: 0.5 seconds. The static build that Linux users download took 3.2, because it analyzed both versions on two threads that kept waiting for each other to allocate memory. They now run one after the other, and the published number is for the static build.
Test: `make bench` with `CB_BINARY` set to the static build, as in docs/RESULTS.md.

## The v1.0.0 release had no downloads

GitHub had no free Apple silicon machine, twice, and dropped both Mac builds after 15 minutes. One final step attached all the files, so the finished Linux builds were held back too, and installing failed with a 404. Each system now attaches its own file, both Mac files are built on Intel machines, and an existing tag can be built again by hand.
Test: `scripts/install.sh v1.0.0` against the real release, as in docs/RESULTS.md.
