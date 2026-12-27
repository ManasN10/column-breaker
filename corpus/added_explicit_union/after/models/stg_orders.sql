select
    id as order_id,
    customer_id,
    order_date,
    status,
    amount,
    discount,
    amount - discount as net
from {{ ref('raw_orders') }}
