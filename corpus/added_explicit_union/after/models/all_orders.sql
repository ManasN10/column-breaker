select order_id, amount from {{ ref('stg_orders') }}
union all
select order_id, amount from {{ ref('raw_archive') }}
