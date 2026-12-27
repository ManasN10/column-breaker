select order_id, "STATUS" from {{ ref('stg_orders') }}
