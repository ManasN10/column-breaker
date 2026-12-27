select
    id as order_id,
    cast(customer_id as varchar) as customer_id,
    order_date,
    status,
    amount,
    discount
from {{ ref('raw_orders') }}
