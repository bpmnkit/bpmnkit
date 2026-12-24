// @vitest-environment node
import { Bpmn, SAMPLE_BPMN_XML } from "@bpmnkit/core"
import { describe, expect, it } from "vitest"
import { escapeXmlForScript } from "../src/html.js"

const withText = (text: string) =>
	`<d><a><![CDATA[${text}]]></a><!-- ${text.replaceAll("--", "-")} --></d>`

describe("escapeXmlForScript in literal sections", () => {
	it("leaves no `<script` behind and keeps the CDATA content", () => {
		const out = escapeXmlForScript(withText("<!--<script> <SCRIPT/> <!--x"))
		expect(out).not.toMatch(/<script/i)
		const cdata = out.slice(0, out.indexOf("</a>"))
		expect(cdata).not.toContain("<!--")
		expect(cdata.replaceAll("]]><![CDATA[", "")).toBe(
			"<d><a><![CDATA[<!--<script> <SCRIPT/> <!--x]]>",
		)
	})

	it("still parses", () => {
		const xml = SAMPLE_BPMN_XML.replace(
			/<\/bpmn:process>/,
			() =>
				'<bpmn:textAnnotation id="TA"><bpmn:text><![CDATA[<!--<script>]]></bpmn:text></bpmn:textAnnotation></bpmn:process>',
		)
		const parsed = Bpmn.parse(escapeXmlForScript(xml))
		expect(parsed.processes[0]?.textAnnotations[0]?.text).toBe("<!--<script>")
	})

	it("is quick on many unclosed openers", () => {
		for (const opener of ["<!--", "<![CDATA["]) {
			const input = opener.repeat(200_000)
			const start = performance.now()
			expect(escapeXmlForScript(input)).toBe(input)
			expect(performance.now() - start).toBeLessThan(1000)
		}
	}, 120_000)
})
