<!-- column-breaker -->
### ⚠️ 1 warning

**These still build, but check them:**

| Changed column | Where | Why |
|---|---|---|
| `stg_orders.status` removed | `weekly_orders` | dashboard "Weekly orders" reads `stg_orders` and may use `status` |
