select order_id, 'none' as status, status || '!' as label from {{ ref('stg_orders') }}
