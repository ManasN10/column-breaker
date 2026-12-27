{{ config(materialized='ephemeral') }}
select order_id, status, amount from {{ ref('stg_orders') }}
