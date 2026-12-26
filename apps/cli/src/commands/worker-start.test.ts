import { describe, expect, it } from "vitest"
import { npmStartCommand } from "./worker-start.js"

describe("npmStartCommand", () => {
	it("starts npm directly", () => {
		expect(npmStartCommand("linux")).toEqual(["npm", ["start"]])
	})

	it("goes through cmd.exe on Windows, where npm is a .cmd file", () => {
		expect(npmStartCommand("win32")).toEqual(["cmd.exe", ["/d", "/c", "npm", "start"]])
	})
})
