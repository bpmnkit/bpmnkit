// @vitest-environment happy-dom
import { describe, expect, it } from "vitest"
import { sanitizeHtml } from "../../src/shared/sanitize-html.js"

function clean(html: string): HTMLDivElement {
	const host = document.createElement("div")
	host.appendChild(sanitizeHtml(html))
	return host
}

const only = (html: string, selector: string): Element => {
	const el = clean(html).querySelector(selector)
	if (!el) throw new Error(`missing ${selector}`)
	return el
}

describe("sanitizeHtml", () => {
	it("keeps ordinary formatting and structure", () => {
		const html =
			'<h2>T</h2><p title="a">x <strong>b</strong> <code>c</code></p><ul><li>i</li></ul><table><tbody><tr><td colspan="2">d</td></tr></tbody></table><details open=""><summary>s</summary></details>'
		expect(clean(html).innerHTML).toBe(html)
	})

	it("drops event handlers, ids, names and other unlisted attributes", () => {
		const img = only('<img src="a.png" alt="a" onerror="x()" id="i" name="n" data-z="1">', "img")
		expect(img.getAttributeNames().sort()).toEqual(["alt", "src"])
	})

	it("keeps aria attributes and role", () => {
		const div = only('<div role="note" aria-label="n" lang="en" dir="ltr">x</div>', "div")
		expect(div.getAttributeNames().sort()).toEqual(["aria-label", "dir", "lang", "role"])
	})

	it.each([
		"script",
		"style",
		"template",
		"noscript",
		"iframe",
		"object",
		"svg",
		"math",
		"form",
		"button",
	])("drops %s together with its content", (tag) => {
		expect(clean(`a<${tag}>gone</${tag}>b`).textContent).toBe("ab")
	})

	it("drops void embedding and document elements", () => {
		const html = '<input><embed><link><meta http-equiv="refresh" content="0"><base href="/x">ok'
		expect(clean(html).innerHTML).toBe("ok")
	})

	it("unwraps unknown elements", () => {
		expect(clean("<custom-x><em>a</em> b</custom-x>").innerHTML).toBe("<em>a</em> b")
	})

	it.each(["https://e.test/", "http://e.test/", "mailto:a@e.test", "tel:1", "#s", "docs/a"])(
		"keeps the link target %s",
		(href) => {
			expect(only(`<a href="${href}">l</a>`, "a").getAttribute("href")).toBe(href)
		},
	)

	it.each([
		"javascript:x()",
		" JavaScript:x()",
		"java&#9;script:x()",
		"&#1;javascript:x()",
		"data:text/html,x",
	])("removes the link target %j", (href) => {
		expect(only(`<a href="${href}">l</a>`, "a").hasAttribute("href")).toBe(false)
	})

	it("keeps image sources that are web, relative or image data", () => {
		for (const src of ["https://e.test/a.png", "a.png", "data:image/png;base64,AA=="]) {
			expect(only(`<img src="${src}">`, "img").getAttribute("src")).toBe(src)
		}
		for (const src of ["data:text/html,x", "javascript:x()"]) {
			expect(only(`<img src="${src}">`, "img").hasAttribute("src")).toBe(false)
		}
	})

	it("adds rel to links that open elsewhere", () => {
		const a = only('<a href="https://e.test/" target="_blank" rel="opener">l</a>', "a")
		expect(a.getAttribute("rel")).toBe("noopener noreferrer")
	})

	it("keeps presentational styles and drops the rest", () => {
		const style = only(
			'<p style="color: red; position: fixed; top: 0; z-index: 9; font-weight: bold; margin-top: -90px; background-color: url(a); width: expression(1); padding: \\31 px; display: contents">x</p>',
			"p",
		).getAttribute("style")
		expect(style).toBe("color: red; font-weight: bold")
	})

	it("drops class names, which would pick up the host's own styles", () => {
		expect(clean('<a class="host-overlay" href="#s">x</a>').innerHTML).toBe('<a href="#s">x</a>')
	})

	it.each([
		"margin-top: min(0px - 9px, 0px)",
		"margin: clamp(0px - 9px, 0px - 8px, 0px)",
		"text-indent: round(0px - 9px, 1px)",
		"margin-left: calc(0px - 9px)",
	])("drops the computed offset %j", (style) => {
		expect(only(`<p style="${style}">x</p>`, "p").hasAttribute("style")).toBe(false)
	})

	it("handles deeply nested markup", () => {
		const depth = 3000
		const host = clean(`${"<b>".repeat(depth)}x${"</b>".repeat(depth)}`)
		expect(host.textContent).toBe("x")
	})
})
