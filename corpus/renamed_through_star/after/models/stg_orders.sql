select
    id as order_id,
    customer_id,
    order_date,
    status as order_status,
    amount,
    discount
from {{ ref('raw_orders') }}
