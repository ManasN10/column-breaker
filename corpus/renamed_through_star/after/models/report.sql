select status, sum(amount) as total from {{ ref('int_orders') }} group by 1
