import { describe, expect, it } from "vitest"
import { renderBpmnInHtml } from "../src/index.js"
import { parseFenceMeta } from "../src/render.js"

function quick(run: () => unknown): void {
	const start = performance.now()
	run()
	expect(performance.now() - start).toBeLessThan(1000)
}

describe("long inputs", () => {
	it("reads fence attributes from a long word", () => {
		quick(() => expect(parseFenceMeta("a".repeat(200_000))).toEqual({}))
	}, 60_000)

	it.each([
		["unclosed pre tags", "<pre".repeat(100_000)],
		["code blocks without an end", '<pre><code class="language-x">'.repeat(20_000)],
		["a repeated class prefix", `<pre><code class="${"language-a ".repeat(20_000)}`],
		["a long language name", `<pre><code class="language-${"a".repeat(100_000)}`],
	])(
		"scans HTML with %s",
		(_name, html) => {
			quick(() => expect(renderBpmnInHtml(html)).toBe(html))
		},
		60_000,
	)

	it("keeps angle brackets inside quoted attribute values", () => {
		const html = `<pre data-a="<"><code class="x>y language-bpmn" data-b="a>b">&lt;x</code></pre>`
		expect(renderBpmnInHtml(html)).toContain("bpmnkit-diagram-error")
	})
})
