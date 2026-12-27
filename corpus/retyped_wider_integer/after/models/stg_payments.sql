select
    id as payment_id,
    cast(order_id as bigint) as order_id,
    method,
    amount as paid,
    status as payment_status
from {{ ref('raw_payments') }}
