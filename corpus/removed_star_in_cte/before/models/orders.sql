with orders as (
    select * from {{ ref('stg_orders') }}
),
final as (
    select orders.order_id, orders.status from orders
)
select * from final
