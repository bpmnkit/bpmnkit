---
"@bpmnkit/feel": patch
"@crates/bpmnkit-feel": patch
"@crates/bpmnkit-spec": patch
---

Four DMN TCK cases now match (#365): `list replace(list, position, newItem)` and `list replace(list, match, newItem)` exist (1-based, negative positions count from the end, an out-of-range position is null); `range("[18..21]")` parses a range string, so it equals the `[18..21]` literal and works as an `in` test (`2 in range("[1..3]")`), takes FEEL-literal endpoints (`1e3`, `-5`) and treats an open null or omitted end as unbounded (`1000 in range("[1..null)")`), in both engines; and subtracting two date-times resolves named zones to real offsets, so `@"2021-01-02T10:10:10@Europe/Paris" - @"2021-01-01T10:10:10@Asia/Dhaka"` is `P1DT5H` (and is null when one side is local).
