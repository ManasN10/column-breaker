select order_id, amount - discount as net from {{ ref('stg_orders') }}
