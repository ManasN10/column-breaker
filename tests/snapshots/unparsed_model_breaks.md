<!-- column-breaker -->
### ⚠️ No breaking column changes found in 3 models, 2 models could not be checked

<details><summary><b>2 models not checked</b></summary>

These could not be read, or depend on something that could not be. They may or may not break.

- `by_status`: cannot parse the SQL: Expected: an SQL statement, found: pivot, compiled line 1. **Mentions `status`**
- `report`: reads from `by_status`, which is unknown

</details>
