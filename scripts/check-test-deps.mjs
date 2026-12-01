#!/usr/bin/env node
// CI guard (#352): a package's tests/src may only import workspace packages (@bpmnkit/*) it
// declares, or that its turbo.json `test` task builds first. An undeclared import resolves via the
// root devDependency, so turbo has no edge to its build and `turbo test` can run before it.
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
	for (const t of turbo?.tasks?.test?.dependsOn ?? [])
		if (t.endsWith("#build")) ok.add(t.slice(0, -"#build".length))
	const out = []
	for (const { path, text } of files)
		for (const [, dep] of stripTemplates(text).matchAll(SPECIFIER))
			if (workspace.has(dep) && !ok.has(dep)) out.push({ file: path, dep })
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
		console.log("check-test-deps: ok")
		return
	}
	console.error(
		"Undeclared workspace imports (not in package.json, no `test` dependsOn <pkg>#build):\n",
	)
	for (const [key, where] of bad)
		console.error(`  ${key}\n    e.g. ${where[0]} (${where.length} file(s))`)
	console.error(
		'\nFix: declare the dependency, or add "<pkg>#build" to tasks.test.dependsOn in the package\'s turbo.json.',
	)
	process.exitCode = 1
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main()
