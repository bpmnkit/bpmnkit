// @vitest-environment happy-dom
import { describe, expect, it } from "vitest"
import { BpmnEditor } from "../src/editor.js"
import { initEditorHud } from "../src/hud.js"

const xml = (fill: string) => `<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL"
  xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" xmlns:dc="http://www.omg.org/spec/DD/20100524/DC"
  xmlns:bioc="http://bpmn.io/schema/bpmn/biocolor/1.0" id="d" targetNamespace="t">
  <bpmn:process id="proc"><bpmn:task id="t"/></bpmn:process>
  <bpmndi:BPMNDiagram id="dg"><bpmndi:BPMNPlane id="pl" bpmnElement="proc">
    <bpmndi:BPMNShape id="s" bpmnElement="t" bioc:fill="${fill}">
      <dc:Bounds x="100" y="100" width="100" height="80"/>
    </bpmndi:BPMNShape>
  </bpmndi:BPMNPlane></bpmndi:BPMNDiagram>
</bpmn:definitions>`

function swatchStyle(fill: string): string {
	const container = document.createElement("div")
	document.body.appendChild(container)
	const editor = new BpmnEditor({ container, xml: xml(fill), grid: false })
	initEditorHud(editor, {})
	editor.setSelection(["t"])
	const swatch = document.querySelector<HTMLElement>(".bpmnkit-color-swatch.active")
	const style = swatch?.getAttribute("style") ?? ""
	editor.destroy()
	document.body.innerHTML = ""
	return style
}

describe("current colour swatch", () => {
	it("shows a plain colour", () => {
		expect(swatchStyle("#bbdefb")).toContain("#bbdefb")
	})

	it("takes nothing but a colour from the diagram", () => {
		const style = swatchStyle("url(a.png) red")
		expect(style).not.toContain("url(")
	})
})
