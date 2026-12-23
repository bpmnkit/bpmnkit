import { afterEach, describe, expect, it } from "vitest"
import { evaluate, evaluateUnaryTests } from "../src/evaluator.js"
import { BoundedRegExp } from "../src/linear-regex.js"
import { parseExpression, parseUnaryTests } from "../src/parser.js"
import type { FeelFunction } from "../src/types.js"
import { toJs } from "../src/types.js"

// The tests of the step budget run for seconds without yielding. A turn of the event loop
// between tests lets the worker answer vitest, which otherwise gives up after 60 s.
afterEach(() => new Promise<void>((resolve) => setTimeout(resolve, 0)))

function run(expression: string, vars: Record<string, unknown> = {}): unknown {
	const { ast, errors } = parseExpression(expression)
	if (!ast) throw new Error(errors[0]?.message)
	return toJs(evaluate(ast, { vars }))
}

/** `{k0: first, k1: next, …}`, where `P` in `next` is the entry before. */
function doubling(first: string, next: string): string {
	const entries = Array.from({ length: 45 }, (_, i) =>
		i === 0 ? `k0: ${first}` : `k${i}: ${next.replaceAll("P", `k${i - 1}`)}`,
	)
	return `{${entries.join(", ")}}`
}

const nested = (open: string, close: string, n: number) => `${open.repeat(n)}1${close.repeat(n)}`

describe("limits of one evaluation", () => {
	// One expression per test: each runs for seconds, and the worker has to answer in between.
	const fib = (n: number) =>
		`{f: function(n) if n <= 1 then 1 else f(n - 1) + f(n - 2), r: f(${n})}.r`
	it.each([
		[
			"loops inside loops share one budget",
			"count(for a in 1..1000 return count(for b in 1..1000 return count(for c in 1..1000 return c)))",
			null,
		],
		[
			"a loop in a loop within the budget is counted to the end",
			"count(for a in 1..1000 return count(for b in 1..1000 return b))",
			1000,
		],
		[
			"filters count too",
			"count((for a in 1..5000 return a)[count((for b in 1..5000 return b)[item > 0]) > 0])",
			null,
		],
		["function calls count too", fib(80), null],
		["function calls within the budget return", fib(15), 987],
	])("%s", { timeout: 120_000 }, (_name, expression, expected) => {
		expect(run(expression)).toBe(expected)
	})

	it("starts every evaluation with a full budget, also after one that ended early", () => {
		expect(run("(function(g) g(g))(function(g) g(g))")).toBeNull()
		expect(run("1 + 1")).toBe(2)
		const { ast } = parseUnaryTests("(function(g) g(g))(function(g) g(g))")
		if (!ast) throw new Error("not parsed")
		expect(evaluateUnaryTests(ast, 1, { vars: {} })).toBe(false)
	})

	it("a function that outlives its evaluation has limits of its own", () => {
		const { ast } = parseExpression("function(g) g(g)")
		if (!ast) throw new Error("not parsed")
		const f = evaluate(ast, { vars: {} }) as FeelFunction
		expect(f.call([f])).toBeNull()
	})

	it("values that double are null", () => {
		expect(run(doubling("[1]", "[P, P]"))).toBeNull()
		expect(run(doubling("[1]", "concatenate(P, P)"))).toBeNull()
		expect(run(doubling('"abcdefgh"', "P + P"))).toBeNull()
		expect(run("for i in 1..45 return partial")).toBeNull()
	})

	it("texts past the limit are null instead of an exception", () => {
		const text = 'string join(for i in 1..20000 return "a", "")'
		expect(run(`string length(${text})`)).toBe(20_000)
		expect(run(`{s: ${text}, r: replace(s, "", "$'")}.r`)).toBeNull()
		expect(run(`{s: ${text}, r: string join(for i in 1..20000 return "", s)}.r`)).toBeNull()
	})

	it("a long list of dates or records stays within the size limit", { timeout: 30_000 }, () => {
		expect(run('count(for i in 1..100000 return @"2024-01-01T10:00:00Z")')).toBe(100_000)
		expect(run("count(for i in 1..100000 return {a: i, b: [i, i]})")).toBe(100_000)
	})

	it("partial is each iteration's own list where the body keeps it", () => {
		expect(run("for i in 1..3 return partial")).toEqual([[], [[]], [[], [[]]]])
		expect(run("for i in 1..8 return if i < 3 then 1 else partial[-1] + partial[-2]")).toEqual([
			1, 1, 2, 3, 5, 8, 13, 21,
		])
		expect(run("(for i in 1..3 return function() partial[-1])[2]()")).not.toBe(3)
		expect(run("count(for i in 1..100000 return partial[-1])")).toBe(100_000)
	})
})

describe("nesting", () => {
	it("deep nesting is a parse error", () => {
		for (const [open, close] of [
			["(", ")"],
			["[", "]"],
			["{a: ", "}"],
			["-", ""],
			["not(", ")"],
			["if true then 0 else ", ""],
			["function() ", ""],
			["1 in (", ")"],
		] as const) {
			const deep = parseExpression(nested(open, close, 20_000))
			expect(deep.errors[0]?.message, open).toContain("levels deep")
			expect(() =>
				evaluate(deep.ast ?? { kind: "null", start: 0, end: 0 }, { vars: {} }),
			).not.toThrow()
			expect(parseExpression(nested(open, close, 100)).errors, open).toEqual([])
		}
		expect(parseExpression(`a${".b".repeat(20_000)}`).ast).toBeNull()
		expect(parseUnaryTests(nested("not(", ")", 20_000)).errors[0]?.message).toContain("levels deep")
	})

	it("a chain of operators evaluates without nesting", () => {
		expect(run(`1${" + 1".repeat(900)}`)).toBe(901)
		expect(run(`true${" and true".repeat(900)}`)).toBe(true)
	})

	it("reads JSON up to 512 levels deep", () => {
		const json = (n: number) => `${"[".repeat(n)}${"]".repeat(n)}`
		expect(run("from json(s)", { s: json(500) })).not.toBeNull()
		expect(run("from json(s)", { s: json(5000) })).toBeNull()
	})
})

describe("regular expressions", () => {
	const as = "a".repeat(5000)

	it("finish on patterns that can match in very many ways", () => {
		expect(run('matches(s, "^(a+)+$")', { s: `${as}!` })).toBe(false)
		expect(run('matches(s, "^(a|a)*$")', { s: `${as}!` })).toBe(false)
		expect(run('matches(s, "a*a*a*a*b")', { s: as })).toBe(false)
		expect(run('split(s, "a*a*a*b")', { s: as })).toEqual([as])
		expect(run('replace(s, "(a+)+b", "-")', { s: as })).toBe(as)
		expect(run('extract(s, "(a|aa)+b")', { s: as })).toEqual([])
		expect(run(`matches("aaa", "${"(?:|a|)".repeat(40)}b")`)).toBe(false)
	})

	it("give the same results on long texts as on short ones", () => {
		const words = Array.from({ length: 2000 }, (_, i) => `w${i}`).join(", ")
		expect(run('count(split(s, "\\\\s*,\\\\s*"))', { s: words })).toBe(2000)
		expect(run('replace(s, "(\\\\w+), (\\\\w+)", "$2-$1")', { s: words })).toBe(
			words.replace(/(\w+), (\w+)/g, "$2-$1"),
		)
		expect(run('count(extract(s, "(\\\\w+\\\\d)+"))', { s: words })).toBe(2000)
		expect(run('matches(s, "^(\\\\w+, )*w1999$")', { s: words })).toBe(true)
	})

	it("are null for a long text when no linear form exists", () => {
		expect(run('matches(s, "^(?=(a+)+$)b")', { s: "aaa" })).toBe(false)
		expect(run('matches(s, "^(?=(a+)+$)b")', { s: as })).toBeNull()
	})

	it("the linear search finds what the built-in engine finds", () => {
		const patterns = [
			"a|ab|abc",
			"(a|ab)(c|bcd)",
			"(\\w+)\\s(\\w+)",
			"^\\w+$",
			"\\b\\w",
			"\\B\\w",
			"a{2,3}",
			"a{2,3}?",
			"(a)|(b)",
			"(?:(a)|(b))+",
			"[^a-c\\]]+",
			"x*",
			".+?c",
			"\\u0061\\x62",
			"$",
		]
		const texts = ["", "abc", "aabbcc ab", "foo bar\nabcd aaaa", "b]a"]
		for (const source of patterns) {
			for (const flags of ["", "i", "s", "m"]) {
				const linear = new BoundedRegExp(source, flags)
				// Whatever the text, take the search that is meant for costly ones.
				Object.assign(linear, { risk: { varying: 9, branches: 9, size: 1, passes: 1e9 } })
				for (const text of texts) {
					const at = `/${source}/${flags} on ${JSON.stringify(text)}`
					expect(linear.test(text), at).toBe(new RegExp(source, flags).test(text))
					expect(linear.split(text), at).toEqual(text.split(new RegExp(source, flags)))
					expect(linear.replace(text, "<$1$2$&$$>"), at).toBe(
						text.replace(new RegExp(source, `${flags}g`), "<$1$2$&$$>"),
					)
				}
			}
		}
	})
})

describe("values at the edges", () => {
	it("a context is a date and time only with its parts", () => {
		expect(run('string({type: "date-time", date: null, time: 1})')).toBeTypeOf("string")
		expect(run('{type: "date", x: 1}.x')).toBe(1)
		expect(run('string(date("2024-02-29"))')).toBe("2024-02-29")
	})

	it("a range whose step is lost to rounding is null", () => {
		expect(run("for a in 1e6000..1e6000 return a")).toBeNull()
	})

	it("numbers far apart are added quickly", () => {
		expect(run("count((for a in 1..100000 return 1e6000 + 1e-6000)[item = 1e6000])")).toBe(100_000)
	})
})
