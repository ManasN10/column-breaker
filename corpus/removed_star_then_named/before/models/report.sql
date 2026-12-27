select order_id, status from {{ ref('int_orders') }}
