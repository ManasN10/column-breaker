select customer_id from {{ ref('stg_customers') }} where last_name = 'Silva'
