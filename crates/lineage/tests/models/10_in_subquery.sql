-- dialect: duckdb
-- edge: customers.id -> id select
-- edge: customers.id -> * filter
-- edge: orders.customer_id -> * filter

select id from customers where id in (select customer_id from orders)
