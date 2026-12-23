// @vitest-environment happy-dom
import { readFileSync } from "node:fs"
import { resolve } from "node:path"
import { afterEach, describe, expect, it, vi } from "vitest"
import { BpmnEditor } from "../src/editor.js"
import { SHORTCUTS, initEditorHud } from "../src/hud.js"
import { EditorStateMachine } from "../src/state-machine.js"

const XML = `<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL"
  xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI"
  xmlns:dc="http://www.omg.org/spec/DD/20100524/DC"
  id="Definitions_1" targetNamespace="http://bpmn.io/schema/bpmn">
  <bpmn:process id="proc" isExecutable="true">
    <bpmn:startEvent id="start" name="Start"/>
  </bpmn:process>
  <bpmndi:BPMNDiagram id="d"><bpmndi:BPMNPlane id="p" bpmnElement="proc">
    <bpmndi:BPMNShape id="s_start" bpmnElement="start">
      <dc:Bounds x="100" y="100" width="36" height="36"/>
    </bpmndi:BPMNShape>
  </bpmndi:BPMNPlane></bpmndi:BPMNDiagram>
</bpmn:definitions>`

let editor: BpmnEditor | undefined
afterEach(() => {
	editor?.destroy()
	editor = undefined
	vi.restoreAllMocks()
})

function mount(): { host: HTMLElement; svg: SVGSVGElement } {
	const container = document.createElement("div")
	document.body.appendChild(container)
	editor = new BpmnEditor({ container, xml: XML, grid: false })
	const mk = (id: string) => Object.assign(document.createElement("button"), { id })
	initEditorHud(editor, {
		optimizeButton: mk("plug-optimize"),
		aiButton: mk("plug-ai"),
		playButton: mk("plug-play"),
		rawModeButton: mk("plug-raw"),
		asciiButton: mk("plug-ascii"),
		onToggleSidebar: () => {},
	})
	const svg = container.querySelector("svg")
	const host = svg?.parentElement
	if (!svg || !host) throw new Error("no editor host")
	return { host, svg }
}

describe("HUD shortcut help", () => {
	it("lists only shortcuts that something handles", () => {
		const { host, svg } = mount()
		const dblClick = vi.spyOn(EditorStateMachine.prototype, "onDblClick")
		for (const [keys, , probe] of SHORTCUTS) {
			if (Array.isArray(probe)) {
				for (const init of probe) {
					const ev = new KeyboardEvent("keydown", { ...init, bubbles: true, cancelable: true })
					host.dispatchEvent(ev)
					expect(ev.defaultPrevented, `${keys}: ${JSON.stringify(init)}`).toBe(true)
				}
			} else if ("pointer" in probe) {
				svg.dispatchEvent(new MouseEvent(probe.pointer, { bubbles: true }))
				expect(dblClick, keys).toHaveBeenCalled()
			} else {
				const file = resolve(import.meta.dirname, `../../plugins/src/${probe.plugin}/index.ts`)
				const src = readFileSync(file, "utf8")
				expect(src, keys).toContain(`e.key === "${keys.slice(-1).toLowerCase()}"`)
			}
		}
	})

	it("V and H switch to the select and hand tools", () => {
		const { host } = mount()
		const tools: string[] = []
		editor?.on("editor:tool", (t) => tools.push(t))
		host.dispatchEvent(new KeyboardEvent("keydown", { key: "h", bubbles: true }))
		host.dispatchEvent(new KeyboardEvent("keydown", { key: "v", bubbles: true }))
		expect(tools).toEqual(["pan", "select"])
	})
})
