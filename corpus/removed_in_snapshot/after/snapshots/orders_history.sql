{% snapshot orders_history %}
{{ config(target_schema='main', unique_key='order_id', strategy='check', check_cols=['amount']) }}
select order_id, status, amount from {{ ref('stg_orders') }}
{% endsnapshot %}
