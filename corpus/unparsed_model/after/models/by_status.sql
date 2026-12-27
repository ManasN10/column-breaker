pivot {{ ref('stg_orders') }} on status using sum(amount) group by customer_id
