select customer_id from {{ ref('totals') }} where total > 50
