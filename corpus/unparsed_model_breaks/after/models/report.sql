select customer_id from {{ ref('by_status') }}
