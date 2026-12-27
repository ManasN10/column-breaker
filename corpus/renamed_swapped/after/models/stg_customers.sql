select
    id as customer_id,
    last_name as first_name,
    first_name as last_name,
    email,
    country
from {{ ref('raw_customers') }}
