#!/usr/bin/env node
// RustSec drift: a crate yanked or a new advisory published after a lockfile was last touched.
// It is nobody's diff, so it must not fail unrelated PRs (pin-project-lite 0.2.17, #361-era).
//
//   node scripts/cargo-drift.mjs gate <target>   CI step: `cargo audit --deny warnings` for one
//       lockfile. On pull_request/push it fails only when that event changed the lockfile;
//       otherwise a finding is a warning, because the nightly cargo-drift workflow owns it.
//       schedule and workflow_dispatch always fail.
//   node scripts/cargo-drift.mjs fix             cargo-drift workflow: `cargo update -p` every
//       flagged crate in every target, re-audit, exit 1 if something is still flagged.
import { execFileSync, spawnSync } from "node:child_process"
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..")

/** The lockfiles CI audits, each from the directory whose .cargo/audit.toml applies. */
export const TARGETS = {
	root: { cwd: ".", lock: "Cargo.lock" },
	reebe: { cwd: "apps/reebe", lock: "apps/reebe/Cargo.lock" },
	wasm: { cwd: ".", lock: "wasm/Cargo.lock" },
}

/** `name@version` of every crate `cargo audit --json --deny warnings` would fail on. Pure. */
export function flagged(report) {
	const out = new Set()
	for (const v of report?.vulnerabilities?.list ?? [])
		out.add(`${v.package.name}@${v.package.version}`)
	for (const list of Object.values(report?.warnings ?? {}))
		for (const w of list) out.add(`${w.package.name}@${w.package.version}`)
	return [...out].sort()
}

/**
 * Whether a finding fails this run. Events that carry a diff fail only when it touched the
 * lockfile; an unknown diff (no base, fetch failed) fails, so a broken lookup never hides one.
 */
export function enforce({ event, lockChanged }) {
	if (event !== "pull_request" && event !== "push") return true
	return lockChanged !== false
}

/** The commit an event's diff starts from, from the GitHub event payload. */
export function baseSha(event, payload) {
	if (event === "pull_request") return payload?.pull_request?.base?.sha ?? null
	if (event === "push") {
		const b = payload?.before
		return b && !/^0+$/.test(b) ? b : null
	}
	return null
}

function lockChanged(lock, base) {
	if (!base) return null
	const git = (...a) => spawnSync("git", a, { cwd: ROOT, encoding: "utf8" })
	if (git("cat-file", "-e", `${base}^{commit}`).status !== 0)
		if (git("fetch", "--no-tags", "--depth=1", "origin", base).status !== 0) return null
	const d = git("diff", "--quiet", base, "HEAD", "--", lock)
	return d.status === 0 ? false : d.status === 1 ? true : null
}

/**
 * Parse `cargo audit --json` output. A report without `database` means the RustSec advisory DB
 * was not loaded (fetch failed, no cached copy), so "no findings" would be a false all-clear.
 */
export function parseReport(stdout, stderr, lock) {
	let report = null
	try {
		report = JSON.parse(stdout)
	} catch {}
	if (!report) throw new Error(`cargo audit produced no report for ${lock}:\n${stderr}`)
	if (!report.database)
		throw new Error(
			`cargo audit could not load the RustSec advisory database for ${lock}; refusing to report "no drift":\n${stderr}`,
		)
	return report
}

function audit({ cwd, lock }) {
	const file = join(ROOT, lock)
	const r = spawnSync("cargo", ["audit", "--json", "--deny", "warnings", "--file", file], {
		cwd: join(ROOT, cwd),
		encoding: "utf8",
		maxBuffer: 64 << 20,
	})
	return flagged(parseReport(r.stdout, r.stderr, lock))
}

function gate(name) {
	const t = TARGETS[name]
	if (!t) throw new Error(`unknown target ${name}: ${Object.keys(TARGETS).join(", ")}`)
	const hits = audit(t)
	if (hits.length === 0) return console.log(`cargo audit ${t.lock}: clean`)
	const event = process.env.GITHUB_EVENT_NAME ?? ""
	let payload = null
	try {
		payload = JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH ?? "", "utf8"))
	} catch {}
	const changed = lockChanged(t.lock, baseSha(event, payload))
	// Full human-readable output for the log.
	spawnSync("cargo", ["audit", "--deny", "warnings", "--file", join(ROOT, t.lock)], {
		cwd: join(ROOT, t.cwd),
		stdio: "inherit",
	})
	if (enforce({ event, lockChanged: changed })) {
		console.error(`::error::cargo audit ${t.lock}: ${hits.join(", ")}`)
		process.exitCode = 1
	} else {
		console.log(
			`::warning::cargo audit ${t.lock}: ${hits.join(", ")} (drift: this ${event} did not change the lockfile; the cargo-drift workflow fixes it)`,
		)
	}
}

function fix() {
	const left = []
	for (const [name, t] of Object.entries(TARGETS)) {
		const ws = join(ROOT, dirname(t.lock))
		for (const spec of audit(t)) {
			console.log(`${name}: cargo update -p ${spec}`)
			try {
				execFileSync("cargo", ["update", "-p", spec], { cwd: ws, stdio: "inherit" })
			} catch {
				console.log(`${name}: ${spec} could not be updated`)
			}
		}
		for (const spec of audit(t)) left.push(`${t.lock}: ${spec}`)
	}
	if (left.length) {
		console.error(
			`Still flagged after cargo update (needs a dependency change or a reasoned ignore in .cargo/audit.toml):\n  ${left.join("\n  ")}`,
		)
		process.exitCode = 1
	}
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	const [cmd, arg] = process.argv.slice(2)
	try {
		if (cmd === "gate") gate(arg)
		else if (cmd === "fix") fix()
		else {
			console.error("usage: cargo-drift.mjs gate <root|reebe|wasm> | fix")
			process.exitCode = 2
		}
	} catch (e) {
		console.error(`::error::${e instanceof Error ? e.message : e}`)
		process.exitCode = 1
	}
}
