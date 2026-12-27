-- tidied up
with source as (
    SELECT * FROM {{ ref('raw_orders') }} AS r
)

select s.id as order_id, s.customer_id, s.order_date, s.status, s.amount, s.discount
from source as s
