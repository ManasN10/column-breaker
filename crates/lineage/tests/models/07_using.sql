-- dialect: duckdb
-- edge: items.order_id -> order_id select
-- edge: orders.id -> order_id select
-- edge: items.sku -> sku select
-- edge: items.order_id -> * join_key
-- edge: orders.id -> * join_key

select order_id, sku from items join (select id as order_id from orders) as o using (order_id)
