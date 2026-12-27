select
    id as order_id,
    customer_id,
    status,
    amount,
    discount
from {{ ref('raw_orders') }}
