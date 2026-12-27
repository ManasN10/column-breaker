-- dialect: bigquery
-- edge: orders.id -> id select

select o.id, part from `shop.main.orders` as o, unnest(split(o.status, "-")) as part
