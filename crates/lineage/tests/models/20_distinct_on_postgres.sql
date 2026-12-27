-- dialect: postgres
-- edge: orders.customer_id -> customer_id select
-- edge: orders.status -> status select
-- edge: orders.customer_id -> * group_by
-- edge: orders.customer_id -> * order_by
-- edge: orders.ordered_at -> * order_by

select distinct on (customer_id) customer_id, "status" from orders order by customer_id, ordered_at desc
