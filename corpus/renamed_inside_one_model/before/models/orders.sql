with base as (
    select order_id, amount - discount as net from {{ ref('stg_orders') }}
)
select order_id, net from base
