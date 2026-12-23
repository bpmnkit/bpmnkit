// @vitest-environment happy-dom
import type { FormDefinition } from "@bpmnkit/core"
import { describe, expect, it } from "vitest"
import { FormViewer } from "../../src/form-viewer/index.js"

describe("form viewer html component", () => {
	it("renders active markup in the content as inert", () => {
		const container = document.createElement("div")
		new FormViewer({ container }).load({
			type: "default",
			id: "f",
			components: [{ type: "html", id: "h", content: '<p onclick="x()">hi</p><iframe></iframe>' }],
		} as unknown as FormDefinition)
		expect(container.querySelector(".fv-html")?.innerHTML).toBe("<p>hi</p>")
	})
})
