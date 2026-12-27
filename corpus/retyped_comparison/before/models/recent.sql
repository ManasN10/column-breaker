select order_id from {{ ref('stg_orders') }} where order_date >= '2026-02-01'
