import assert from "node:assert/strict"
import test from "node:test"
import { findUndeclared } from "./check-test-deps.mjs"

const workspace = new Set(["@bpmnkit/engine", "@bpmnkit/core", "@bpmnkit/flow"])
const run = (pkg, turbo, src) =>
	findUndeclared({ pkg, turbo, files: [{ path: "tests/a.ts", text: src }], workspace })
const base = { name: "@bpmnkit/flow" }

test("undeclared import is reported, subpaths included", () => {
	const r = run(
		base,
		null,
		'import { x } from "@bpmnkit/engine/wasm"\nawait import("@bpmnkit/core")',
	)
	assert.deepEqual(
		r.map((h) => h.dep),
		["@bpmnkit/engine", "@bpmnkit/core"],
	)
})

test("declared in any dependency field, self-import and non-workspace are fine", () => {
	const pkg = {
		...base,
		dependencies: { "@bpmnkit/core": "workspace:^" },
		devDependencies: { "@bpmnkit/engine": "x" },
	}
	assert.deepEqual(
		run(
			pkg,
			null,
			'import "@bpmnkit/core"\nimport "@bpmnkit/engine"\nimport "@bpmnkit/flow"\nimport "@bpmnkit/nope"',
		),
		[],
	)
})

test("turbo test dependsOn <pkg>#build counts as declared", () => {
	const turbo = { tasks: { test: { dependsOn: ["^build", "@bpmnkit/engine#build"] } } }
	assert.deepEqual(run(base, turbo, 'import { x } from "@bpmnkit/engine"'), [])
})
