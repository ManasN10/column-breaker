-- dialect: duckdb
-- edge: orders.amount -> total expression
-- edge: orders.customer_id -> * group_by
-- edge: orders.customer_id -> * filter

select x.total from (select customer_id, sum(amount) as total from orders group by customer_id) as x where x.customer_id > 5
