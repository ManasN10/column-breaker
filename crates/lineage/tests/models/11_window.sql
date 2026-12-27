-- dialect: duckdb
-- edge: orders.id -> id select
-- edge: orders.customer_id -> n expression
-- edge: orders.ordered_at -> n expression

select id, row_number() over (partition by customer_id order by ordered_at) as n from orders
