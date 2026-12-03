import { readFileSync } from "node:fs"
import { gzipSync } from "node:zlib"
import { beforeAll, describe, expect, it } from "vitest"
import { type Compiler, loadCompiler } from "../src/index.js"

const WASM = new URL("../src/generated/bpmnkit_codegen_wasm_bg.wasm", import.meta.url)
const CASES = new URL("../../../crates/bpmnkit-codegen/tests/process/", import.meta.url)
const read = (name: string, file: string) => readFileSync(new URL(`${name}/${file}`, CASES), "utf8")

let c: Compiler
beforeAll(async () => {
	c = await loadCompiler(readFileSync(WASM))
})

describe("compile-wasm", () => {
	it("stays within the size budget (< 1.5 MB gzip)", () => {
		expect(gzipSync(readFileSync(WASM)).length).toBeLessThan(1.5 * 1024 * 1024)
	})

	it("generate returns the project files for a valid model", () => {
		const r = c.generate(read("and-fork-join", "input.bpmn"))
		expect(r.ok).toBe(true)
		if (!r.ok) return
		const paths = r.files.map((f) => f.path)
		expect(paths).toContain("Cargo.toml")
		expect(paths).toContain("src/process.rs")
		expect(r.files.find((f) => f.path === "src/process.rs")?.content).toContain("@generated")
		expect(c.check(read("and-fork-join", "input.bpmn"))).toEqual([])
	})

	it("passes DMN files and options through", () => {
		const dmn = [{ name: "approve.dmn", content: read("script-rule", "approve.dmn") }]
		const r = c.generate(read("script-rule", "input.bpmn"), dmn)
		expect(r.ok).toBe(true)
		if (r.ok) expect(r.files.map((f) => f.path)).toContain("resources/approve.dmn")
		const http = c.generate(read("and-fork-join", "input.bpmn"), [], { http: true })
		expect(http.ok && http.files.find((f) => f.path === "Cargo.toml")?.content).toContain("http")
	})

	it("reports diagnostics with element ids", () => {
		const bad = read("diag-unsupported", "input.bpmn")
		const diags = c.check(bad)
		expect(diags.length).toBeGreaterThan(0)
		expect(diags[0]).toMatchObject({ kind: "unsupported" })
		expect(diags[0]?.elementId).toBeTruthy()
		const r = c.generate(bad)
		expect(r.ok).toBe(false)
	})

	it("reports unparseable XML as a diagnostic, not a throw", () => {
		expect(c.check("<nope")[0]).toMatchObject({ kind: "invalid" })
	})
})
