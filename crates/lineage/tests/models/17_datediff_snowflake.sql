-- dialect: snowflake
-- edge: orders.ORDERED_AT -> AGE expression
-- edge: orders.STATUS -> KIND expression

select datediff(day, ordered_at, current_date) as age, status:kind::string as kind from orders
