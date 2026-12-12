import { execFile } from "node:child_process"
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { promisify } from "node:util"
import { afterAll, beforeAll, describe, expect, it } from "vitest"
import type { Payload } from "../src/contract.js"
import { mount } from "../src/mount.js"

// The page is written by the Rust binary (`landkit export html`), so this checks the real payload.
// Async on purpose: a sync `cargo run` blocks the worker for minutes under load, so vitest's RPC
// heartbeat times out ("Timeout calling onTaskUpdate").
const run = promisify(execFile)
const here = dirname(fileURLToPath(import.meta.url))
const repo = resolve(here, "../../..")
const detailed = resolve(repo, "crates/landkit-core/tests/fixtures/detailed")

let html = ""
let payload: Payload
let bin = ""

beforeAll(async () => {
	const out = resolve(mkdtempSync(`${tmpdir()}/lk-e2e-`), "page.html")
	// Build once, then run the binary: `cargo run` per test file would race other cargo users on
	// the build lock, and the turbo `build:landkit` task normally has it warm already.
	const cargo = { cwd: repo, maxBuffer: 1 << 26, timeout: 540_000 }
	await run("cargo", ["build", "-q", "-p", "landkit", "--bin", "landkit"], cargo)
	const meta = await run("cargo", ["metadata", "--no-deps", "--format-version", "1"], cargo)
	const target = (JSON.parse(meta.stdout) as { target_directory: string }).target_directory
	bin = resolve(target, "debug", process.platform === "win32" ? "landkit.exe" : "landkit")
	await run(bin, ["--root", detailed, "export", "html", "-o", out], {
		cwd: repo,
		maxBuffer: 1 << 26,
		timeout: 60_000,
	})
	html = readFileSync(out, "utf8")
	const m = /<script type="application\/json" id="lk-data">([\s\S]*?)<\/script>/.exec(html)
	payload = JSON.parse(m?.[1] ?? "null") as Payload
}, 600_000)

afterAll(() => {
	document.body.innerHTML = ""
})

describe("viewer on the Rust-written payload", () => {
	it("is a v1 payload with every view", () => {
		expect(payload.landkit).toBe(1)
		expect(payload.live).toBe(false)
		expect(Object.keys(payload.views).sort()).toEqual(Object.keys(payload.model.views).sort())
	})

	it("mounts and shows each view's nodes", () => {
		location.hash = ""
		document.body.innerHTML = '<div id="lk-app"></div>'
		const host = document.getElementById("lk-app") as HTMLElement
		const viewer = mount(host, payload)
		for (const [id, v] of Object.entries(payload.views)) {
			viewer.store.set({ view: id })
			const svg = host.querySelector("svg.lk-view")
			expect(svg?.getAttribute("data-view")).toBe(id)
			const shown = [...host.querySelectorAll(".lk-node")].map((n) => n.getAttribute("data-id"))
			for (const n of v.nodes) expect(shown, `${id}: ${n}`).toContain(n)
		}
		viewer.destroy()
	})

	it("embeds the viewer, both stylesheets and no external URL", () => {
		expect(html).toContain("--bpmnkit-ds-")
		expect(html).toContain(".lk-node")
		const shell = html.replace(/<script type="application\/json"[\s\S]*?<\/script>/, "")
		expect(shell.replaceAll("http://www.w3.org/2000/svg", "")).not.toMatch(/https?:\/\//)
	})
})

describe("hostile titles from the real binary", () => {
	// mount() assigns the payload SVG with innerHTML; Rust is the only escaper, so guard it here.
	it("never become elements or attributes in the DOM", async () => {
		const root = mkdtempSync(`${tmpdir()}/lk-xss-`)
		mkdirSync(root, { recursive: true })
		const evil1 = "<img src=x onerror=alert(1)>"
		const evil2 = '"><script>window.__pwned=1</script>'
		writeFileSync(
			resolve(root, "main.land"),
			`landscape "L" {}\nsystem a "${evil1.replaceAll('"', '\\"')}"\nsystem b "${evil2.replaceAll('"', '\\"')}"\na -> b\n`,
		)
		const out = resolve(root, "page.html")
		await run(bin, ["--root", root, "export", "html", "-o", out], {
			cwd: repo,
			maxBuffer: 1 << 26,
			timeout: 60_000,
		})
		const m = /<script type="application\/json" id="lk-data">([\s\S]*?)<\/script>/.exec(
			readFileSync(out, "utf8"),
		)
		const p = JSON.parse(m?.[1] ?? "null") as Payload
		location.hash = ""
		document.body.innerHTML = '<div id="lk-app"></div>'
		const host = document.getElementById("lk-app") as HTMLElement
		const viewer = mount(host, p)
		viewer.store.set({ view: "index" })
		expect(host.querySelectorAll("img, script, [onerror]").length).toBe(0)
		for (const el of host.querySelectorAll("svg *")) {
			for (const a of el.getAttributeNames())
				expect(a.startsWith("on"), `${el.tagName} ${a}`).toBe(false)
		}
		// The text survives as text, so the titles were escaped rather than dropped.
		const text = (host.textContent ?? "").replace(/\s+/g, "")
		expect(text).toContain(evil1.replace(/\s+/g, ""))
		expect(text).toContain(evil2.replace(/\s+/g, ""))
		expect((window as unknown as { __pwned?: number }).__pwned).toBeUndefined()
		viewer.destroy()
	})
})
