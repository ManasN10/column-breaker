select order_id, customer_id from {{ ref('stg_orders') }}
qualify row_number() over (partition by status order by order_date desc) = 1
