select order_id, status, country from {{ ref('wide') }}
