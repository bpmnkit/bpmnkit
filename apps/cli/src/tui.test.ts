import { describe, expect, it } from "vitest"
import { buildCurlCmd, fit as fitValue, printableFrame } from "./tui.js"

describe("curl view", () => {
	const raw = (authorization: string) => ({
		method: "GET",
		url: "http://localhost/v2/topology",
		status: 200,
		headers: {},
		body: "",
		requestHeaders: { Authorization: authorization },
	})

	it.each(["Bearer", "Basic"])("shows a variable in place of the %s credential", (scheme) => {
		const { cmd, token } = buildCurlCmd(raw(`${scheme} s3cret`))
		expect(cmd).toContain(`Authorization: ${scheme} $CAMUNDA_TOKEN`)
		expect(cmd).not.toContain("s3cret")
		expect(token).toBe("s3cret")
	})
})

describe("control characters", () => {
	it("are replaced in fitted values", () => {
		expect(fitValue("a\x1b[31mb\x9b", 20)).toBe("a\ufffd[31mb\ufffd")
		expect(fitValue("a\x1b[31mb", 3)).toBe("a\ufffd…")
	})

	it("are replaced in a frame, except its own colours", () => {
		expect(printableFrame("\x1b[32mok\x1b[m \x1b[2J\x07\n")).toBe(
			"\x1b[32mok\x1b[m \ufffd[2J\ufffd\n",
		)
	})
})
