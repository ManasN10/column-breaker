-- dialect: duckdb
-- edge: orders.id -> id select
-- edge: orders.amount -> gross expression
-- edge: orders.status -> s expression

select id, amount * 1.2 as gross, upper(status) as s from orders
