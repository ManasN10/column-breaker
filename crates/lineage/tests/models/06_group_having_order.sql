-- dialect: duckdb
-- edge: orders.customer_id -> customer_id select
-- edge: orders.amount -> total expression
-- edge: orders.customer_id -> * group_by
-- edge: orders.id -> * filter
-- edge: orders.amount -> * order_by

select customer_id, sum(amount) as total from orders group by 1 having count(id) > 1 order by total
