import { afterEach, describe, expect, it, vi } from "vitest"
import { FeelNumber } from "../src/decimal.js"
import { MAX_ITERATIONS, evaluate, evaluateUnaryTests } from "../src/evaluator.js"
import type { EvalContext } from "../src/evaluator.js"
import { parseExpression, parseUnaryTests } from "../src/parser.js"
import { toJs } from "../src/types.js"

// Some tests here run for tens of seconds on a shared runner without ever yielding. A turn of the
// event loop between tests lets the worker answer vitest, which otherwise gives up after 60 s.
afterEach(() => new Promise<void>((resolve) => setTimeout(resolve, 0)))

/** Evaluates, with FEEL numbers taken out as JS numbers so results compare with plain literals. */
function eval_(input: string, vars: Record<string, unknown> = {}): unknown {
	const { ast } = parseExpression(input)
	if (!ast) return null
	return toJs(evaluate(ast, { vars }))
}

function evalUT(input: string, inputVal: unknown, vars: Record<string, unknown> = {}): boolean {
	const { ast } = parseUnaryTests(input)
	if (!ast) return false
	return evaluateUnaryTests(ast, inputVal, { vars, input: inputVal })
}

describe("evaluate", () => {
	describe("literals", () => {
		it("evaluates numbers", () => {
			expect(eval_("42")).toBe(42)
			expect(eval_("3.14")).toBe(3.14)
		})
		it("evaluates strings", () => {
			expect(eval_('"hello"')).toBe("hello")
		})
		it("evaluates booleans", () => {
			expect(eval_("true")).toBe(true)
			expect(eval_("false")).toBe(false)
		})
		it("evaluates null", () => {
			expect(eval_("null")).toBe(null)
		})
		it("evaluates temporal date", () => {
			expect(eval_('@"2021-01-01"')).toMatchObject({ type: "date", year: 2021, month: 1, day: 1 })
		})
	})

	describe("variables", () => {
		it("looks up variables", () => {
			expect(eval_("x", { x: 10 })).toBe(10)
		})
		it("returns null for undefined variables", () => {
			expect(eval_("unknownVar")).toBe(null)
		})
	})

	describe("arithmetic", () => {
		it("adds numbers", () => {
			expect(eval_("1 + 2")).toBe(3)
		})
		it("subtracts numbers", () => {
			expect(eval_("5 - 3")).toBe(2)
		})
		it("multiplies numbers", () => {
			expect(eval_("3 * 4")).toBe(12)
		})
		it("divides numbers", () => {
			expect(eval_("10 / 2")).toBe(5)
		})
		it("divides by zero returns null", () => {
			expect(eval_("1 / 0")).toBe(null)
		})
		it("raises to power", () => {
			expect(eval_("2 ** 10")).toBe(1024)
		})
		it("null arithmetic returns null", () => {
			expect(eval_("null + 1")).toBe(null)
		})
		it("concatenates strings", () => {
			expect(eval_('"a" + "b"')).toBe("ab")
		})
		it("unary minus", () => {
			expect(eval_("-5")).toBe(-5)
		})
	})

	describe("comparison", () => {
		it("equals", () => {
			expect(eval_("1 = 1")).toBe(true)
			expect(eval_("1 = 2")).toBe(false)
		})
		it("not equals", () => {
			expect(eval_("1 != 2")).toBe(true)
		})
		it("less than", () => {
			expect(eval_("1 < 2")).toBe(true)
		})
		it("greater than or equal", () => {
			expect(eval_("5 >= 5")).toBe(true)
		})
	})

	describe("logical operators", () => {
		it("and short-circuits on false", () => {
			expect(eval_("false and null")).toBe(false)
		})
		it("or short-circuits on true", () => {
			expect(eval_("true or null")).toBe(true)
		})
		it("null and true is null", () => {
			expect(eval_("null and true")).toBe(null)
		})
		it("null or false is null", () => {
			expect(eval_("null or false")).toBe(null)
		})
	})

	describe("if-then-else", () => {
		it("takes then branch when true", () => {
			expect(eval_("if true then 1 else 2")).toBe(1)
		})
		it("takes else branch when false", () => {
			expect(eval_("if false then 1 else 2")).toBe(2)
		})
		it("takes else branch when null", () => {
			expect(eval_("if null then 1 else 2")).toBe(2)
		})
	})

	describe("collections", () => {
		it("evaluates list", () => {
			expect(eval_("[1, 2, 3]")).toEqual([1, 2, 3])
		})
		it("evaluates context", () => {
			expect(eval_("{a: 1, b: 2}")).toEqual({ a: 1, b: 2 })
		})
	})

	describe("path access", () => {
		it("accesses context property", () => {
			expect(eval_("ctx.name", { ctx: { name: "Alice" } })).toBe("Alice")
		})
		it("returns null for missing property", () => {
			expect(eval_("ctx.missing", { ctx: {} })).toBe(null)
		})
		it("returns null for null base", () => {
			expect(eval_("null.foo")).toBe(null)
		})
		it("maps path over list", () => {
			expect(eval_("items.value", { items: [{ value: 1 }, { value: 2 }] })).toEqual([1, 2])
		})
	})

	describe("filter", () => {
		it("filters list by condition", () => {
			expect(eval_("[1, 2, 3][item > 1]")).toEqual([2, 3])
		})
	})

	describe("between", () => {
		it("returns true when in range", () => {
			expect(eval_("5 between 1 and 10")).toBe(true)
		})
		it("returns false when out of range", () => {
			expect(eval_("0 between 1 and 10")).toBe(false)
		})
	})

	describe("in test", () => {
		it("tests membership in range", () => {
			expect(eval_("3 in [1..5]")).toBe(true)
		})
		it("tests equality", () => {
			expect(eval_('"visa" in "visa"')).toBe(true)
		})
	})

	describe("for expression", () => {
		it("maps over list", () => {
			expect(eval_("for x in [1, 2, 3] return x * 2")).toEqual([2, 4, 6])
		})
	})

	describe("quantifiers", () => {
		it("some returns true if any match", () => {
			expect(eval_("some x in [1, 2, 3] satisfies x > 2")).toBe(true)
		})
		it("some returns false if none match", () => {
			expect(eval_("some x in [1, 2, 3] satisfies x > 10")).toBe(false)
		})
		it("every returns true if all match", () => {
			expect(eval_("every x in [1, 2, 3] satisfies x > 0")).toBe(true)
		})
		it("every returns false if any fail", () => {
			expect(eval_("every x in [1, 2, 3] satisfies x > 1")).toBe(false)
		})
	})

	describe("function calls", () => {
		it("calls string length", () => {
			expect(eval_('string length("hello")')).toBe(5)
		})
		it("calls contains", () => {
			expect(eval_('contains("hello world", "world")')).toBe(true)
		})
		it("calls upper case", () => {
			expect(eval_('upper case("hello")')).toBe("HELLO")
		})
		it("calls floor", () => {
			expect(eval_("floor(3.7)")).toBe(3)
		})
		it("calls ceiling", () => {
			expect(eval_("ceiling(3.2)")).toBe(4)
		})
		it("calls abs", () => {
			expect(eval_("abs(-5)")).toBe(5)
		})
		it("calls not(false)", () => {
			expect(eval_("not(false)")).toBe(true)
		})
		it("calls count", () => {
			expect(eval_("count([1, 2, 3])")).toBe(3)
		})
		it("calls min", () => {
			expect(eval_("min([3, 1, 2])")).toBe(1)
		})
		it("calls max", () => {
			expect(eval_("max([3, 1, 2])")).toBe(3)
		})
		it("calls sum", () => {
			expect(eval_("sum([1, 2, 3])")).toBe(6)
		})
		it("calls mean", () => {
			expect(eval_("mean([1, 2, 3])")).toBe(2)
		})
		it("calls date()", () => {
			expect(eval_('date("2021-01-15")')).toMatchObject({
				type: "date",
				year: 2021,
				month: 1,
				day: 15,
			})
		})
		it("calls decimal", () => {
			expect(eval_("decimal(3.14159, 2)")).toBe(3.14)
		})
		it("calls starts with", () => {
			expect(eval_('starts with("hello", "he")')).toBe(true)
		})
		it("calls ends with", () => {
			expect(eval_('ends with("hello", "lo")')).toBe(true)
		})
		it("calls substring", () => {
			expect(eval_('substring("hello", 2, 3)')).toBe("ell")
		})
		it("calls append", () => {
			expect(eval_("append([1, 2], 3)")).toEqual([1, 2, 3])
		})
		it("calls concatenate", () => {
			expect(eval_("concatenate([1, 2], [3, 4])")).toEqual([1, 2, 3, 4])
		})
		it("calls reverse", () => {
			expect(eval_("reverse([1, 2, 3])")).toEqual([3, 2, 1])
		})
		it("calls is defined", () => {
			expect(eval_("is defined(x)", { x: 1 })).toBe(true)
			expect(eval_("is defined(y)")).toBe(false)
		})
	})

	describe("temporal arithmetic", () => {
		it("adds years-months duration to date", () => {
			const result = eval_('date("2021-01-15") + duration("P1Y")')
			expect(result).toMatchObject({ type: "date", year: 2022, month: 1, day: 15 })
		})

		// Regression (nightly fuzz): the fraction was added at epoch magnitude (~1.7e9 s), where
		// float64 keeps only ~1e-7 s, giving 25.40000009536743.
		it("keeps a date-time's fractional seconds exact when adding a duration", () => {
			const result = eval_('string(@"2023-12-31T23:59:59" + 0.001 * @"P1D")')
			expect(result).toBe("2024-01-01T00:01:25.4")
			expect(eval_('string(@"2024-01-01T00:00:00.75" - @"PT1.5S")')).toBe("2023-12-31T23:59:59.25")
			expect(eval_('string(@"2024-01-01T00:00:59.9+01:00" + @"PT0.2S")')).toBe(
				"2024-01-01T00:01:00.1+01:00",
			)
		})

		// Regression (nightly fuzz): float `% 60` of 9919843.2 s gave 43.19999999925494 S.
		it("splits a scaled duration's seconds exactly", () => {
			expect(eval_('string(76.542 * @"PT36H")')).toBe("P114DT19H30M43.2S")
			expect(eval_('string(@"PT0.1S" + @"PT0.2S")')).toBe("PT0.3S")
			expect(eval_('string(@"PT0.3S" - @"PT0.1S")')).toBe("PT0.2S")
			expect(eval_('string(@"PT0.0000001S")')).toBe("PT0.0000001S")
			expect(eval_('string(-@"PT1M0.5S")')).toBe("-PT1M0.5S")
			expect(String(eval_('(@"P1DT2H3M4.3S" * 3).seconds'))).toBe("12.9")
			expect(String(eval_('(-1.1 * @"PT1M0.1S").seconds'))).toBe("-6.11")
		})

		it("keeps fractional seconds exact in time and date-time differences", () => {
			expect(eval_('string(@"2020-01-01T00:00:00.3" - @"2020-01-01T00:00:00.1")')).toBe("PT0.2S")
			expect(eval_('string(@"00:00:00.3" - @"23:00:00.1")')).toBe("-PT22H59M59.8S")
			expect(eval_('string(@"10:00:00.1" + @"PT0.2S")')).toBe("10:00:00.3")
			expect(eval_('string(@"10:00:00.1" - @"PT240H0.2S")')).toBe("09:59:59.9")
		})
	})

	describe("instance of", () => {
		it("checks number type", () => {
			expect(eval_("42 instance of number")).toBe(true)
			expect(eval_('"hello" instance of number')).toBe(false)
		})
		it("checks string type", () => {
			expect(eval_('"hi" instance of string')).toBe(true)
		})
	})

	describe("function definition", () => {
		it("produces a function value", () => {
			const { ast } = parseExpression("function(x) x * 2")
			if (!ast) throw new Error("parse failed")
			const fn = evaluate(ast, { vars: {} })
			expect(fn).toMatchObject({ type: "function" })
		})
		it("function stored in variable is callable", () => {
			const { ast } = parseExpression("double(3)")
			if (!ast) throw new Error("parse failed")
			const { ast: fnAst } = parseExpression("function(x) x * 2")
			if (!fnAst) throw new Error("parse failed")
			const fnVal = evaluate(fnAst, { vars: {} })
			expect(toJs(evaluate(ast, { vars: { double: fnVal } }))).toBe(6)
		})
	})
})

describe("evaluateUnaryTests", () => {
	it("any input (-) always matches", () => {
		expect(evalUT("-", 42)).toBe(true)
		expect(evalUT("-", "anything")).toBe(true)
	})

	it("equality test", () => {
		expect(evalUT('"visa"', "visa")).toBe(true)
		expect(evalUT('"visa"', "master")).toBe(false)
	})

	it("comparison test < 5", () => {
		expect(evalUT("< 5", 3)).toBe(true)
		expect(evalUT("< 5", 7)).toBe(false)
	})

	it("range test [1..5]", () => {
		expect(evalUT("[1..5]", 3)).toBe(true)
		expect(evalUT("[1..5]", 6)).toBe(false)
	})

	it("multiple tests (disjunction)", () => {
		expect(evalUT('"visa", "master"', "visa")).toBe(true)
		expect(evalUT('"visa", "master"', "amex")).toBe(false)
	})

	it("not(...)", () => {
		expect(evalUT('not("visa")', "master")).toBe(true)
		expect(evalUT('not("visa")', "visa")).toBe(false)
	})

	it("null literal matches null input only", () => {
		expect(evalUT("null", null)).toBe(true)
		expect(evalUT("null", 0)).toBe(false)
		expect(evalUT("null", "")).toBe(false)
	})

	it("null comparison does not match non-null inputs", () => {
		// null < 5 evaluates to null (null arithmetic); must not match any input
		expect(evalUT("< 5", null)).toBe(false)
	})

	it("instance of in unary-test context", () => {
		expect(evalUT("instance of string", "hello")).toBe(true)
		expect(evalUT("instance of string", 42)).toBe(false)
		expect(evalUT("instance of string", null)).toBe(false)
		expect(evalUT("instance of number", 42)).toBe(true)
		expect(evalUT("instance of number", "oops")).toBe(false)
		expect(evalUT("instance of number", null)).toBe(false)
	})

	it("not(instance of X) in unary-test context", () => {
		expect(evalUT("not(instance of string)", "hello")).toBe(false)
		expect(evalUT("not(instance of string)", 42)).toBe(true)
		expect(evalUT("not(instance of string)", null)).toBe(true)
		expect(evalUT("not(instance of number)", "oops")).toBe(true)
		expect(evalUT("not(instance of number)", 42)).toBe(false)
		expect(evalUT("not(instance of number)", null)).toBe(true)
	})
})

describe("boolean input entries and shadowed built-ins", () => {
	it("compares a boolean literal with a boolean input", () => {
		expect(evalUT("true", true)).toBe(true)
		expect(evalUT("true", false)).toBe(false)
		expect(evalUT("false", false)).toBe(true)
		expect(evalUT("false", true)).toBe(false)
		expect(evalUT("not(true)", false)).toBe(true)
		expect(evalUT("not(true)", true)).toBe(false)
		expect(evalUT("true, false", false)).toBe(true)
	})

	it("still treats a test that reads ? as the outcome", () => {
		expect(evalUT("? = false", false)).toBe(true)
		expect(evalUT("? != false", false)).toBe(false)
	})

	it("resolves a variable named like a built-in to the variable", () => {
		expect(eval_("count", { count: 3 })).toBe(3)
		expect(eval_("count + 1", { count: 3 })).toBe(4)
		expect(eval_("count([1, 2])", { count: 3 })).toBe(2)
		expect(eval_("sum", { sum: null })).toBeNull()
	})
})

// Found by differential fuzzing against bpmnkit-feel (crates/bpmnkit-fuzz).
describe("fuzz regressions", () => {
	it("list contains compares lists and contexts by value, like index of (fuzz 45770517923)", () => {
		expect(eval_('list contains([[]], (0)[""])')).toBe(true)
		expect(eval_("list contains([[1]], [1])")).toBe(true)
		expect(eval_("list contains([{a: 1}], {a: 1})")).toBe(true)
		expect(eval_('list contains([@"2024-01-01"], date("2024-01-01"))')).toBe(true)
		expect(eval_("list contains([[1]], [2])")).toBe(false)
		expect(eval_("list contains([1.0], 1)")).toBe(true)
	})

	it("a power that is not a finite number is null", () => {
		expect(eval_("(-8) ** (1/3)")).toBeNull()
		// An integer power is exact in Decimal128, as in feel-scala, so 10 ** 400 is a number.
		expect(eval_("string(10 ** 400)")).toBe(`1${"0".repeat(400)}`)
		expect(eval_("0 ** -1")).toBeNull()
		// The NaN no longer reaches the comparison, which sees null.
		expect(eval_('"" = -2 ** -0.1')).toBe(false)
		expect(eval_("(-8) ** 2")).toBe(64)
	})

	it("decimal() past the scale limit rounds to 0", () => {
		expect(eval_("decimal(1, -301)")).toBe(0)
		expect(eval_("decimal(125, -1)")).toBe(120)
		expect(eval_("decimal(1.5, 400)")).toBe(1.5)
	})

	it("scaled durations are whole months, and null when not finite", () => {
		const ym = (e: string) => (eval_(e) as { months: number } | null)?.months
		expect(ym('@"P1Y2M" * 0.1')).toBe(1)
		expect(ym('@"P1Y2M" / -3')).toBe(-5)
		expect(ym('@"P1Y5M" * 0.5')).toBe(9)
		expect(eval_('@"P1D" / 0')).toBeNull()
		expect(eval_('@"P1M" / 0')).toBeNull()
		expect(eval_("exp(7097.9)")).toBeNull()
	})

	it("union and distinct values compare dates, lists and contexts by value", () => {
		expect(eval_('distinct values([@"2024-02-29", @"2024-02-29"])')).toHaveLength(1)
		expect(eval_("distinct values([[1], [1], [2]])")).toEqual([[1], [2]])
		expect(eval_("union([{a: 1}], [{a: 1}], [1, 1])")).toEqual([{ a: 1 }, 1])
	})

	it("stops at MAX_ITERATIONS: a bigger range or for/some/every is null (fuzz 45751539260)", () => {
		expect(MAX_ITERATIONS).toBe(1_000_000)
		// Up to the limit, and combinations that only pass it while iterating, do ~1M steps:
		// no wall-clock bound, as shared CI runners are an order of magnitude slower.
		expect(eval_("count(for x in 1..1000000 return x)")).toBe(1000000)
		expect(eval_("count(for x in 1..1000, y in 1..1000 return 1)")).toBe(1000000)
		expect(eval_("for x in 1..1000, y in 1..1001 return 1")).toBeNull()
		expect(eval_("every x in 1..1001, y in 1..1000 satisfies x > 0")).toBeNull()
	}, 60_000)

	// `for` and `some` each step to the limit: one test each, so vitest hears from the worker between.
	const loops = "a in 1..1000000, b in 1..1000000, c in []"
	it.each([`for ${loops} return 1`, `some ${loops} satisfies true`])(
		"counts values that lead to no combination towards the limit: %s",
		{ timeout: 180_000 },
		(expression) => {
			expect(eval_(expression)).toBeNull()
		},
	)

	it("a loop over an empty list beside others yields no values", () => {
		expect(eval_("for a in 1..10, b in [] return 1")).toEqual([])
	})

	it("refuses a range past MAX_ITERATIONS before stepping through it", () => {
		// Counted work, not wall-clock: stepping would do ~1M additions per range; refusing from the
		// span alone does a handful.
		const add = vi.spyOn(FeelNumber.prototype, "add")
		try {
			expect(eval_("for x in 1..1000001 return x")).toBeNull()
			expect(eval_("for x in 0..-1000000 return x")).toBeNull()
			expect(eval_('for x in (-16..-332.36 ** 3) return ctx.a + " " + string(82)')).toBeNull()
			expect(eval_("some x in 1..2000000 satisfies x > 5")).toBeNull()
			expect(add.mock.calls.length).toBeLessThan(100)
		} finally {
			add.mockRestore()
		}
		// Date ranges step plain day numbers, so compare with stepping a tenth of the limit: on the
		// same machine, refusing ~1.1M days must cost less than walking 100k of them.
		const walk = minMs(() => eval_('count(for d in @"2000-01-01"..@"2273-10-16" return d)'))
		const refuse = minMs(() =>
			expect(eval_('for d in @"2000-01-01"..@"5000-01-01" return d')).toBeNull(),
		)
		expect(refuse).toBeLessThan(walk)
	})

	it(
		"a long for is linear: partial is bound only when the body reads it",
		{ timeout: 60_000 },
		() => {
			expect(eval_("count(for x in 1..100000 return x)")).toBe(100000)
			// Relative, not wall-clock: 10x the passes costs ~10x when linear and ~100x when each pass
			// copies `partial`. 30x leaves room for CI noise and still fails a quadratic loop.
			// The small run must last several ms (10k, best of 5) or timer jitter dominates the baseline;
			// the floor covers a runner that is briefly much faster than usual.
			const small = minMs(() => eval_("count(for x in 1..10000 return x)"), 5)
			const large = minMs(() => eval_("count(for x in 1..100000 return x)"))
			expect(large).toBeLessThan(30 * Math.max(small, 2))
			expect(eval_("for i in 1..3 return count(partial)")).toEqual([0, 1, 2])
			expect(eval_("for i in 1..3 return (function() partial)()")).toEqual([[], [[]], [[], [[]]]])
		},
	)

	it("one list argument is not unwrapped twice", () => {
		expect(eval_("min([[0]])")).toEqual([0])
		expect(eval_("count([[1, 2]])")).toBe(1)
		expect(eval_("sum([[1, 2]])")).toBeNull()
		expect(eval_("mean([[1, 2]])")).toBeNull()
		expect(eval_("sum([1, 2])")).toBe(3)
		expect(eval_("sum(1, 2)")).toBe(3)
		// Regression for #327: DMN 1.5 Table 75, empty sum is null (Camunda 8 agrees).
		expect(eval_("sum([])")).toBeNull()
		expect(eval_("sum()")).toBeNull()
		expect(eval_("sum(items)", { items: [] })).toBeNull()
		expect(eval_("sum([]) >= 0")).toBeNull()
		expect(eval_("sum([0])")).toBe(0)
	})

	it("a list never equals a context", () => {
		expect(eval_("[] in [{}]")).toBe(false)
		expect(eval_('[1] in [{"0": 1}]')).toBe(false)
		expect(evalUT("y", [], { y: [{}] })).toBe(false)
		expect(eval_("[] in [[]]")).toBe(true)
	})
})

describe("regex cache", () => {
	it("keys compiled patterns on their flags", () => {
		expect(eval_('matches("ABC", "abc")')).toBe(false)
		expect(eval_('matches("ABC", "abc", "i")')).toBe(true)
		expect(eval_('matches("ABC", "abc")')).toBe(false)
	})

	it("reuses a g-flagged pattern without stale lastIndex", () => {
		for (let i = 0; i < 3; i++) {
			expect(eval_('matches("abc", "c", "g")')).toBe(true)
			expect(eval_('replace("a-b-c", "-", "+")')).toBe("a+b+c")
			expect(eval_('extract("a1b22", "[0-9]+")')).toEqual(["1", "22"])
		}
	})

	it("steps empty regex matches over whole characters", () => {
		expect(eval_('extract("ü😀", "")')).toEqual(["", "", ""])
	})

	it("reads a ] right after [ as a literal, as Java does", () => {
		expect(eval_('matches("", " []")')).toBe(null)
		expect(eval_('matches("]", "[]a]")')).toBe(true)
		expect(eval_('matches("b", "[^]a]")')).toBe(true)
		expect(eval_('matches("]", "[^]a]")')).toBe(false)
	})

	// Regression (nightly fuzz): JavaScript reads `{}` as literal text; Java and Rust reject a
	// `{` that does not start a counted repetition.
	it("rejects a { that is not a counted repetition, as Rust and Java do", () => {
		expect(eval_('matches("", " {}")')).toBe(null)
		expect(eval_('matches("a", "a{,2}")')).toBe(null)
		expect(eval_('matches("a{a}", "a{a}")')).toBe(null)
		expect(eval_('matches("a{2", "a{2")')).toBe(null)
		expect(eval_('replace("a{}", "{}", "x")')).toBe(null)
		// split falls back to a literal delimiter when the pattern is invalid, in both engines.
		expect(eval_('split("a{}b", "{}")')).toEqual(["a", "b"])
		expect(eval_('extract("a{}", "{}")')).toBe(null)
		expect(eval_('matches("x", "x{4294967296}")')).toBe(null)
		expect(eval_('matches("aa", "^a{ 2 , 3 }$")')).toBe(true)
		expect(eval_('replace("aaa", "a{2}", "b")')).toBe("ba")
		expect(eval_('matches("a}", "a}")')).toBe(true)
		expect(eval_('matches("{", "[{]")')).toBe(true)
		expect(eval_('matches("{", "\\{")')).toBe(true)
		expect(eval_('matches("{}", "{}", "q")')).toBe(true)
	})

	it("gives null for a years-months duration past i64 months", () => {
		expect(eval_('years and months duration(@"2020-01-01", @"2024-06-15") / exp(-334.46)')).toBe(
			null,
		)
	})

	it("shifts a date-time far before year 1 with ISO years", () => {
		expect(eval_('string(@"2024-01-01T10:00:00Z" - @"P1D" * 1000000)')).toBe("-714-02-03T10:00:00Z")
	})

	it("stays correct past its size bound", () => {
		for (let i = 0; i < 300; i++) {
			expect(eval_(`matches("x${i}y", "^x${i}y$")`)).toBe(true)
		}
		expect(eval_('split("a1b2c", "[0-9]")')).toEqual(["a", "b", "c"])
	})
})

describe("zoned date-time literals in loops", () => {
	it("does not rebuild the time zone check on every pass", () => {
		// Uncached, each pass built an Intl.DateTimeFormat: count those instead of timing the loop.
		const built = vi.spyOn(Intl, "DateTimeFormat")
		try {
			const r = eval_('for x in 1..20000 return @"2024-03-31T02:30:00@Europe/Berlin"')
			expect(Array.isArray(r) && r.length).toBe(20000)
			// One for the zone check and one for its offset, at most; uncached it was 2 per pass.
			expect(built.mock.calls.length).toBeLessThanOrEqual(2)
		} finally {
			built.mockRestore()
		}
	})
})

/** Fastest of a few runs after a warm-up, in ms: the minimum filters scheduler and GC noise. */
function minMs(run: () => unknown, runs = 3): number {
	run()
	let best = Number.POSITIVE_INFINITY
	for (let i = 0; i < runs; i++) {
		const start = performance.now()
		run()
		best = Math.min(best, performance.now() - start)
	}
	return best
}

describe("entry names every JS object inherits", () => {
	it("are not entries unless the context has them", () => {
		expect(eval_("{}.constructor")).toBeNull()
		expect(eval_("{}.__proto__")).toBeNull()
		expect(eval_("[{}].toString")).toEqual([null])
		expect(eval_('get value({}, "constructor")')).toBeNull()
		expect(eval_("sum.call")).toBeNull()
		expect(eval_("constructor(1)")).toBeNull()
		expect(eval_("{toString: 1}.toString")).toBe(1)
		expect(eval_('context([{key: "constructor", value: 1}]).constructor')).toBe(1)
	})

	it("__proto__ is an ordinary key wherever a context is written", () => {
		const own = '{"__proto__":{"a":1}}'
		for (const source of [
			'{"__proto__": {a: 1}}',
			'context put({}, "__proto__", {a: 1})',
			'context put({}, ["__proto__", "a"], 1)',
			'context([{key: "__proto__", value: {a: 1}}])',
			"context merge([ctx])",
		]) {
			const vars = { ctx: JSON.parse(own) }
			expect(JSON.stringify(eval_(source, vars)), source).toBe(own)
			expect(eval_(`(${source}).a`, vars), source).toBeNull()
		}
		expect(eval_("(function(__proto__) a(1))({a: sum})")).toBeNull()
		expect(eval_("[ctx][a = 1]", { ctx: JSON.parse(own) })).toEqual([])
	})

	it("a context with a `type` entry of function is not callable", () => {
		expect(eval_('{type: "function", call: 1}(2)')).toBeNull()
		expect(eval_('{f: {type: "function", call: {}.constructor}, r: f(1)}.r')).toBeNull()
		expect(eval_('{type: "function"}.type')).toBe("function")
	})
})

describe("work stays in proportion to the input", () => {
	it("a filter nested in filter conditions evaluates each condition once per item", () => {
		let source = "true"
		for (let i = 0; i < 60; i++) source = `[1][(${source}) != null]`
		expect(eval_(source)).toEqual([1])
	})

	it("a context that looks like a date with a far-off month does not count up to it", () => {
		const source = '{type: "date", year: 2000, month: 1000000000000, day: 1}'
		expect(() => eval_(`day of year(${source})`)).not.toThrow()
		expect(() => eval_(`${source} < ${source}`)).not.toThrow()
	})

	it("many distinct structured values are compared only with likely matches", () => {
		const items = Array.from({ length: 60_000 }, (_, i) => ({ a: i, b: [i] }))
		expect(eval_("count(distinct values(xs))", { xs: items })).toBe(60_000)
		expect(eval_("duplicate values(xs)", { xs: [...items, { b: [7], a: 7 }] })).toEqual([
			{ a: 7, b: [7] },
		])
	}, 60_000)

	it("equal temporals written differently are still one distinct value", () => {
		expect(eval_('count(distinct values([@"10:00:00Z", @"11:00:00+01:00"]))')).toBe(1)
		expect(
			eval_('count(distinct values([@"2024-01-01T00:30:00+01:00", @"2023-12-31T23:30:00Z"]))'),
		).toBe(1)
		expect(eval_('count(distinct values([@"P1D", @"PT24H", @"P1Y", @"P12M"]))')).toBe(2)
	})

	it("mode and concatenate take long lists", () => {
		const xs = Array.from({ length: 200_000 }, (_, i) => i)
		expect(eval_("count(mode(xs))", { xs })).toBe(200_000)
		expect(eval_("count(concatenate([xs, xs]))", { xs })).toBe(400_000)
	}, 60_000)

	it("a long unclosed counted repetition is rejected in linear time", () => {
		expect(eval_('matches("a", p)', { p: `a{1,${" ".repeat(400_000)}x` })).toBeNull()
		expect(eval_('matches("aa", "^a{ 1 , 2 }$")')).toBe(true)
		expect(eval_('matches("aaa", "^a{2, }$")')).toBe(true)
	})
})
