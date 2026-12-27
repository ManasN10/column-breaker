with base as (
    select order_id, amount - discount as net_amount from {{ ref('stg_orders') }}
)
select order_id, net from base
