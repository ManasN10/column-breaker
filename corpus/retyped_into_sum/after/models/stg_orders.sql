select
    id as order_id,
    customer_id,
    order_date,
    status,
    cast(amount as varchar) as amount,
    discount
from {{ ref('raw_orders') }}
