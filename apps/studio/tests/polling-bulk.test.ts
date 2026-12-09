import { describe, expect, it, vi } from "vitest"
import { isTerminalInstance, pollInterval } from "../src/api/polling.js"
import { runBulk } from "../src/lib/bulk.js"

describe("pollInterval", () => {
	const q = (data: unknown) => ({ state: { data } })
	it("polls while visible", () => {
		expect(pollInterval(1000, undefined, () => false)(q(1))).toBe(1000)
	})
	it("stops while hidden", () => {
		expect(pollInterval(1000, undefined, () => true)(q(1))).toBe(false)
	})
	it("stops once instance is terminal, not before", () => {
		const f = pollInterval(1000, isTerminalInstance, () => false)
		expect(f(q({ state: "ACTIVE" }))).toBe(1000)
		expect(f(q(undefined))).toBe(1000)
		for (const s of ["COMPLETED", "CANCELED", "TERMINATED"]) expect(f(q({ state: s }))).toBe(false)
	})
})

describe("runBulk", () => {
	it("settles all and reports per-row results", async () => {
		const fn = vi.fn(async (id: string) => {
			if (id === "b") throw new Error("x")
		})
		const r = await runBulk(["a", "b", "c"], fn)
		expect(fn).toHaveBeenCalledTimes(3)
		expect(r).toEqual({ ok: ["a", "c"], failed: ["b"] })
	})
})
