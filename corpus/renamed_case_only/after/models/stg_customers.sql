select
    id as customer_id,
    first_name,
    last_name,
    email as Email,
    country
from {{ ref('raw_customers') }}
