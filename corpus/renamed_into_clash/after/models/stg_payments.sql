select
    id as payment_id,
    order_id,
    method,
    amount as paid,
    status as status
from {{ ref('raw_payments') }}
