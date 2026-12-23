import { describe, expect, it } from "vitest"
import { AsciiGrid } from "../src/grid.js"
import { renderBpmnAscii, renderDmnAscii, renderFormAscii } from "../src/index.js"

// biome-ignore lint/suspicious/noControlCharactersInRegex: the point of the test
const CONTROL = /[\x00\x02-\x07\x0b\x0e-\x1e\x80-\x9f]/
const NAME = "&#27;[31mA&#7;&#155;&#157;B"

describe("control characters in diagram text", () => {
	it("are removed from BPMN output", () => {
		const out = renderBpmnAscii(
			`<definitions targetNamespace="x" xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL"><process id="p" name="${NAME}"><task id="t" name="${NAME}"/></process></definitions>`,
		)
		expect(out).not.toMatch(CONTROL)
		expect(out.split("\n")[0]).toBe("[31mAB")
		expect(out).toContain("│ [31mAB")
	})

	it("are removed from DMN output", () => {
		const out = renderDmnAscii(
			`<definitions xmlns="https://www.omg.org/spec/DMN/20191111/MODEL/" id="d" name="${NAME}" namespace="x"><decision id="a" name="${NAME}"><decisionTable id="t"><input id="i" label="${NAME}"><inputExpression id="e"><text>x</text></inputExpression></input><output id="o" name="y"/><rule id="r"><inputEntry id="ie"><text>${NAME}</text></inputEntry><outputEntry id="oe"><text>1</text></outputEntry></rule></decisionTable></decision></definitions>`,
		)
		expect(out).not.toMatch(CONTROL)
		expect(out).toContain("║ [31mAB ║")
	})

	it("are removed from form output, keeping line breaks in text", () => {
		const out = renderFormAscii(
			JSON.stringify({
				id: "f\u001b]0;x\u0007",
				type: "default",
				components: [
					{ id: "a", type: "text", text: "one\u001b[2J\ntwo\u009b" },
					{ id: "b", type: "textfield", label: "L\u001b", key: "k" },
				],
			}),
		)
		expect(out).not.toMatch(CONTROL)
		expect(out).toContain("one[2J\ntwo")
	})

	it("are removed from a title passed as an option", () => {
		const out = renderFormAscii(JSON.stringify({ id: "f", type: "default", components: [] }), {
			title: "a\u001bb",
		})
		expect(out.startsWith("ab\n──\n")).toBe(true)
	})
})

describe("AsciiGrid allocation", () => {
	it("costs memory only for the rows drawn on", () => {
		const grid = new AsciiGrid(100_000, 100_000)
		grid.write(1, 2, "ab")
		expect(grid.get(2, 2)).toBe("b")
		expect(grid.get(5, 50)).toBe(" ")
		expect(grid.toString()).toBe(`\n\n ab${"\n".repeat(99_997)}`)
	})
})
