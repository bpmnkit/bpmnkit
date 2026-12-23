import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { callTool } from "../src/aikit-mcp.js"

let dir: string
let fetchMock: ReturnType<typeof vi.fn>

beforeEach(() => {
	dir = mkdtempSync(join(tmpdir(), "aikit-files-"))
	mkdirSync(join(dir, "out"))
	fetchMock = vi.fn(async (url: string) =>
		url.endsWith("/chat")
			? new Response(
					'data: {"type":"json","json":"{}"}\n\ndata: {"type":"xml","xml":"<definitions/>"}\n\n',
				)
			: new Response("{}"),
	)
	vi.stubGlobal("fetch", fetchMock)
	vi.spyOn(process.stderr, "write").mockReturnValue(true)
})
afterEach(() => {
	vi.unstubAllGlobals()
	vi.restoreAllMocks()
	rmSync(dir, { recursive: true, force: true })
})

function model(id: string): string {
	const path = join(dir, "p.bpmn")
	writeFileSync(
		path,
		`<?xml version="1.0"?><bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="D" targetNamespace="x"><bpmn:process id="P" isExecutable="true"><bpmn:userTask id="u"><bpmn:extensionElements><zeebe:formDefinition formId="${id}"/></bpmn:extensionElements></bpmn:userTask><bpmn:businessRuleTask id="b"><bpmn:extensionElements><zeebe:calledDecision decisionId="${id}" resultVariable="r"/></bpmn:extensionElements></bpmn:businessRuleTask></bpmn:process></bpmn:definitions>`,
	)
	return path
}

describe("form_create and dmn_create file names", () => {
	it("writes a file named after a plain id", async () => {
		const args = { bpmnPath: model("order-1.v2"), outputDir: join(dir, "out") }
		await callTool("form_create", args)
		await callTool("dmn_create", args)
		expect(readdirSync(join(dir, "out")).sort()).toEqual(["order-1.v2.dmn", "order-1.v2.form"])
		expect(readFileSync(join(dir, "out", "order-1.v2.form"), "utf8")).toBe("{}")
	})

	it("refuses an id that is not a plain file name before asking for content", async () => {
		for (const id of ["../x", "a/b", "a\\b", "..", "."]) {
			const args = { bpmnPath: model(id), outputDir: join(dir, "out") }
			await expect(callTool("form_create", args), id).rejects.toThrow(/plain file name/)
			await expect(callTool("dmn_create", args), id).rejects.toThrow(/plain file name/)
		}
		expect(fetchMock).not.toHaveBeenCalled()
		expect(readdirSync(join(dir, "out"))).toEqual([])
	})
})

describe("bpmn_deploy with validate: false", () => {
	it("sends only model files", async () => {
		const deploy = (name: string) => {
			writeFileSync(join(dir, name), "content")
			return callTool("bpmn_deploy", { path: join(dir, name), target: "local", validate: false })
		}
		for (const name of ["notes.txt", "key", ".bpmn"]) {
			await expect(deploy(name), name).rejects.toThrow(/\.bpmn, \.dmn and \.form/)
		}
		expect(fetchMock).not.toHaveBeenCalled()
		for (const name of ["a.bpmn", "a.dmn", "a.form", "B.BPMN"]) await deploy(name)
		expect(fetchMock).toHaveBeenCalledTimes(4)
	})
})
