select order_id, amount, currency from {{ ref('stg_orders') }}
