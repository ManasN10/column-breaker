-- dialect: snowflake
-- edge: orders.ID -> ID select
-- edge: orders.STATUS -> STATUS select
-- edge: orders.CUSTOMER_ID -> * filter
-- edge: orders.ORDERED_AT -> * filter

select id, status from orders qualify row_number() over (partition by customer_id order by ordered_at desc) = 1
