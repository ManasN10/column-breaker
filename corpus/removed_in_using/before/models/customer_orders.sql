select customer_id, order_id from {{ ref('stg_customers') }} left join {{ ref('stg_orders') }} using (customer_id)
