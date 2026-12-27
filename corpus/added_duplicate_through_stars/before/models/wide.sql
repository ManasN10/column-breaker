select o.*, p.* exclude (order_id) from {{ ref('stg_orders') }} as o left join {{ ref('stg_payments') }} as p on p.order_id = o.order_id
