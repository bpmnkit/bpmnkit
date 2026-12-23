import { afterEach, describe, expect, it, vi } from "vitest"
import { webviewShell } from "../src/host/webview-html.js"

const webview = { cspSource: "self:", asWebviewUri: (uri: unknown) => uri }

function nonceOf(): string {
	const html = webviewShell(webview as never, {} as never, {
		script: "diff",
		body: "",
		title: "t",
	})
	return /<script nonce="([^"]+)"/.exec(html)?.[1] ?? ""
}

describe("webviewShell nonce", () => {
	afterEach(() => {
		vi.restoreAllMocks()
	})

	it("is fresh per load and does not come from Math.random", () => {
		const random = vi.spyOn(Math, "random")
		const first = nonceOf()
		expect(first).toMatch(/^[A-Za-z0-9+/_-]{32}$/)
		expect(nonceOf()).not.toBe(first)
		expect(random).not.toHaveBeenCalled()
	})
})
