select order_id, customer_id, order_date, status, amount, discount from {{ ref('raw_archive') }}
