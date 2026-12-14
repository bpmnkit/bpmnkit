# System landscapes with landkit — MCP

`landkit mcp` serves eleven tools on stdio: `land_summary`, `land_describe`, `land_find`, `land_deps`,
`land_impact`, `land_path`, `land_process`, `land_secrets`, `land_view`, `land_check` and `land_edit`
(the single, idempotent write tool). The resources `landkit://guide` and `landkit://schema` hold the guide and schema.

```json
{ "mcpServers": { "landkit": { "command": "landkit", "args": ["mcp", "--root", "."] } } }
```


## BPMN links

A process binds a BPMN file, and each step names a BPMN element and what it uses:

```land
process order-to-cash "Order to cash" {
  bpmn: processes/order.bpmn#Process_1
  step Task_Ship -> wms.ship
}
```

Set `job: charge-card` on an element and service tasks with that job type bind automatically. An
optional `zeebe:property name="landkit:uses"` in the BPMN is read as a second source.
`landkit bpmn links order.bpmn` lists a file's links and whether they resolve; `landkit bpmn scan`
does it for every `.bpmn` below the root. `landkit link` and `unlink` edit steps.

---
Source: https://bpmnkit.com/docs/guides/landkit
