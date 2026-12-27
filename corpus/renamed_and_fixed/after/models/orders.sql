select order_id, order_status as status from {{ ref('stg_orders') }}
