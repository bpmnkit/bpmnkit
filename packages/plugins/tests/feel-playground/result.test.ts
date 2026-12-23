// @vitest-environment happy-dom
import { describe, expect, it } from "vitest"
import { buildFeelPlaygroundPanel } from "../../src/feel-playground/playground-plugin.js"

describe("FEEL playground result", () => {
	it.each(['"<b>x</b>"', '{a: "<b>x</b>"}'])("shows markup in %s as text", (expression) => {
		const result = buildFeelPlaygroundPanel(undefined, expression).querySelector(
			".feel-playground__result",
		)
		expect(result?.textContent).toContain("<b>x</b>")
		expect(result?.children).toHaveLength(0)
	})
})
