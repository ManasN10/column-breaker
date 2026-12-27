-- dialect: duckdb
-- edge: customers.id -> id select
-- edge: orders.customer_id -> id select
-- edge: customers.name -> name select
-- edge: orders.status -> name select

select id, name from customers union all select customer_id, status from orders
