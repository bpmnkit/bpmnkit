import { describe, expect, it } from "vitest"
import { applyAutoLayout } from "../src/bpmn/auto-layout.js"
import { diffBpmn } from "../src/bpmn/bpmn-diff.js"
import { parseBpmn } from "../src/bpmn/bpmn-parser.js"
import { renderDiffHtml } from "../src/bpmn/diff-html.js"
import { semanticHash } from "../src/bpmn/semantic-hash.js"
import { exportSvg } from "../src/bpmn/svg.js"
import { validateDeployable } from "../src/bpmn/zeebe-validate/index.js"

const parse = (process: string, rest = "") =>
	parseBpmn(
		`<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" xmlns:dc="http://www.omg.org/spec/DD/20100524/DC" xmlns:bioc="http://bpmn.io/schema/bpmn/biocolor/1.0" id="D" targetNamespace="x"><bpmn:process id="P" isExecutable="true">${process}</bpmn:process>${rest}</bpmn:definitions>`,
	)

const flow = (id: string, from: string, to: string) =>
	`<bpmn:sequenceFlow id="${id}" sourceRef="${from}" targetRef="${to}"/>`

describe("documents with unusual content", { timeout: 30_000 }, () => {
	it("lays out a sub-process whose child repeats its id", () => {
		const defs = parse(
			`<bpmn:subProcess id="s"><bpmn:task id="s"/></bpmn:subProcess>${flow("s", "s", "s")}`,
		)
		expect(applyAutoLayout(defs).diagrams.length).toBe(1)
	})

	it("lays out a very wide fork and join", { timeout: 10_000 }, () => {
		let body = `<bpmn:startEvent id="s"/><bpmn:parallelGateway id="g"/><bpmn:parallelGateway id="j"/>${flow("in", "s", "g")}`
		for (let i = 0; i < 1200; i++) {
			body += `<bpmn:task id="t${i}"/>${flow(`a${i}`, "g", `t${i}`)}${flow(`b${i}`, `t${i}`, "j")}`
		}
		expect(applyAutoLayout(parse(body)).diagrams.length).toBe(1)
	})

	it("draws the theme colour in place of a DI colour that is not a colour", () => {
		const defs = parse(
			`<bpmn:task id="t"/><bpmn:task id="u"/>`,
			`<bpmndi:BPMNDiagram id="d"><bpmndi:BPMNPlane id="pl" bpmnElement="P"><bpmndi:BPMNShape id="t_di" bpmnElement="t" bioc:fill="&quot;/&gt;&lt;g id=&quot;x" bioc:stroke="url(other.svg#p)"><dc:Bounds x="0" y="0" width="100" height="80"/></bpmndi:BPMNShape><bpmndi:BPMNShape id="u_di" bpmnElement="u" bioc:fill="rgb(1, 2, 3)" bioc:stroke="#abcdef"><dc:Bounds x="200" y="0" width="100" height="80"/></bpmndi:BPMNShape></bpmndi:BPMNPlane></bpmndi:BPMNDiagram>`,
		)
		const svg = exportSvg(defs, { colors: "di" })
		expect(svg).not.toContain(`<g id="x`)
		expect(svg).not.toContain("url(other.svg")
		expect(svg).toContain("fill:rgb(1, 2, 3);stroke:#abcdef")
	})

	it("shows an attribute named like an object member in a diff", () => {
		const before = parse(`<bpmn:task id="t" z="1" constructor="1"/>`)
		const after = parse(`<bpmn:task id="t" z="1"/>`)
		const diff = diffBpmn(before, after)
		expect(diff.changes[0]?.fields).toEqual([
			{ path: "unknownAttributes/constructor", before: "1" },
		])
		expect(renderDiffHtml(before, after, diff, { autoLayout: true })).toContain("(none)")
	})

	it("validates a long unclosed quoted run in a comment in linear time", () => {
		const source = `=&quot;a&quot; // ${"\\&quot;".repeat(200_000)}`
		const defs = parse(
			`<bpmn:serviceTask id="t"><bpmn:extensionElements><zeebe:ioMapping><zeebe:input source="${source}" target="a"/></zeebe:ioMapping></bpmn:extensionElements></bpmn:serviceTask>`,
		)
		expect(validateDeployable(defs).length).toBeGreaterThan(0)
	})

	it("validates a long run of digits as a timer value in linear time", () => {
		const defs = parse(
			`<bpmn:startEvent id="s"><bpmn:timerEventDefinition><bpmn:timeDuration>${"1".repeat(200_000)}x</bpmn:timeDuration></bpmn:timerEventDefinition></bpmn:startEvent>`,
		)
		expect(validateDeployable(defs).length).toBeGreaterThan(0)
	})

	it("validates a long run of digits as a task priority in linear time", () => {
		const defs = parse(
			`<bpmn:userTask id="t"><bpmn:extensionElements><zeebe:userTask/><zeebe:priorityDefinition priority="${"1".repeat(200_000)}x"/></bpmn:extensionElements></bpmn:userTask>`,
		)
		expect(validateDeployable(defs).some((f) => f.id.includes("user-task-priority"))).toBe(true)
	})

	it(
		"validates many events that each reference a message in linear time",
		{ timeout: 10_000 },
		() => {
			const n = 10_000
			let body = ""
			let messages = ""
			for (let i = 0; i < n; i++) {
				body += `<bpmn:intermediateCatchEvent id="e${i}"><bpmn:messageEventDefinition messageRef="m${i}"/></bpmn:intermediateCatchEvent>`
				messages += `<bpmn:message id="m${i}" name="m${i}"/>`
			}
			expect(validateDeployable(parse(body, messages)).length).toBeGreaterThan(0)
		},
	)

	it("hashes deeply nested sub-processes, whatever order their children are in", () => {
		const nested = (first: boolean) => {
			let body = `<bpmn:task id="t"/>`
			for (let i = 0; i < 700; i++) {
				const task = `<bpmn:task id="t${i}"/>`
				body = `<bpmn:subProcess id="s${i}">${first ? task + body : body + task}</bpmn:subProcess>`
			}
			return parse(body)
		}
		expect(semanticHash(nested(true))).toBe(semanticHash(nested(false)))
	})
})
