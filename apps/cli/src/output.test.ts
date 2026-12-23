import { afterEach, describe, expect, it, vi } from "vitest"
import { createOutputWriter, printHttpErrorDetails } from "./output.js"

const wasTTY = process.stdout.isTTY

afterEach(() => {
	vi.restoreAllMocks()
	process.stdout.isTTY = wasTTY
})

function captureStdout(): string[] {
	const written: string[] = []
	vi.spyOn(process.stdout, "write").mockImplementation((chunk) => {
		written.push(String(chunk))
		return true
	})
	return written
}

describe("printItem", () => {
	it("prints a string result as is, so XML can be redirected to a file", () => {
		const written = captureStdout()
		createOutputWriter("table", true).printItem("<definitions/>")
		expect(written.join("")).toBe("<definitions/>\n")
	})

	it("still prints a string as JSON with --output json", () => {
		const written = captureStdout()
		createOutputWriter("json", true).printItem("<definitions/>")
		expect(written.join("")).toBe('"<definitions/>"\n')
	})
})

describe("control characters in values", () => {
	const raw = "a\x1b[2Jb\x07c\x7fd\x9be"
	const shown = "a\ufffd[2Jb\ufffdc\ufffdd\ufffde"

	it("replaces them in table cells", () => {
		const written = captureStdout()
		createOutputWriter("table", true).printList(
			[{ state: raw, nested: { v: "\x9b" } }],
			[
				{ key: "state", header: "STATE" },
				{ key: "nested", header: "NESTED" },
			],
		)
		expect(written.join("")).toContain(`${shown}  {"v":"\ufffd"}`)
	})

	it("replaces them in key-value output, keys included", () => {
		const written = captureStdout()
		createOutputWriter("table", true).printItem({ "k\x1b": raw })
		expect(written.join("")).toBe(`k\ufffd  ${shown}\n`)
	})

	it("replaces them in ok and info messages, and keeps newline and tab", () => {
		const written = captureStdout()
		const out = createOutputWriter("table", true)
		out.ok(raw)
		out.info("\n\tx\r\ny\rz")
		expect(written.join("")).toBe(`✓ ${shown}\n→ \n\tx\r\ny\ufffdz\n`)
	})

	it("replaces them in a document only when it is shown on a terminal", () => {
		const written = captureStdout()
		process.stdout.isTTY = false
		createOutputWriter("table", true).printItem(raw)
		createOutputWriter("yaml", true).printItem({ v: raw })
		process.stdout.isTTY = true
		createOutputWriter("table", true).printItem(raw)
		createOutputWriter("yaml", true).printItem({ v: raw })
		expect(written).toEqual([`${raw}\n`, `v: ${raw}\n`, `${shown}\n`, `v: ${shown}\n`])
	})

	it("leaves JSON output unchanged", () => {
		const written = captureStdout()
		process.stdout.isTTY = true
		createOutputWriter("json", true).printItem({ v: raw })
		expect(written.join("")).toBe(`${JSON.stringify({ v: raw }, null, 2)}\n`)
	})
})

describe("printHttpErrorDetails", () => {
	it("hides credential headers and replaces control characters", () => {
		const written: string[] = []
		vi.spyOn(process.stderr, "write").mockImplementation((chunk) => {
			written.push(String(chunk))
			return true
		})
		printHttpErrorDetails(
			{
				method: "GET",
				url: "http://localhost/v2/x",
				status: 500,
				headers: { "set-cookie": "sid=s3cret", "x-trace": "t1" },
				body: "bad\x1b[2J",
				requestHeaders: {
					Authorization: "Bearer s3cret",
					COOKIE: "s3cret",
					"proxy-authorization": "Basic s3cret",
					Accept: "application/json",
				},
			},
			true,
		)
		const text = written.join("")
		expect(text).not.toContain("s3cret")
		expect(text).toContain("  Authorization: ***\n  COOKIE: ***\n  proxy-authorization: ***\n")
		expect(text).toContain("Accept: application/json")
		expect(text).toContain("x-trace: t1")
		expect(text).toContain("bad\ufffd[2J")
	})
})
