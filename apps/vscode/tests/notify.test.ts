import { describe, expect, it } from "vitest"
import { notificationText } from "../src/host/notify.js"

/** What VS Code turns into a clickable link inside a notification. */
const LINK = /\[[^\]]+\]\((?:https?:\/\/|command:|file:)[^)\s]+(?: ["'].+?["'])?\)/i

describe("notificationText", () => {
	it("leaves ordinary text alone", () => {
		const text = 'Deploy failed (400): element "a" [line 3] is invalid'
		expect(notificationText(text)).toBe(text)
	})

	it("keeps link syntax readable without forming a link", () => {
		const out = notificationText("see [here](command:workbench.action.reloadWindow) now")
		expect(out).not.toMatch(LINK)
		expect(out).toBe("see [here] (command:workbench.action.reloadWindow) now")
	})

	it("does not form a link from parts split by control characters", () => {
		expect(notificationText("[a]\u0000(https://example.com)")).not.toMatch(LINK)
		expect(notificationText("[a]\u200b(https://example.com)")).not.toMatch(LINK)
	})

	it("collapses newlines and control characters into one space", () => {
		expect(notificationText("one\r\n\ttwo\u2028three\u0007")).toBe("one two three")
	})

	it("caps the length", () => {
		const out = notificationText("x".repeat(2000))
		expect(out).toHaveLength(500)
		expect(out.endsWith("…")).toBe(true)
	})
})
