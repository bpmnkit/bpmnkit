#!/usr/bin/env node
/**
 * Builds crates/bpmnkit-codegen-wasm to wasm32 with wasm-pack (`--target web`, `--no-pack`) into
 * src/generated. wasm-pack, not a bare wasm-bindgen: CI and scripts/install-wasm-pack.sh already
 * provide it, and it fetches the wasm-bindgen CLI matching Cargo.lock, which nothing else installs.
 * Skips when src/generated is newer than every Rust source of the crate and its dependencies.
 *
 * Needs: `rustup target add wasm32-unknown-unknown` and wasm-pack (scripts/install-wasm-pack.sh).
 */
import { spawnSync } from "node:child_process"
import { existsSync, mkdirSync, readdirSync, statSync } from "node:fs"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

const ROOT = fileURLToPath(new URL("../../..", import.meta.url))
const OUT = fileURLToPath(new URL("../src/generated", import.meta.url))
const WASM = join(OUT, "bpmnkit_codegen_wasm_bg.wasm")

function newest(dir) {
	let t = 0
	for (const e of readdirSync(dir, { withFileTypes: true })) {
		const p = join(dir, e.name)
		if (e.isDirectory()) {
			if (e.name !== "tests" && e.name !== "node_modules") t = Math.max(t, newest(p))
		} else if (e.name.endsWith(".rs") || e.name === "Cargo.toml")
			t = Math.max(t, statSync(p).mtimeMs)
	}
	return t
}

const crates = [
	"bpmnkit-codegen-wasm",
	"bpmnkit-codegen",
	"bpmnkit-bpmn",
	"bpmnkit-xml",
	"bpmnkit-feel",
	"bpmnkit-jobspec",
	"bpmnkit-spec",
	"bpmnkit-dmn",
]
const sources = Math.max(
	statSync(join(ROOT, "Cargo.lock")).mtimeMs,
	...crates
		.filter((c) => existsSync(join(ROOT, "crates", c)))
		.map((c) => newest(join(ROOT, "crates", c))),
)
if (existsSync(WASM) && statSync(WASM).mtimeMs > sources) process.exit(0)

function run(cmd, args) {
	const r = spawnSync(cmd, args, { cwd: ROOT, stdio: "inherit" })
	if (r.error?.code === "ENOENT") {
		console.error(
			`${cmd} not found. See the header of packages/compile-wasm/scripts/build-wasm.mjs.`,
		)
		process.exit(1)
	}
	if (r.status !== 0) process.exit(r.status ?? 1)
}

mkdirSync(OUT, { recursive: true })
run("wasm-pack", [
	"build",
	"crates/bpmnkit-codegen-wasm",
	"--release",
	"--target",
	"web",
	"--no-pack",
	"--out-dir",
	OUT,
	"--out-name",
	"bpmnkit_codegen_wasm",
	"--",
	"--locked",
])
