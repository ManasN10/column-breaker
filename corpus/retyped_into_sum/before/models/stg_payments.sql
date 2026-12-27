select
    id as payment_id,
    order_id,
    method,
    amount as paid,
    status as payment_status
from {{ ref('raw_payments') }}
