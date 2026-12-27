select o.order_id, p.paid from {{ ref('stg_orders') }} as o left join {{ ref('stg_payments') }} as p on p.payment_id = o.order_id
