# removed_in_unused_cte

A CTE that nothing reads still names the column.

This was first expected to fail. `dbt build` showed that DuckDB never looks inside a CTE that nothing reads, so it is a warning on DuckDB. Other warehouses do check it, and there it stays an error.
