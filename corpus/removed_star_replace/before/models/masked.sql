select * replace ('x' as email) from {{ ref('stg_customers') }}
