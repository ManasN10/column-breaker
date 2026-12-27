<!-- column-breaker -->
### ❌ 1 breaking use

**These will fail:**

| Changed column | Breaks | Why | Path |
|---|---|---|---|
| `stg_orders.status` removed | `report` | still selects `status`, compiled line 1 | stg_orders.status → int_orders.status → report |
