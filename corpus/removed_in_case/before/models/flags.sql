select order_id, case when status = 'returned' then 1 else 0 end as is_returned from {{ ref('stg_orders') }}
