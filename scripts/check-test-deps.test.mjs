import assert from "node:assert/strict"
import test from "node:test"
import { effectiveTasks, findTaskGaps, findUndeclared } from "./check-test-deps.mjs"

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

test("a package that typechecks needs the edge on typecheck too (it compiles tests)", () => {
	const pkg = { ...base, scripts: { test: "vitest", typecheck: "tsc" } }
	const testOnly = { tasks: { test: { dependsOn: ["^build", "@bpmnkit/engine#build"] } } }
	assert.equal(run(pkg, testOnly, 'import { x } from "@bpmnkit/engine"').length, 1)
	const both = {
		tasks: { ...testOnly.tasks, typecheck: { dependsOn: ["^build", "@bpmnkit/engine#build"] } },
	}
	assert.deepEqual(run(pkg, both, 'import { x } from "@bpmnkit/engine"'), [])
})

// #361: @bpmnkit/reebe-wasm's outputs come from `build:wasm`, so `^build` alone races it.
const root = {
	tasks: {
		"build:wasm": { outputs: ["reebe_wasm*"] },
		build: { dependsOn: ["^build", "^build:wasm"], outputs: ["dist/**"] },
		typecheck: { dependsOn: ["^build"] },
		test: { dependsOn: ["^build"] },
	},
}
const wasm = { name: "@bpmnkit/reebe-wasm", scripts: { "build:wasm": "x" } }
const engine = {
	name: "@bpmnkit/engine",
	scripts: { build: "x", test: "x" },
	dependencies: { "@bpmnkit/reebe-wasm": "workspace:^" },
}
const graph = (rootTurbo, own = {}) =>
	new Map(
		[wasm, engine].map((pkg) => [
			pkg.name,
			{ pkg, tasks: effectiveTasks(rootTurbo, own[pkg.name]) },
		]),
	)
const gaps = (packages) =>
	findTaskGaps({ pkg: engine, tasks: packages.get(engine.name).tasks, packages })

test("a consumer that does not wait for a dependency's non-build producer is a gap", () => {
	assert.deepEqual(gaps(graph(root)), [
		{ task: "test", dep: "@bpmnkit/reebe-wasm", missing: "build:wasm" },
	])
})

test("^build:wasm or <dep>#build:wasm closes the gap", () => {
	const fixed = effectiveTasks(root, { tasks: { test: { dependsOn: ["^build", "^build:wasm"] } } })
	assert.deepEqual(gaps(graph({ tasks: fixed })), [])
	const own = { tasks: { test: { dependsOn: ["^build", "@bpmnkit/reebe-wasm#build:wasm"] } } }
	assert.deepEqual(gaps(graph(root, { [engine.name]: own })), [])
})

test("a package turbo.json that overrides dependsOn drops the root's edges", () => {
	const ok = effectiveTasks(root, { tasks: { test: { dependsOn: ["^build", "^build:wasm"] } } })
	const own = { tasks: { test: { dependsOn: ["^build"] } } }
	assert.equal(gaps(graph({ tasks: ok }, { [engine.name]: own })).length, 1)
})

test("a task without outputs (check, dev) is not a producer", () => {
	const pkg = { ...wasm, scripts: { ...wasm.scripts, dev: "x" } }
	const tasks = effectiveTasks({ tasks: { ...root.tasks, dev: { cache: false } } }, null)
	const packages = new Map([
		[pkg.name, { pkg, tasks }],
		[engine.name, { pkg: engine, tasks }],
	])
	assert.deepEqual(
		findTaskGaps({ pkg: engine, tasks, packages }).map((g) => g.missing),
		["build:wasm"],
	)
})
