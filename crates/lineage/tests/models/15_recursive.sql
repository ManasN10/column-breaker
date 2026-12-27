-- dialect: duckdb
-- edge: orders.ordered_at -> d expression
-- edge: orders.ordered_at -> d select

with recursive days as (select ordered_at as d from orders union all select d + interval 1 day from days) select d from days
