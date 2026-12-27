select order_id from {{ ref('stg_orders') }} order by status, order_id
