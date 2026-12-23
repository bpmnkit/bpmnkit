import { describe, expect, it, vi } from "vitest"
import { chunkPath } from "../src/load.js"

vi.mock("node:path", async (original) => {
	const { win32 } = await original<typeof import("node:path")>()
	return { ...win32, default: win32 }
})

describe("chunkPath with Windows paths", () => {
	it("refuses a file on another drive", () => {
		expect(() => chunkPath("C:\\pack", { id: "a", file: "D:\\other\\a.md" } as never)).toThrow(
			/escapes/,
		)
	})

	it("accepts a file inside .llms", () => {
		expect(chunkPath("C:\\pack", { id: "a", file: "a.md" } as never)).toBe("C:\\pack\\.llms\\a.md")
	})
})
