import { describe, expect, it } from "vitest"
import { evaluate } from "../src/evaluator.js"
import { parseExpression } from "../src/parser.js"
import { toJs } from "../src/types.js"

function ev(input: string, vars: Record<string, unknown> = {}): unknown {
	const { ast } = parseExpression(input)
	if (!ast) return "PARSE_ERROR"
	return toJs(evaluate(ast, { vars }))
}

describe("list replace", () => {
	it("replaces by position", () => expect(ev("list replace([1,2,3], 2, 4)")).toEqual([1, 4, 3]))
	it("negative position counts from the end", () =>
		expect(ev("list replace([1,2,3], -1, 9)")).toEqual([1, 2, 9]))
	it("out of range is null", () => {
		expect(ev("list replace([1,2,3], 4, 9)")).toBeNull()
		expect(ev("list replace([1,2,3], 0, 9)")).toBeNull()
		expect(ev("list replace([1,2,3], -4, 9)")).toBeNull()
	})
	it("replaces by match function", () =>
		expect(ev("list replace([2,4,7,8], function(item, newItem) item < newItem, 5)")).toEqual([
			5, 5, 7, 8,
		]))
	it("leaves the list when nothing matches", () =>
		expect(ev("list replace([1,2], function(i, n) i > 10, 5)")).toEqual([1, 2]))
	it("is usable inside larger expressions", () =>
		expect(ev("count(list replace([1,2,3], 1, 0)) + 1")).toEqual(4))
})

describe("range()", () => {
	it("equals the same range literal", () => expect(ev('range("[18..21]") = [18..21]')).toBe(true))
	it("differs on bound inclusion", () => expect(ev('range("[18..21)") = [18..21]')).toBe(false))
	it("differs on value", () => expect(ev('range("[18..22]") = [18..21]')).toBe(false))
	it("supports membership", () => {
		expect(ev('2 in range("[1..3]")')).toBe(true)
		expect(ev('3 in range("[1..3)")')).toBe(false)
		expect(ev('4 in range("[1..3]")')).toBe(false)
	})
	it("keeps a closed null bound unknown, as a range literal does", () => {
		expect(ev('5 in range("[1..null]")')).toBeNull()
		expect(ev('5 in range("[null..9]")')).toBeNull()
	})
	it("treats an open null or omitted end as unbounded", () => {
		expect(ev('5 in range("(null..9]")')).toBe(true)
		expect(ev('-5 in range("(..3]")')).toBe(true)
		expect(ev('1000 in range("[1..null)")')).toBe(true)
		expect(ev('1000 in range("[1..)")')).toBe(true)
		expect(ev('0 in range("[1..null)")')).toBe(false)
	})
	it("evaluates endpoints as FEEL literals", () => {
		expect(ev('1000 in range("[1e3..2e3]")')).toBe(true)
		expect(ev('-5 in range("[-10..-1]")')).toBe(true)
		expect(ev('range("[1..]")')).not.toBe("PARSE_ERROR")
	})
	it("takes date endpoints", () =>
		expect(ev('@"2021-01-02" in range("[date(\\"2021-01-01\\")..date(\\"2021-01-03\\")]")')).toBe(
			true,
		))
	it("is null for a malformed string", () => expect(ev('range("nope")')).toBeNull())
})

describe("zoned date-time subtraction", () => {
	it("uses real instants", () =>
		expect(ev('@"2021-01-02T10:10:10@Europe/Paris" - @"2021-01-01T10:10:10@Asia/Dhaka"')).toEqual({
			type: "days-time-duration",
			seconds: 104400,
		}))
	it("keeps offsets working", () =>
		expect(ev('@"2021-01-02T10:00:00+01:00" - @"2021-01-02T10:00:00+00:00"')).toEqual({
			type: "days-time-duration",
			seconds: -3600,
		}))
	it("is null when one side is local", () => {
		expect(ev('@"2021-01-02T10:10:10" - @"2021-01-01T10:10:10@Asia/Dhaka"')).toBeNull()
		expect(ev('@"2021-01-02T10:10:10" - @"2021-01-01T10:10:10+01:00"')).toBeNull()
	})
})
