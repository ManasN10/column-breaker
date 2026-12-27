select c.customer_id,
    (select max(o.status) from {{ ref('stg_orders') }} as o where o.customer_id = c.customer_id) as last_status
from {{ ref('stg_customers') }} as c
