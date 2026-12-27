<!-- column-breaker -->
### ❌ 1 breaking use

**These will fail:**

| Changed column | Breaks | Why | Path |
|---|---|---|---|
| `stg_orders.status` renamed to `order_status` | `returns` | still filters on `status`, compiled line 1 | stg_orders.status → returns |
