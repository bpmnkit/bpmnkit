// @vitest-environment happy-dom
import { describe, expect, it } from "vitest"
import { BpmnCanvas } from "../src/canvas.js"
import { isPlainColor } from "../src/color.js"

const xml = (fill: string, stroke: string) => `<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL"
  xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" xmlns:dc="http://www.omg.org/spec/DD/20100524/DC"
  xmlns:bioc="http://bpmn.io/schema/bpmn/biocolor/1.0" id="d" targetNamespace="t">
  <bpmn:process id="proc"><bpmn:task id="t"/></bpmn:process>
  <bpmndi:BPMNDiagram id="dg"><bpmndi:BPMNPlane id="pl" bpmnElement="proc">
    <bpmndi:BPMNShape id="s" bpmnElement="t" bioc:fill="${fill}" bioc:stroke="${stroke}">
      <dc:Bounds x="0" y="0" width="100" height="80"/>
    </bpmndi:BPMNShape>
  </bpmndi:BPMNPlane></bpmndi:BPMNDiagram>
</bpmn:definitions>`

function styleFor(fill: string, stroke: string): string | null {
	const container = document.createElement("div")
	document.body.appendChild(container)
	const canvas = new BpmnCanvas({ container, xml: xml(fill, stroke), grid: false })
	const style = container.querySelector(".bpmnkit-shape rect")?.getAttribute("style") ?? null
	canvas.destroy()
	container.remove()
	return style
}

describe("colours from the diagram", () => {
	it.each([
		"#fff",
		"#BBDEFBcc",
		"red",
		"currentColor",
		"rgb(1, 2, 3)",
		"rgba(0,0,0,.5)",
		"hsl(120deg 50% 50% / 50%)",
		"oklch(0.7 0.1 -30)",
		"color(display-p3 1 0.5 0)",
		"var(--bpmnkit-fg)",
		"var(--bpmnkit-fg, #1a1a2e)",
		"var(--a, var(--b, rgb(0, 0, 0)))",
	])("accepts %s", (c) => {
		expect(isPlainColor(c)).toBe(true)
	})

	it.each([
		"",
		"red; cursor: auto",
		"url(a.svg#b)",
		"var(--a, url(a))",
		"rgb(url(a))",
		"red\\",
		"a{b}",
		"#zz",
		"image-set('a')",
		"var(--a) url(a)",
	])("drops %j", (c) => {
		expect(isPlainColor(c)).toBe(false)
	})

	it("applies plain colours and leaves out the rest", () => {
		expect(styleFor("#ff0000", "blue")).toBe("fill: #ff0000; stroke: blue")
		expect(styleFor("red; cursor: url(a.png), auto", "blue")).toBe("stroke: blue")
		expect(styleFor("url(a.svg#b)", "red;x:y")).toBeNull()
	})
})
