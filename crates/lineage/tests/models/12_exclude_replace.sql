-- dialect: duckdb
-- edge: customers.id -> id select
-- edge: customers.name -> name expression

select * exclude (email) replace (lower(name) as name) from customers
