# @bpmnkit/feel — Camunda parity — Iteration limit

A range or a `for` / `some` / `every` stops at **1,000,000 items** (`MAX_ITERATIONS`). A range
that would expand to more elements, or bindings whose combinations go past it, make the whole
expression `null`. The Rust `bpmnkit-feel` crate uses the same limit and also reports a
`ITERATION_LIMIT_EXCEEDED` warning from `evaluate_with_diagnostics`. Camunda has no such bound:
it runs the loop to the end, however long that takes.

Values that lead to no combination, because a later list is empty, also count: with *n* bindings,
the limit for them is *n* × 1,000,000.

One evaluation as a whole does at most **10,000,000 steps**: loop values, filtered items and
function calls together, so loops inside loops and functions that call themselves end too. Values
under construction hold at most 10,000,000 nodes, nest at most 640 levels, and strings stop at
64 MiB. Past any of these the expression is `null`. The Rust crate has the same limits.

`matches`, `replace`, `split` and `extract` run a pattern on the JavaScript engine while its
worst case stays small, and on a matcher that takes linear time otherwise. That matcher has no
look-around and no back-references: such a pattern with a costly text gives `null`.

A number whose exponent is beyond ±13,000, far outside Decimal128, is written short: `string(1e20000)`
is `"1e20000"`.

```typescript
run('count(for x in 1..1000000 return x)');   // 1000000
run('for x in 1..1000001 return x');          // null
run('for x in 1..1000, y in 1..1001 return 1'); // null (1,001,000 combinations)
```

---
Source: https://bpmnkit.com/docs/packages/feel
