// @vitest-environment happy-dom
import type { CanvasApi } from "@bpmnkit/canvas"
import type { BpmnDefinitions } from "@bpmnkit/core"
import { describe, expect, it, vi } from "vitest"
import { createConfigPanelPlugin } from "../../src/config-panel/index.js"

function show(docsUrl: string): HTMLElement {
	document.body.innerHTML = ""
	const container = document.createElement("div")
	document.body.appendChild(container)
	const handlers = new Map<string, (arg: unknown) => void>()
	const plugin = createConfigPanelPlugin({
		getDefinitions: () => ({ processes: [] }) as unknown as BpmnDefinitions,
		applyChange: vi.fn(),
	})
	plugin.registerSchema(
		"serviceTask",
		{
			title: "T",
			docsUrl,
			groups: [
				{
					id: "g",
					label: "G",
					fields: [
						{
							key: "a",
							label: "A",
							type: "text",
							docsUrl,
							hint: 'See <a href="https://e.test/">docs</a><img src="a.png" onerror="x()">',
						},
					],
				},
			],
		},
		{ read: () => ({}), write: (defs) => defs },
	)
	plugin.install({
		container,
		viewportEl: document.createElementNS("http://www.w3.org/2000/svg", "g"),
		getShapes: () => [{ id: "t", flowElement: { id: "t", type: "serviceTask" } }],
		getEdges: () => [],
		on: (event: string, handler: (arg: unknown) => void) => {
			handlers.set(event, handler)
			return () => {}
		},
		emit: vi.fn(),
	} as unknown as CanvasApi)
	handlers.get("editor:select")?.(["t"])
	return document.body
}

describe("config panel template content", () => {
	it("keeps links in hints and renders other markup as inert", () => {
		const hint = show("https://e.test/d").querySelector(".bpmnkit-cfg-field-hint")
		expect(hint?.querySelector("a")?.getAttribute("href")).toBe("https://e.test/")
		expect(hint?.querySelector("img")?.hasAttribute("onerror")).toBe(false)
	})

	it("links web documentation URLs", () => {
		const body = show("https://e.test/d")
		for (const cls of [".bpmnkit-cfg-docs-link", ".bpmnkit-cfg-field-docs"]) {
			expect(body.querySelector(cls)?.getAttribute("href")).toBe("https://e.test/d")
		}
	})

	it("renders no documentation link for other URL schemes", () => {
		const body = show("javascript:void 0")
		expect(body.querySelector(".bpmnkit-cfg-field-hint")).not.toBeNull()
		expect(body.querySelector(".bpmnkit-cfg-docs-link, .bpmnkit-cfg-field-docs")).toBeNull()
	})
})
