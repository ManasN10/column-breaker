select
    id as payment_id,
    order_id,
    method,
    'n/a' as status,
    amount as paid,
    status as payment_status
from {{ ref('raw_payments') }}
