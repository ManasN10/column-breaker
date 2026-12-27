-- dialect: duckdb
-- edge: orders.id -> id select
-- edge: customers.name -> name select
-- edge: customers.id -> * join_key
-- edge: orders.customer_id -> * join_key
-- edge: orders.status -> * filter

select o.id, c.name
from orders as o
join customers as c on c.id = o.customer_id
where o.status = 'paid'
