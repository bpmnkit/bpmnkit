#!/usr/bin/env node
// Measures the `bpmnkit compile` fast path against the target table of
// doc/bpmn-to-rust/speed-and-deploy.md §2 and fails on a miss.
//
//   node scripts/bench-compile.mjs             measure, write the numbers into §1, exit 1 on a miss
//   --no-write   leave the doc alone    --skip-musl   skip the musl row (target not installed)
//   BPMNKIT_BIN=path   use this native release binary instead of building one
//
// Uses a throwaway BPMNKIT_HOME, so "first build" is a truly cold dependency cache.
import { execFileSync, spawnSync } from "node:child_process"
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..")
const DOC = join(ROOT, "doc/bpmn-to-rust/speed-and-deploy.md")
const SAMPLE = join(ROOT, "bpmn-samples/order-process.bpmn")
const MUSL = "x86_64-unknown-linux-musl"
const MARK = ["<!-- bench-compile:start -->", "<!-- bench-compile:end -->"]

/** Targets in seconds / MB (speed-and-deploy.md §2). */
export const TARGETS = {
	compile: { label: "`bpmnkit compile` (≤ 100 nodes), wall", max: 0.05, unit: "s" },
	first: { label: "First build on a machine (debug, with C8 server)", max: 25, unit: "s" },
	second: { label: "New project, shared cache warm", max: 3, unit: "s" },
	edit: { label: "Edit BPMN → running again (`--run`)", max: 1.5, unit: "s" },
	noop: { label: "No-op `--run`", max: 0.2, unit: "s" },
	musl: { label: "`--release --target x86_64-unknown-linux-musl`, cache warm", max: 45, unit: "s" },
	size: { label: "Release binary, stripped", max: 10, unit: "MB" },
}

/** Rows of the results table, with pass/fail. */
export function evaluate(results) {
	return Object.entries(TARGETS).map(([key, t]) => {
		const value = results[key]
		return { key, ...t, value, ok: value !== undefined && value < t.max }
	})
}

export function table(rows, meta) {
	const fmt = (v, unit) =>
		v === undefined
			? "skipped"
			: unit === "MB"
				? `${v.toFixed(1)} MB`
				: v < 1
					? `${Math.round(v * 1000)} ms`
					: `${v.toFixed(1)} s`
	const lines = rows.map(
		(r) =>
			`| ${r.label} | < ${fmt(r.max, r.unit)} | **${fmt(r.value, r.unit)}** | ${r.value === undefined ? "–" : r.ok ? "ok" : "MISS"} |`,
	)
	return [
		`Measured by \`pnpm bench:compile\` (${meta}):`,
		"",
		"| Step | Target | Measured | |",
		"|---|---|---|---|",
		...lines,
	].join("\n")
}

function run(cmd, args, opts = {}) {
	const t = process.hrtime.bigint()
	const r = spawnSync(cmd, args, { encoding: "utf8", ...opts })
	const secs = Number(process.hrtime.bigint() - t) / 1e9
	if (r.status !== 0 && !opts.allowFail) {
		throw new Error(`${cmd} ${args.join(" ")} failed (${r.status})\n${r.stderr}`)
	}
	return { secs, r }
}

function main() {
	const write = !process.argv.includes("--no-write")
	let bin = process.env.BPMNKIT_BIN
	if (!bin) {
		execFileSync("cargo", ["build", "--release", "-p", "bpmnkit-cli", "--locked"], {
			cwd: ROOT,
			stdio: "inherit",
		})
		bin = join(ROOT, "target/release/bpmnkit")
	}
	const work = mkdtempSync(join(tmpdir(), "bench-compile-"))
	const home = join(work, "home")
	const env = { ...process.env, BPMNKIT_HOME: home, BPMNKIT_NO_LEGACY: "1" }
	env.CARGO_TARGET_DIR = undefined
	const rt = ["--rt-path", join(ROOT, "crates"), "--http"]
	const xml = readFileSync(SAMPLE, "utf8")
	const idOf = /<bpmn:process [^>]*id="([^"]+)"/.exec(xml)?.[1] ?? "order-process"
	const files = { a: join(work, "a.bpmn"), b: join(work, "b.bpmn") }
	writeFileSync(files.a, xml)
	writeFileSync(files.b, xml.replaceAll(idOf, `${idOf}-two`))
	const base = (f) => ["compile", f, ...rt]
	const results = {}
	try {
		// Best of 5: codegen is milliseconds, so scheduler noise would otherwise dominate.
		results.compile = Math.min(
			...Array.from(
				{ length: 5 },
				() => run(bin, [...base(files.a), "--out", join(work, "gen")], { env }).secs,
			),
		)
		results.first = run(bin, [...base(files.a), "--build"], { env, cwd: work }).secs
		results.second = run(bin, [...base(files.b), "--build"], { env, cwd: work }).secs
		// Edit → running: change a gateway condition (regenerates process.rs; the kept handlers.rs
		// still matches), then run the fast-exiting binary.
		writeFileSync(files.a, xml.replace(">=valid<", ">=valid = true<"))
		results.edit = run(bin, [...base(files.a), "--run"], { env, cwd: work, allowFail: true }).secs
		results.noop = Math.min(
			...Array.from(
				{ length: 3 },
				() => run(bin, [...base(files.a), "--run"], { env, cwd: work, allowFail: true }).secs,
			),
		)
		if (!process.argv.includes("--skip-musl")) {
			const installed =
				spawnSync("rustup", ["target", "list", "--installed"], { encoding: "utf8" }).stdout ?? ""
			if (!installed.includes(MUSL))
				execFileSync("rustup", ["target", "add", MUSL], { stdio: "inherit" })
			// Warm the musl dependency cache with project one; time project two.
			run(bin, [...base(files.a), "--release", "--target", MUSL], { env, cwd: work })
			results.musl = run(bin, [...base(files.b), "--release", "--target", MUSL], {
				env,
				cwd: work,
			}).secs
			const exe = join(home, "target", MUSL, "release", `${idOf}-two`)
			results.size = statSync(exe).size / 1e6
		}
	} finally {
		rmSync(work, { recursive: true, force: true })
	}
	const rows = evaluate(results)
	const cpu = spawnSync("nproc", { encoding: "utf8" }).stdout.trim()
	const rustc = spawnSync("rustc", ["--version"], { encoding: "utf8" }).stdout.trim().split(" ")[1]
	const out = table(rows, `${cpu} CPUs, rustc ${rustc}, ${process.platform}`)
	console.log(out)
	if (write) {
		const doc = readFileSync(DOC, "utf8")
		const [s, e] = MARK
		const block = `${s}\n${out}\n${e}`
		const next = doc.includes(s)
			? doc.replace(new RegExp(`${s}[\\s\\S]*?${e}`), () => block)
			: doc.replace("\nBottlenecks, ranked:", `\n${block}\n\nBottlenecks, ranked:`)
		writeFileSync(DOC, next)
	}
	const missed = rows.filter((r) => r.value !== undefined && !r.ok)
	if (missed.length) {
		console.error(
			`bench:compile: ${missed.length} target(s) missed: ${missed.map((r) => r.key).join(", ")}`,
		)
		process.exit(1)
	}
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main()
