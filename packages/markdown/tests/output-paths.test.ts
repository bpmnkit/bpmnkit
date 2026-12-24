import { execFileSync } from "node:child_process"
import {
	existsSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	readdirSync,
	rmSync,
	symlinkSync,
	writeFileSync,
} from "node:fs"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { pathToFileURL } from "node:url"
import { afterEach, beforeEach, describe, expect, it } from "vitest"
import { prerenderMarkdown } from "../src/index.js"
import { COMPACT } from "./fixtures.js"

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href
const block = (file: string) => `\`\`\`bpmn-compact file=${file}\n${COMPACT}\n\`\`\`\n`
const XML = `<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" targetNamespace="x"><process id="p"><startEvent id="s"/></process></definitions>`
const region = (path: string) =>
	`<!-- bpmnkit-md:begin ${path} -->\n\`\`\`bpmn-compact\n${COMPACT}\n\`\`\`\n<!-- bpmnkit-md:end -->\n`

const REFUSED = [
	"/tmp/a.svg",
	"C:/a.svg",
	"c:a.svg",
	"\\\\host\\share\\a.svg",
	"img\\a.svg",
	"a\0.svg",
	"a.txt",
	".npmrc",
	"a.svg.sh",
]

describe("prerenderMarkdown output paths", () => {
	it.each(REFUSED)("refuses %j from a fence attribute", (path) => {
		expect(() => prerenderMarkdown(block(path))).toThrow(/output path/)
	})

	it.each(REFUSED.filter((p) => !/\s/.test(p)))("refuses %j from a begin marker", (path) => {
		expect(() => prerenderMarkdown(region(path))).toThrow(/output path/)
	})

	it("keeps relative .svg paths, also into a parent directory", () => {
		const { files } = prerenderMarkdown(block("../img/x.svg"))
		expect(files[0]?.path).toBe("../img/x.svg")
	})

	it("puts the diagram title and description on one line", () => {
		const json = JSON.stringify({
			id: "P",
			elements: [{ id: "s", type: "startEvent", name: "one\ntwo\r\n\u0007three" }],
			flows: [],
		})
		const { files, markdown } = prerenderMarkdown(
			`\`\`\`bpmn-compact title="a\tb"\n${json}\n\`\`\`\n`,
		)
		expect(/<desc[^>]*>([^<]*)<\/desc>/.exec(files[0]?.svg ?? "")?.[1]).toBe(
			"BPMN process diagram. Steps: one two three.",
		)
		expect(markdown).toContain("![a b](")
	})
})

// Each test starts the CLI in a new process, which takes seconds on a loaded runner.
describe("bpmnkit-md output directory", { timeout: 30_000 }, () => {
	let base: string
	let repo: string

	beforeEach(() => {
		base = mkdtempSync(join(tmpdir(), "bkmd-"))
		repo = join(base, "repo")
		mkdirSync(join(repo, "docs"), { recursive: true })
		mkdirSync(join(base, "outside"))
	})
	afterEach(() => rmSync(base, { recursive: true, force: true }))

	const cli = (cwd: string, ...args: string[]) =>
		execFileSync(process.execPath, ["--import", TSX, join(__dirname, "../src/cli.ts"), ...args], {
			cwd,
			encoding: "utf8",
			stdio: "pipe",
		})

	it("writes into a parent of the Markdown file that is inside the working directory", () => {
		writeFileSync(join(repo, "docs/a.md"), block("../img/x.svg"))
		cli(repo, "docs/a.md")
		expect(existsSync(join(repo, "img/x.svg"))).toBe(true)
	})

	it("writes below the Markdown file when run from elsewhere", () => {
		writeFileSync(join(repo, "docs/a.md"), block("img/x.svg"))
		cli(join(base, "outside"), "../repo/docs/a.md")
		expect(existsSync(join(repo, "docs/img/x.svg"))).toBe(true)
	})

	it("writes nothing when a path leaves both directories", () => {
		const source = `${block("ok.svg")}\n${block("../../outside/x.svg")}`
		writeFileSync(join(repo, "docs/a.md"), source)
		expect(() => cli(repo, "docs/a.md")).toThrow(/outside the working directory/)
		expect(existsSync(join(base, "outside/x.svg"))).toBe(false)
		expect(existsSync(join(repo, "docs/ok.svg"))).toBe(false)
		expect(readFileSync(join(repo, "docs/a.md"), "utf8")).toBe(source)
	})

	it("accepts an --out-dir outside both directories", () => {
		writeFileSync(join(repo, "docs/a.md"), `\`\`\`bpmn-compact\n${COMPACT}\n\`\`\`\n`)
		cli(join(repo, "docs"), "a.md", "--out-dir", "../../outside/new")
		expect(readdirSync(join(base, "outside/new"))).toHaveLength(1)
	})

	it("does not follow a linked directory out", () => {
		symlinkSync(join(base, "outside"), join(repo, "docs/img"))
		writeFileSync(join(repo, "docs/a.md"), block("img/deeper/x.svg"))
		expect(() => cli(repo, "docs/a.md")).toThrow(/outside the working directory/)
		expect(existsSync(join(base, "outside/deeper"))).toBe(false)
	})

	it.each(["present", "absent"])("does not follow a linked file out (target %s)", (state) => {
		const target = join(base, "outside/t.svg")
		if (state === "present") writeFileSync(target, "keep")
		symlinkSync(target, join(repo, "docs/x.svg"))
		writeFileSync(join(repo, "docs/a.md"), block("x.svg"))
		expect(() => cli(repo, "docs/a.md")).toThrow(/outside the working directory/)
		expect(existsSync(target) ? readFileSync(target, "utf8") : "keep").toBe("keep")
		expect(existsSync(target)).toBe(state === "present")
	})

	it("does not write a .bpmn file's image through a link that leads out", () => {
		const target = join(base, "outside/t.svg")
		writeFileSync(target, "keep")
		symlinkSync(target, join(repo, "docs/a.svg"))
		writeFileSync(join(repo, "docs/a.bpmn"), XML)
		expect(() => cli(repo, "docs/a.bpmn")).toThrow(/outside the working directory/)
		expect(readFileSync(target, "utf8")).toBe("keep")
		rmSync(join(repo, "docs/a.svg"))
		cli(repo, "docs/a.bpmn")
		expect(readFileSync(join(repo, "docs/a.svg"), "utf8")).toContain("<svg")
	})

	it.each(["a.md", "a.bpmn"])(
		"does not write %s output through a link to another kind of file",
		(name) => {
			const target = join(repo, "package.json")
			writeFileSync(target, "keep")
			symlinkSync(target, join(repo, "docs/a.svg"))
			writeFileSync(join(repo, "docs", name), name === "a.md" ? block("a.svg") : XML)
			expect(() => cli(repo, `docs/${name}`)).toThrow(/not an \.svg/)
			expect(readFileSync(target, "utf8")).toBe("keep")
		},
	)
})
