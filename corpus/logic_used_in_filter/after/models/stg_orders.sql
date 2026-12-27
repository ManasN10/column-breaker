select
    id as order_id,
    customer_id,
    order_date,
    status,
    amount - discount as amount,
    discount
from {{ ref('raw_orders') }}
