-- dialect: bigquery
-- edge: customers.id -> id select
-- edge: customers.name -> name select

select * except (email) from `shop`.`main`.`customers`
