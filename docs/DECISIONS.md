# Decisions

| Date | Decision | Why | How to undo |
|---|---|---|---|
| 2026-12-27 | The owner's rule: no AI attribution in commits or pull requests, only the README note | Owner's instruction | Ask the owner |
| 2026-12-27 | M0 to M5 were built on one branch and merged as one pull request | They were finished in one sitting, and each part was tested against the next | Later milestones get their own branch |
| 2026-12-27 | Errors come from resolving every name in the head version, not from a table of change types | A name that no longer resolves is what makes a build fail, so clashes and union widths are caught too | `assess.rs`, `broken_names` |
| 2026-12-27 | A problem that also exists in the base version is not reported | It is not the pull request's doing, and it may be something the tool misreads | `known` in `broken_names` |
| 2026-12-27 | dbt tests are nodes that can break | `dbt build` fails on them | `NodeKind::Test` |
| 2026-12-27 | Tests get no warnings for retyped or recomputed columns | Every tested column would warn | `changed_values` |
| 2026-12-27 | A bare name that becomes ambiguous is an error | dbt build fails. The severity table left it out | `Problem::Ambiguous` |
| 2026-12-27 | Same SQL, still builds, but a name now means another column: warning | The build passes with wrong rows, which is worse than failing | `moved_names` |
| 2026-12-27 | Two extra change kinds: `grain_changed` and `never_existed` | The first has no single column. The second is a wrong name in the pull request itself | `Change` in `crates/model` |
| 2026-12-27 | On DuckDB, a missing name in a `WITH` entry nobody reads is a warning | `dbt build` succeeds. Other dialects stay errors | `dormant` in `crates/lineage` |
| 2026-12-27 | Manifest schemas v11 and v12 (dbt 1.7 to 1.12) only | Both were tested with real dbt. dbt 2 writes other artifacts | Add a reader in `crates/artifacts` |
| 2026-12-27 | Corpus manifests are trimmed and committed | `make verify` runs without dbt. `make corpus` rebuilds them | `make label` |
| 2026-12-27 | Added a mutation check on two real projects | The corpus was written by the tool's author. This has no hand-picked cases | `scripts/mutation_check.py` |
| 2026-12-27 | MIT license | Usual for a developer tool, and compatible with the libraries used | Replace `LICENSE` |
| 2026-12-27 | Close alternatives exist (dbt 2 strict mode, dbt-guard, whatbreaks), so the README claims a measured result, not a first | Checked their pages that day | README "Compared with" |
