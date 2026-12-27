select order_id, status from {{ ref('stg_orders') }}
union all
select order_id, status from {{ ref('raw_archive') }}
