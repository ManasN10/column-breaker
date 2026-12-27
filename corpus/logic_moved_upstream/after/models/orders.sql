select order_id, net from {{ ref('stg_orders') }}
