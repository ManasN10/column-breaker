-- dialect: duckdb
-- edge: customers.name -> name select
-- edge: customers.email -> * filter

with c as (select * from customers) select name from c where email is not null
