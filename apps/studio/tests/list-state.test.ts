import { describe, expect, it } from "vitest"
import { buildListSearch, parseListState } from "../src/lib/list-state.js"

describe("list-state", () => {
	it("defaults", () => {
		expect(parseListState("")).toEqual({ q: "", state: "all", limit: 50 })
		expect(buildListSearch({ q: "", state: "all", limit: 50 })).toBe("")
	})
	it("round-trips", () => {
		const s = { q: "order x", state: "ACTIVE", limit: 150 }
		expect(parseListState(buildListSearch(s))).toEqual(s)
	})
	it("clamps bad limits", () => {
		expect(parseListState("?limit=abc").limit).toBe(50)
		expect(parseListState("?limit=5").limit).toBe(50)
		expect(parseListState("?limit=999999").limit).toBe(1000)
	})
})
