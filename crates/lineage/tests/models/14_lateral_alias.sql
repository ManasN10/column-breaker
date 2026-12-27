-- dialect: duckdb
-- edge: orders.amount -> double_amount expression
-- edge: orders.amount -> more expression

select amount * 2 as double_amount, double_amount + 1 as more from orders
