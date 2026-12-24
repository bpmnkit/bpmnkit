import { describe, expect, it } from "vitest"
import { translateJuelToFeel } from "../src/bpmn/camunda7/juel.js"
import { createCompactStream } from "../src/bpmn/compact-stream.js"
import { FlowEdges } from "../src/bpmn/flow-edges.js"
import { Bpmn } from "../src/bpmn/index.js"
import { parseProcessDelta } from "../src/bpmn/process-delta.js"
import { duration, parseProcessText } from "../src/bpmn/process-text.js"
import { generateProcessTypes } from "../src/bpmn/process-types.js"
import { validateDeployableXml } from "../src/bpmn/zeebe-validate/index.js"
import { preserveJsonFormatting } from "../src/json/json-patch.js"
import { align } from "../src/xml/align.js"
import { preserveFormatting } from "../src/xml/xml-patch.js"

/** Joins `count` pieces. */
const many = (count: number, piece: (index: number) => string, separator = "") =>
	Array.from({ length: count }, (_, index) => piece(index)).join(separator)

// Sizes at which work that grows with the square of the input runs into the test timeout.
const GAP = " ".repeat(300_000)

describe("process text of any length is read in linear time", { timeout: 30_000 }, () => {
	it.each([
		["spaces before a word", `a${GAP}b`],
		["spaces after an arrow", `a >${GAP}?`],
		["spaces in a name without brackets", `a > end x${GAP}y`],
		["spaces in a bracket that is not closed", `a[task x${GAP}y`],
		["spaces in a name", `a[task x${GAP}y]`],
		["spaces in an attribute", `a[task A | in.x=1${GAP}y]`],
		["spaces after a lane id", `lane a${GAP}?`],
		["spaces in a connector input", `a[service A]\nwith a: slack | x=1${GAP}?`],
	])("%s", (_, text) => {
		expect(parseProcessText(text).diagram.processes).toHaveLength(1)
	})

	it("a delta line with a long run of spaces", () => {
		expect(parseProcessDelta(`a >${GAP}?`).problems).toHaveLength(1)
	})

	it("brackets that are never closed", () => {
		const { problems } = parseProcessText(`s[start]${many(40_000, (i) => ` > a${i}[x`)}`)
		expect(problems.length).toBeGreaterThan(0)
	})

	it("many mappings and headers on one node", () => {
		const text = `a[service A | ${many(15_000, (i) => `in.x${i}=1 header.h${i}=1`, " ")}]`
		const element = parseProcessText(text).diagram.processes[0]?.elements.find((e) => e.id === "a")
		expect(Object.keys(element?.inputs ?? {})).toHaveLength(15_000)
		expect(Object.keys(element?.taskHeaders ?? {})).toHaveLength(15_000)
	})

	it("nodes that no line connects", () => {
		const { fixes } = parseProcessText(many(8_000, (i) => `a${i}[task A]`, "\n"))
		expect(fixes.filter((fix) => fix.startsWith("connected"))).toHaveLength(7_999)
	})

	it("loops without an exit", () => {
		const text = `s[start] > z[and]\n${many(2_000, (i) => `z > x${i}[xor Q] > y${i} > x${i}`, "\n")}`
		const { fixes } = parseProcessText(text)
		expect(fixes.filter((fix) => fix.startsWith("added an exit"))).toHaveLength(2_000)
	})

	it("a lane that reaches the other nodes one by one", () => {
		const lines = Array.from({ length: 5_000 }, (_, i) => `a${i} > a${i + 1}`)
		const back = parseProcessText(`lane l: a0\n${[...lines].reverse().join("\n")}`)
		const ahead = parseProcessText(`lane l: a5000\n${lines.join("\n")}`)
		for (const { diagram } of [back, ahead]) {
			const process = diagram.processes[0]
			expect(process?.lanes?.[0]?.members).toHaveLength(process?.elements.length ?? 0)
		}
	})
})

it("a compact stream reads deeply wrapped literals once", () => {
	const depth = 50_000
	const element = '{"id":"a","type":"userTask"}'
	const defs = createCompactStream().push(`${'{"a":'.repeat(depth)}${element}${"}".repeat(depth)}`)
	expect(defs?.processes[0]?.flowElements.map((e) => e.id)).toEqual(["a"])
})

describe("preserving a long list", () => {
	it("keeps what stays when most children of an element change", () => {
		const count = 30_000
		const before = `<a>${many(count, (i) => `<x${i}/>`)}<k id="k"  n="1"/></a>`
		const after = `<a>${many(count, (i) => `<y${i}/>`)}<k id="k" n="2"/></a>`
		const result = preserveFormatting(before, after)
		expect(result).toContain('<k id="k"  n="2"/>')
		expect(result.match(/<y/g)).toHaveLength(count)
		expect(result).not.toContain("<x")
	})

	it("keeps what stays when most items of an array change", () => {
		const before = `[${"1,".repeat(50_000)}  3]`
		const after = `[${"2,".repeat(50_000)}3]`
		const { json } = preserveJsonFormatting(before, after)
		expect(JSON.parse(json)).toEqual(JSON.parse(after))
	})

	it("aligns lists too long for a table without crossing pairs", () => {
		const count = 6_000
		const a = Array.from({ length: count }, (_, i) => `k${i}`)
		const b = ["new", ...a.slice(1), "k0"]
		const pairing = align(a, b)
		expect(pairing[0]).toBe(-1)
		expect(pairing.slice(1)).toEqual(a.slice(1).map((_, i) => i + 1))
	})
})

it("FlowEdges answers in the order added after edges move", () => {
	const [ab, cb, ad] = [
		{ from: "a", to: "b" },
		{ from: "c", to: "b" },
		{ from: "a", to: "d" },
	]
	const edges = new FlowEdges([ab, cb, ad])
	edges.setSource(cb, "a")
	expect(edges.outOf("a")).toEqual([ab, cb, ad])
	edges.setTarget(ad, "b")
	const first = { from: "s", to: "b" }
	edges.addFirst(first)
	edges.delete(cb)
	expect(edges.into("b")).toEqual([first, ab, ad])
	expect([...edges]).toEqual([first, ab, ad])
})

it("generated types keep an id with a line separator inside its comment", () => {
	const xml = `<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="d" targetNamespace="t"><bpmn:process id="p" isExecutable="true"><bpmn:serviceTask id="a&#x2028;b&#x2029;c"><bpmn:extensionElements><zeebe:taskDefinition type="=x"/></bpmn:extensionElements></bpmn:serviceTask></bpmn:process></bpmn:definitions>`
	const comments = generateProcessTypes(Bpmn.parse(xml))
		.split("\n")
		.filter((line) => line.startsWith("//"))
	expect(comments.join("\n")).toContain("a b c")
})

it("flows led past a boundary event stop at a limit", () => {
	const lines = ["# T", "start > a[user A]", "b[boundary:timer B | on=a after=PT1H]"]
	for (let i = 0; i < 200; i++) lines.push(`t${i}[user T] > b`, `b > u${i}[user U]`)
	const { problems } = parseProcessText(lines.join("\n"))
	expect(problems.some((p) => p.message.includes("more than 10000 flows are led"))).toBe(true)
})

describe("more input of any length", { timeout: 30_000 }, () => {
	const process = (body: string) =>
		`<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" id="d" targetNamespace="t"><bpmn:process id="p">${body}</bpmn:process></bpmn:definitions>`

	it("an element with many attributes is checked in linear time", () => {
		const xml = process(`<bpmn:task id="t" ${many(100_000, (i) => `a${i}="1"`, " ")}/>`)
		expect(validateDeployableXml(xml)[0]?.message).toContain("Attribute 'a0' is not allowed")
		const twice = process('<bpmn:task id="t" name="a" name="b"/>')
		expect(validateDeployableXml(twice)[0]?.message).toContain("was already specified")
	})

	it("a long number is not a duration", () => {
		expect(duration(`${"1".repeat(200_000)}x`)).toBeUndefined()
		expect(duration("wait15 min")).toBe("PT15M")
	})

	it("a deeply nested JUEL expression is refused", () => {
		const result = translateJuelToFeel(`\${${"(".repeat(100_000)}}`)
		expect(result).toEqual({ ok: false, reason: "the expression is nested too deeply" })
	})

	it("elements streamed inside each other", () => {
		const stream = createCompactStream()
		const open = (i: number) =>
			`{"id":"s${i}","type":"subProcess","children":{"flows":[],"elements":[`
		stream.push(many(20_000, open) + "]}}".repeat(20_000))
		expect(stream.push('{"id":"b","type":"task"}')).not.toBeNull()
	})
})
