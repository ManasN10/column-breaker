with statuses as (
    select status from {{ ref('stg_orders') }}
)
select order_id from {{ ref('stg_orders') }}
