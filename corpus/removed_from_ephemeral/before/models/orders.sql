select order_id, status from {{ ref('eph_orders') }}
