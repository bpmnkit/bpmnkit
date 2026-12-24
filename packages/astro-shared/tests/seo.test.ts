import { readFileSync } from "node:fs"
import { describe, expect, it } from "vitest"
import { jsonLdText } from "../src/seo.js"

describe("JSON-LD text", () => {
	it("holds no `<` and reads back as the same value", () => {
		const item = { name: "a </script> <!-- b" }
		const text = jsonLdText(item)
		expect(text).not.toContain("<")
		expect(JSON.parse(text)).toEqual(item)
	})

	it("is what the Seo component embeds", () => {
		const astro = readFileSync(new URL("../src/Seo.astro", import.meta.url), "utf8")
		expect(astro).toContain("set:html={jsonLdText(item)}")
	})
})
