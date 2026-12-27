select
    id as order_id,
    order_date,
    status,
    amount,
    discount
from {{ ref('raw_orders') }}
