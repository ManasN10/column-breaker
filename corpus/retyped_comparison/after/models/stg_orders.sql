select
    id as order_id,
    customer_id,
    cast(order_date as varchar) as order_date,
    status,
    amount,
    discount
from {{ ref('raw_orders') }}
