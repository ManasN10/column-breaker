-- dialect: duckdb
-- edge: orders.id -> id select
-- edge: orders.status -> state select

select id, status as state from orders
