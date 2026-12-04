#!/usr/bin/env node
// CI guard (#352): a package's tests/src may only import workspace packages (@bpmnkit/*) it
// declares, or that its turbo.json `test` task builds first. An undeclared import resolves via the
// root devDependency, so turbo has no edge to its build and `turbo test` can run before it.
//
// Second check (#361): a declared dependency is only ready when every task that writes its
// outputs has run, and not all of them are `build` (@bpmnkit/reebe-wasm only has `build:wasm`).
// So each consuming task (build/typecheck/test) must depend on each of a dependency's producing
// tasks, via `^<task>` or `<dep>#<task>`, in the effective turbo config (root + package `extends`).
//
//   node scripts/check-test-deps.mjs
import { existsSync, readFileSync, readdirSync } from "node:fs"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..")
const WORKSPACE_DIRS = ["packages", "apps", "plugins-cli"]
const SCAN_DIRS = ["tests", "src"]
const SOURCE = /\.(?:[cm]?[jt]sx?)$/
// Line-start imports and dynamic import()/require() not inside a quote: code samples held in
// strings (CLI scaffolds, docs) are not real imports.
const SPECIFIER =
	/(?:^[ \t]*(?:(?:import|export)\b[^\n"'`]*?|\}[ \t]*)from[ \t]*|^[ \t]*import[ \t]*|(?<![\w"'`])(?:import|require)[ \t]*\([ \t]*)["'](@bpmnkit\/[^/"']+)/gm

// Drop template-literal bodies (code samples in landing data); backtick parity per line is enough.
function stripTemplates(text) {
	let inside = false
	return text
		.split("\n")
		.map((l) => {
			const was = inside
			if ((l.match(/(?<!\\)`/g) ?? []).length % 2) inside = !inside
			return was ? "" : l
		})
		.join("\n")
}

const readJson = (path) => {
	try {
		return JSON.parse(readFileSync(path, "utf8"))
	} catch {
		return null
	}
}

function* walk(dir) {
	if (!existsSync(dir)) return
	for (const e of readdirSync(dir, { withFileTypes: true })) {
		if (e.name === "node_modules" || e.name === "dist") continue
		const p = join(dir, e.name)
		if (e.isDirectory()) yield* walk(p)
		else if (SOURCE.test(e.name)) yield p
	}
}

/** Undeclared workspace imports of one package: `[{ file, dep }]`. Pure, so it is unit-testable. */
export function findUndeclared({ pkg, turbo, files, workspace }) {
	const ok = new Set([pkg.name])
	for (const k of ["dependencies", "peerDependencies", "devDependencies", "optionalDependencies"])
		for (const d of Object.keys(pkg[k] ?? {})) ok.add(d)
	// typecheck compiles tests too (flow's tsconfig.test.json), so a `<dep>#build` edge only
	// declares an import when every one of these tasks the package runs has it.
	const tasks = ["test", "typecheck"].filter((t) => pkg.scripts?.[t])
	const edges = (tasks.length ? tasks : ["test"]).map(
		(t) =>
			new Set(
				(turbo?.tasks?.[t]?.dependsOn ?? [])
					.filter((d) => d.endsWith("#build"))
					.map((d) => d.slice(0, -"#build".length)),
			),
	)
	for (const d of edges[0]) if (edges.every((e) => e.has(d))) ok.add(d)
	const out = []
	for (const { path, text } of files)
		for (const [, dep] of stripTemplates(text).matchAll(SPECIFIER))
			if (workspace.has(dep) && !ok.has(dep)) out.push({ file: path, dep })
	return out
}

const CONSUMERS = ["build", "typecheck", "test"]
const DEP_FIELDS = ["dependencies", "peerDependencies", "devDependencies", "optionalDependencies"]

/** Package turbo.json tasks override the root's field by field (turbo 2 `extends: ["//"]`). */
export function effectiveTasks(root, own) {
	const out = {}
	for (const [k, v] of Object.entries(root?.tasks ?? {})) out[k] = { ...v }
	for (const [k, v] of Object.entries(own?.tasks ?? {})) out[k] = { ...out[k], ...v }
	return out
}

/** Tasks that write a package's outputs: its scripts that turbo runs with declared outputs. */
export function producingTasks(pkg, tasks) {
	return Object.keys(pkg.scripts ?? {}).filter(
		(s) => !CONSUMERS.slice(1).includes(s) && (tasks[s]?.outputs?.length ?? 0) > 0,
	)
}

/**
 * Consuming tasks that can start before a workspace dependency's outputs exist:
 * `[{ task, dep, missing }]`. `packages` maps name -> { pkg, tasks } (effective). Pure.
 */
export function findTaskGaps({ pkg, tasks, packages }) {
	const out = []
	for (const task of CONSUMERS) {
		if (!pkg.scripts?.[task] || !tasks[task]) continue
		const on = new Set(tasks[task].dependsOn ?? [])
		const deps = new Set()
		for (const k of DEP_FIELDS) for (const d of Object.keys(pkg[k] ?? {})) deps.add(d)
		for (const t of on) if (t.includes("#")) deps.add(t.slice(0, t.lastIndexOf("#")))
		for (const dep of deps) {
			const d = packages.get(dep)
			if (!d || dep === pkg.name) continue
			for (const p of producingTasks(d.pkg, d.tasks))
				if (!on.has(`^${p}`) && !on.has(`${dep}#${p}`)) out.push({ task, dep, missing: p })
		}
	}
	return out
}

function main() {
	const pkgs = []
	for (const group of WORKSPACE_DIRS) {
		const base = join(ROOT, group)
		if (!existsSync(base)) continue
		for (const e of readdirSync(base, { withFileTypes: true })) {
			const dir = join(base, e.name)
			const pkg = e.isDirectory() ? readJson(join(dir, "package.json")) : null
			if (pkg?.name) pkgs.push({ dir, pkg })
		}
	}
	const workspace = new Set(pkgs.map((p) => p.pkg.name).filter((n) => n.startsWith("@bpmnkit/")))
	const rootTurbo = readJson(join(ROOT, "turbo.json"))
	const packages = new Map(
		pkgs.map(({ dir, pkg }) => [
			pkg.name,
			{ pkg, tasks: effectiveTasks(rootTurbo, readJson(join(dir, "turbo.json"))) },
		]),
	)
	const gaps = []
	for (const { pkg } of pkgs)
		for (const g of findTaskGaps({ pkg, tasks: packages.get(pkg.name).tasks, packages }))
			gaps.push(`  ${pkg.name}#${g.task} can run before ${g.dep}#${g.missing}`)
	if (gaps.length) {
		console.error("Task-graph races (a dependency's outputs come from a task not waited on):\n")
		console.error(gaps.join("\n"))
		console.error(
			'\nFix: add "^<task>" (or "<dep>#<task>") to that task\'s dependsOn (root or package turbo.json).\n',
		)
		process.exitCode = 1
	}
	const bad = new Map()
	for (const { dir, pkg } of pkgs) {
		const files = SCAN_DIRS.flatMap((d) => [...walk(join(dir, d))]).map((path) => ({
			path,
			text: readFileSync(path, "utf8"),
		}))
		const hits = findUndeclared({ pkg, turbo: readJson(join(dir, "turbo.json")), files, workspace })
		for (const h of hits) {
			const key = `${pkg.name} -> ${h.dep}`
			bad.set(key, [...(bad.get(key) ?? []), h.file.slice(ROOT.length + 1)])
		}
	}
	if (bad.size === 0) {
		if (!gaps.length) console.log("check-test-deps: ok")
		return
	}
	console.error(
		"Undeclared workspace imports (not in package.json, no `test`/`typecheck` dependsOn <pkg>#build):\n",
	)
	for (const [key, where] of bad)
		console.error(`  ${key}\n    e.g. ${where[0]} (${where.length} file(s))`)
	console.error(
		'\nFix: declare the dependency, or add "<pkg>#build" to tasks.test.dependsOn and tasks.typecheck.dependsOn in the package\'s turbo.json.',
	)
	process.exitCode = 1
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main()
