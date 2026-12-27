select order_id from {{ ref('orders') }} where net > 30
