-- dialect: duckdb
-- edge: customers.id -> id select
-- edge: orders.amount -> biggest expression
-- edge: orders.customer_id -> * filter
-- edge: customers.id -> * filter

select c.id, (select max(o.amount) from orders as o where o.customer_id = c.id) as biggest from customers as c
