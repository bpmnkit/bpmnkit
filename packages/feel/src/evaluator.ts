import type { FeelNode } from "./ast.js"
import {
	compareValues,
	exactSeconds,
	getBuiltin,
	orderNamedArgs,
	parseTemporal,
} from "./builtins.js"
import {
	MAX_ITERATIONS,
	charge,
	chargeFor,
	checkLength,
	enter,
	hold,
	holding,
	leave,
	limited,
	release,
} from "./limits.js"
import type { FeelContext, FeelFunction, FeelValue } from "./types.js"
import {
	FeelNumber,
	fromJs,
	getEntry,
	getProperty,
	isCallable,
	isFeelContext,
	isFeelDate,
	isFeelDateTime,
	isFeelDayTimeDuration,
	isFeelFunction,
	isFeelList,
	isFeelNumber,
	isFeelRange,
	isFeelTime,
	isFeelYearsMonthsDuration,
	isTemporal,
	setEntry,
} from "./types.js"

/**
 * What an evaluation runs against. Variables and the input may be plain JS data: numbers (and
 * bigints) become FEEL numbers on the way in, deeply through lists and objects (see `fromJs`).
 */
export interface EvalContext {
	vars: Record<string, unknown>
	parent?: EvalContext
	input?: unknown
}

/** An evaluation scope, holding FEEL values only. */
interface Scope {
	vars: Record<string, FeelValue>
	parent?: Scope
	input?: FeelValue
}

/** Converts the caller's context into a scope, once, at the API edge. */
function toScope(ctx: EvalContext): Scope {
	return {
		vars: convertVars(ctx.vars),
		parent: ctx.parent ? toScope(ctx.parent) : undefined,
		input: ctx.input === undefined ? undefined : fromJs(ctx.input),
	}
}

function convertVars(vars: Record<string, unknown>): Record<string, FeelValue> {
	let out: Record<string, FeelValue> | undefined
	const keys = Object.keys(vars)
	for (let i = 0; i < keys.length; i++) {
		const key = keys[i] as string
		const raw = vars[key]
		// An undefined entry still binds the name; it is left as it is so lookup behaves as before.
		const value = raw === undefined ? raw : fromJs(raw)
		if (value !== raw && out === undefined) {
			out = {}
			for (let k = 0; k < i; k++) {
				const prev = keys[k] as string
				Object.defineProperty(out, prev, {
					value: vars[prev],
					enumerable: true,
					writable: true,
					configurable: true,
				})
			}
		}
		if (out !== undefined) {
			Object.defineProperty(out, key, {
				value,
				enumerable: true,
				writable: true,
				configurable: true,
			})
		}
	}
	return out ?? (vars as Record<string, FeelValue>)
}

/** Evaluates an expression. Plain JS numbers in `ctx` are taken as FEEL numbers. */
export function evaluate(node: FeelNode, ctx: EvalContext): FeelValue {
	return limited(() => evalNode(node, toScope(ctx)))
}

function lookupVar(ctx: Scope, name: string): FeelValue {
	if (name === "?") return ctx.input ?? null
	const v = getEntry(ctx.vars, name)
	if (v !== undefined) return v
	if (ctx.parent) return lookupVar(ctx.parent, name)
	return null
}

/** Whether `name` is bound in this scope or an enclosing one, even to `null`. */
function isBound(ctx: Scope, name: string): boolean {
	if (Object.hasOwn(ctx.vars, name)) return true
	return ctx.parent ? isBound(ctx.parent, name) : false
}

function childCtx(parent: Scope, vars: Record<string, FeelValue> = {}): Scope {
	return { vars, parent, input: parent.input }
}

/**
 * The scope a filter condition runs in. The element is bound to `item`, and
 * when it is a context its entries are in scope directly, so a list of
 * records filters on their fields: `[{a: 1}, {a: 2}][a >= 2]`. An entry
 * called `item` is the element's own, not the element.
 */
function filterCtx(parent: Scope, item: FeelValue): Scope {
	const scope = childCtx(parent, { item })
	return isFeelContext(item) ? childCtx(scope, item) : scope
}

export { MAX_ITERATIONS }

/**
 * Expands the domain of a `for`/`some`/`every` binding into the values to
 * iterate. A numeric or date range yields its whole span, counting down when
 * it runs backwards; anything else iterates as a single-element list. A range
 * over values that cannot be stepped through has no iteration, which is null.
 */
function iterationValues(domain: FeelValue): FeelValue[] | null {
	if (isFeelList(domain)) return domain
	if (!isFeelRange(domain)) return [domain]
	const { start, end } = domain
	if (isFeelNumber(start) && isFeelNumber(end)) return numberSpan(start, end)
	if (isFeelDate(start) && isFeelDate(end)) {
		const days = span(dateToEpochDays(start), dateToEpochDays(end))
		return days?.map((d) => epochDaysToDate(d)) ?? null
	}
	return null
}

/** `from`, `from ± 1`, … up to `to`, in whichever direction that runs. */
function numberSpan(from: FeelNumber, to: FeelNumber): FeelValue[] | null {
	// A span past the limit is refused before stepping through it; the cap in the loop
	// still catches steps lost to rounding.
	if (to.sub(from).abs().ge(FeelNumber.from(MAX_ITERATIONS))) return null
	const step = from.le(to) ? FeelNumber.ONE : FeelNumber.ONE.neg()
	const up = step.sign() > 0
	const values: FeelValue[] = []
	for (let v = from; up ? v.le(to) : v.ge(to); ) {
		if (values.length >= MAX_ITERATIONS) return null
		values.push(v)
		const next = v.add(step)
		// The step is lost to rounding, so the span would never end. Found at once, as every
		// comparison of such large numbers is slow.
		if (next.eq(v)) return null
		v = next
	}
	return values
}

/** Every integer from `from` to `to`, in whichever direction that runs. */
function span(from: number, to: number): number[] | null {
	if (Math.abs(to - from) >= MAX_ITERATIONS) return null
	const step = from <= to ? 1 : -1
	const values: number[] = []
	for (let v = from; step > 0 ? v <= to : v >= to; v += step) values.push(v)
	return values
}

// -------------------------------------------------------------------------
// Arithmetic helpers for temporal types
// -------------------------------------------------------------------------

/**
 * Shifts a date by whole months. The day is clamped to the length of the
 * month it lands in, so 2020-01-31 plus P1M is 2020-02-29 rather than a
 * February 31st that no calendar has.
 */
function shiftMonths(
	date: import("./types.js").FeelDate,
	months: number,
): import("./types.js").FeelDate {
	const total = date.month + months
	const year = date.year + Math.floor((total - 1) / 12)
	const month = ((((total - 1) % 12) + 12) % 12) + 1
	return { type: "date", year, month, day: Math.min(date.day, DAYS_IN_MONTH_TABLE(year, month)) }
}

function addDuration(date: FeelValue, dur: FeelValue): FeelValue {
	if (isFeelDate(date) && isFeelYearsMonthsDuration(dur)) {
		return shiftMonths(date, dur.months)
	}
	if (isFeelDate(date) && isFeelDayTimeDuration(dur)) {
		const EPOCH = dateToEpochDays(date)
		const newEpoch = EPOCH + Math.floor(dur.seconds / 86400)
		return epochDaysToDate(newEpoch)
	}
	if (isFeelDateTime(date) && isFeelDayTimeDuration(dur)) {
		// Whole and fractional seconds apart: at epoch magnitude (~1.7e9 s) float64 keeps only
		// ~1e-7 s of a fraction. The fraction is rounded to nanoseconds, java.time's resolution.
		const { second } = date.time
		const nanos = Math.round(((second % 1) + (dur.seconds % 1)) * 1e9)
		const carry = Math.floor(nanos / 1e9)
		const whole =
			dateTimeToEpochSeconds({ ...date, time: { ...date.time, second: Math.trunc(second) } }) +
			Math.trunc(dur.seconds) +
			carry
		const dt = epochSecondsToDateTime(whole, date.time.offsetSeconds, date.time.timezone)
		return { ...dt, time: { ...dt.time, second: dt.time.second + (nanos - carry * 1e9) / 1e9 } }
	}
	if (isFeelDateTime(date) && isFeelYearsMonthsDuration(dur)) {
		return { type: "date-time", date: shiftMonths(date.date, dur.months), time: date.time }
	}
	if (isFeelTime(date) && isFeelDayTimeDuration(dur)) return shiftTime(date, dur.seconds)
	if (isFeelDayTimeDuration(date) && isFeelDayTimeDuration(dur)) {
		return { type: "days-time-duration", seconds: exactSeconds(date.seconds, dur.seconds) }
	}
	if (isFeelYearsMonthsDuration(date) && isFeelYearsMonthsDuration(dur)) {
		return { type: "years-months-duration", months: date.months + dur.months }
	}
	return null
}

/** A time moved by some seconds, around the clock: 23:00 plus two hours is 01:00. */
function shiftTime(
	t: import("./types.js").FeelTime,
	seconds: number,
): import("./types.js").FeelTime {
	// Exact, so 10:00:00.1 + PT0.2S is 10:00:00.3, not 10:00:00.29999999998835847.
	const day = FeelNumber.from(86400)
	const total = (
		FeelNumber.from(exactSeconds(t.hour * 3600 + t.minute * 60, t.second, seconds)).mod(day) ??
		FeelNumber.from(0)
	).stripTrailingZeros()
	const whole = total.floor().toNumber()
	return {
		...t,
		hour: Math.floor(whole / 3600),
		minute: Math.floor((whole % 3600) / 60),
		second: (total.mod(FeelNumber.from(60)) ?? FeelNumber.from(0)).toNumber(),
	}
}

function subtractValues(a: FeelValue, b: FeelValue): FeelValue {
	if (isFeelNumber(a) && isFeelNumber(b)) return a.sub(b)
	if (isFeelTime(a) && isFeelTime(b)) {
		// Null when one is local and the other is not: they have no common clock.
		const diff = compareValues(a, b)
		return diff === null ? null : { type: "days-time-duration", seconds: diff }
	}
	if (isFeelTime(a) && isFeelDayTimeDuration(b)) return shiftTime(a, -b.seconds)
	if (isFeelDate(a) && isFeelDate(b)) {
		const diff = dateToEpochDays(a) - dateToEpochDays(b)
		return { type: "days-time-duration", seconds: diff * 86400 }
	}
	if (isFeelDate(a) && isFeelDayTimeDuration(b)) {
		return addDuration(a, { type: "days-time-duration", seconds: -b.seconds })
	}
	if (isFeelDate(a) && isFeelYearsMonthsDuration(b)) {
		return addDuration(a, { type: "years-months-duration", months: -b.months })
	}
	if (isFeelDateTime(a) && isFeelDateTime(b)) {
		// By real instants, so a named zone counts at its own offset; null when one is local.
		const diff = compareValues(a, b)
		return diff === null ? null : { type: "days-time-duration", seconds: diff }
	}
	if (isFeelDateTime(a) && isFeelDayTimeDuration(b)) {
		return addDuration(a, { type: "days-time-duration", seconds: -b.seconds })
	}
	if (isFeelDateTime(a) && isFeelYearsMonthsDuration(b)) {
		return addDuration(a, { type: "years-months-duration", months: -b.months })
	}
	if (isFeelDayTimeDuration(a) && isFeelDayTimeDuration(b)) {
		return { type: "days-time-duration", seconds: exactSeconds(a.seconds, -b.seconds) }
	}
	if (isFeelYearsMonthsDuration(a) && isFeelYearsMonthsDuration(b)) {
		return { type: "years-months-duration", months: a.months - b.months }
	}
	return null
}

function DAYS_IN_MONTH_TABLE(y: number, m: number): number {
	const table = [0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
	if (m === 2 && ((y % 4 === 0 && y % 100 !== 0) || y % 400 === 0)) return 29
	return table[m] ?? 30
}

function dateToEpochDays(d: import("./types.js").FeelDate): number {
	const y = d.year - 1
	let days = 365 * y + Math.floor(y / 4) - Math.floor(y / 100) + Math.floor(y / 400)
	for (let m = 1; m < d.month && m <= 12; m++) days += DAYS_IN_MONTH_TABLE(d.year, m)
	days += d.day
	return days - 719163
}

function epochDaysToDate(days: number): import("./types.js").FeelDate {
	let remaining = days + 719162
	const year400 = Math.floor(remaining / 146097)
	// Floored, not %: a day before year 1 must still leave a remainder in
	// [0, 146097), or the year count comes out 400 years early.
	remaining -= year400 * 146097
	const year100 = Math.min(Math.floor(remaining / 36524), 3)
	remaining -= year100 * 36524
	const year4 = Math.floor(remaining / 1461)
	remaining %= 1461
	const year1 = Math.min(Math.floor(remaining / 365), 3)
	remaining -= year1 * 365
	const year = year400 * 400 + year100 * 100 + year4 * 4 + year1 + 1
	let month = 1
	while (month <= 12 && remaining >= DAYS_IN_MONTH_TABLE(year, month)) {
		remaining -= DAYS_IN_MONTH_TABLE(year, month)
		month++
	}
	return { type: "date", year, month, day: remaining + 1 }
}

function dateTimeToEpochSeconds(dt: import("./types.js").FeelDateTime): number {
	const days = dateToEpochDays(dt.date)
	return (
		days * 86400 +
		dt.time.hour * 3600 +
		dt.time.minute * 60 +
		dt.time.second -
		(dt.time.offsetSeconds ?? 0)
	)
}

function epochSecondsToDateTime(
	secs: number,
	offsetSeconds: number | undefined,
	timezone: string | undefined,
): import("./types.js").FeelDateTime {
	const localSecs = secs + (offsetSeconds ?? 0)
	const days = Math.floor(localSecs / 86400)
	const rem = ((localSecs % 86400) + 86400) % 86400
	const date = epochDaysToDate(days)
	const time: import("./types.js").FeelTime = {
		type: "time",
		hour: Math.floor(rem / 3600),
		minute: Math.floor((rem % 3600) / 60),
		second: rem % 60,
		offsetSeconds,
		timezone,
	}
	return { type: "date-time", date, time }
}

// -------------------------------------------------------------------------
// Core evaluator
// -------------------------------------------------------------------------

function evalNode(node: FeelNode, ctx: Scope): FeelValue {
	enter()
	const value = evalKind(node, ctx)
	leave()
	return value
}

/** Evaluates nodes whose values are kept together, counting what they hold meanwhile. */
function evalAll(nodes: FeelNode[], ctx: Scope): FeelValue[] {
	const before = holding()
	const values = nodes.map((node) => {
		const value = evalNode(node, ctx)
		hold(value)
		return value
	})
	release(before)
	return values
}

function evalKind(node: FeelNode, ctx: Scope): FeelValue {
	switch (node.kind) {
		case "null":
			return null
		case "boolean":
			return node.value
		case "number":
			return node.value
		case "string":
			return node.value
		case "temporal":
			return parseTemporal(node.raw)

		case "name": {
			if (node.name === "?") return ctx.input ?? null
			// A variable shadows a built-in of the same name (`count`, `sum`); calls
			// resolve their callee separately, so `count(xs)` still reaches the built-in.
			if (isBound(ctx, node.name)) return lookupVar(ctx, node.name)
			return getBuiltin(node.name) ?? null
		}

		case "unary-minus": {
			const val = evalNode(node.operand, ctx)
			if (isFeelNumber(val)) return val.neg()
			if (isFeelDayTimeDuration(val)) return { type: "days-time-duration", seconds: -val.seconds }
			if (isFeelYearsMonthsDuration(val))
				return { type: "years-months-duration", months: -val.months }
			return null
		}

		case "binary":
			return evalOperators(node, ctx)

		case "list":
			return evalAll(node.items, ctx)

		case "context": {
			// Entries are evaluated in order in a scope that already holds the
			// preceding ones, so `{a: 1, b: a + 1}` resolves `a` in `b`.
			const result: FeelContext = {}
			const entryCtx = childCtx(ctx, result)
			const before = holding()
			for (const entry of node.entries) {
				// A key given twice names two different values, which is not a
				// context at all.
				if (Object.hasOwn(result, entry.key)) return null
				const value = evalNode(entry.value, entryCtx)
				hold(value)
				setEntry(result, entry.key, value)
			}
			release(before)
			return result
		}

		case "range": {
			const rangeStart = evalNode(node.low, ctx)
			const rangeEnd = evalNode(node.high, ctx)
			return {
				type: "range",
				start: rangeStart,
				startIncluded: node.startIncluded,
				end: rangeEnd,
				endIncluded: node.endIncluded,
			}
		}

		case "path": {
			const base = evalNode(node.base, ctx)
			if (base === null) return null
			// Path on a list maps over elements
			if (isFeelList(base)) {
				charge(base.length >> 4)
				return base.map((item) => getProperty(item, node.key))
			}
			return getProperty(base, node.key)
		}

		case "filter": {
			const value = evalNode(node.base, ctx)
			if (value === null) return []
			// A value that is not a list is filtered as a list holding just it,
			// so `true[1]` is true and `true[0]` is null.
			const base = isFeelList(value) ? value : [value]
			// Numeric index filter
			const first = evalNode(node.condition, filterCtx(ctx, base[0] ?? null))
			if (isFeelNumber(first)) {
				const n = first.toNumber()
				const idx = n > 0 ? n - 1 : base.length + n
				const val = base[Math.floor(idx)]
				return val !== undefined ? val : null
			}
			// The first item's answer is known already; asking again would double the work at
			// every level of a filter nested in a condition.
			return base.filter((item, i) => {
				if (i === 0) return first === true
				charge(1)
				return evalNode(node.condition, filterCtx(ctx, item)) === true
			})
		}

		case "call":
			return evalCall(node.callee, node.args, ctx)

		case "call-expr": {
			const target = evalNode(node.target, ctx)
			if (!isFeelFunction(target)) return null
			return callBuiltin(target, evalAll(node.args, ctx), "")
		}

		case "call-named": {
			const argNames = node.args.map((a) => a.name)
			const values = evalAll(
				node.args.map((a) => a.value),
				ctx,
			)
			const builtin = getBuiltin(node.callee)
			if (builtin) {
				const order = orderNamedArgs(node.callee, argNames)
				if (order === null) return null
				const args = order.map((idx) => values[idx] ?? null)
				return callBuiltin(builtin, args, node.callee)
			}
			const fn = lookupVar(ctx, node.callee)
			if (!isFeelFunction(fn)) return null
			return fn.call(orderArgs(fn.paramNames, argNames, values))
		}

		case "if": {
			const cond = evalNode(node.condition, ctx)
			return cond === true ? evalNode(node.then, ctx) : evalNode(node.else, ctx)
		}

		case "for":
			return evalFor(node.bindings, node.body, ctx)

		case "some":
		case "every":
			return evalQuantifier(node.kind, node.bindings, node.satisfies, ctx)

		case "between": {
			const val = evalNode(node.value, ctx)
			const low = evalNode(node.low, ctx)
			const high = evalNode(node.high, ctx)
			chargeFor(val)
			const cmpLow = compareValues(val, low)
			const cmpHigh = compareValues(val, high)
			if (cmpLow === null || cmpHigh === null) return null
			return cmpLow >= 0 && cmpHigh <= 0
		}

		case "in-test":
			// The right-hand side is a unary test, evaluated with the left-hand
			// value as its implicit input. Unlike a decision table's test, this
			// one keeps an unknown answer unknown.
			return unaryTestValue(node.test, evalNode(node.value, ctx), ctx)

		case "instance-of": {
			const val = evalNode(node.value, ctx)
			return checkInstanceOf(val, node.typeName)
		}

		case "function-def":
			return {
				type: "function",
				paramNames: node.params,
				// A function can outlive the evaluation that made it, hence a limit of its own.
				call: (args: FeelValue[]) =>
					limited(() => {
						// A call sets up a scope and evaluates a body: about four steps of a loop.
						charge(4)
						const vars: Record<string, FeelValue> = {}
						for (let i = 0; i < node.params.length; i++) {
							setEntry(vars, node.params[i] ?? "", args[i] ?? null)
						}
						return evalNode(node.body, childCtx(ctx, vars))
					}),
			} satisfies FeelFunction

		case "any-input":
			return true

		case "unary-test-list": {
			const input = ctx.input ?? null
			for (const test of node.tests) {
				if (unaryTestValue(test, input, ctx) === true) return true
			}
			return false
		}

		case "unary-not": {
			const input = ctx.input ?? null
			for (const test of node.tests) {
				if (unaryTestValue(test, input, ctx) === true) return false
			}
			return true
		}
	}
}

/**
 * Evaluates `a + b + c` in a loop over its operators, which nest to the left, so that a long
 * chain takes one level of the evaluation's depth instead of one per operator.
 */
function evalOperators(node: FeelNode & { kind: "binary" }, ctx: Scope): FeelValue {
	const chain = [node]
	let first = node.left
	while (first.kind === "binary") {
		chain.push(first)
		first = first.left
	}
	let value = evalNode(first, ctx)
	for (let i = chain.length - 1; i >= 0; i--) {
		const { op, right } = chain[i] as FeelNode & { kind: "binary" }
		value = evalBinary(op, value, right, ctx)
	}
	return value
}

function evalBinary(
	op: import("./ast.js").BinaryOp,
	left: FeelValue,
	rightNode: FeelNode,
	ctx: Scope,
): FeelValue {
	// Short-circuit for and/or
	if (op === "and") {
		const l = left
		if (l === false) return false
		const r = evalNode(rightNode, ctx)
		if (r === false) return false
		// Anything that is not a boolean leaves the result unknown.
		return l === true && r === true ? true : null
	}
	if (op === "or") {
		const l = left
		if (l === true) return true
		const r = evalNode(rightNode, ctx)
		if (r === true) return true
		return l === false && r === false ? false : null
	}

	const right = evalNode(rightNode, ctx)

	if (op === "=" || op === "!=") {
		// Comparing values of different types says nothing, so it is null
		// rather than false. Comparing against null stays a real answer.
		if (left !== null && right !== null && typeTag(left) !== typeTag(right)) return null
		// Temporal values are equal when they name the same point, however
		// each was written: 12:00-01:00 and 17:00+04:00 are one instant.
		chargeFor(left)
		const instant = isTemporal(left) ? compareValues(left, right) : null
		const equal = instant !== null ? instant === 0 : deepEqual(left, right)
		return op === "=" ? equal : !equal
	}

	if (left === null || right === null) return null

	if (op === "+" || op === "-") {
		if (isFeelNumber(left) && isFeelNumber(right)) {
			return op === "+" ? left.add(right) : left.sub(right)
		}
		if (typeof left === "string" && typeof right === "string" && op === "+") {
			checkLength(left.length + right.length)
			return left + right
		}
		if (op === "+") return addDuration(left, right)
		return subtractValues(left, right)
	}
	if (op === "*") {
		if (isFeelNumber(left) && isFeelNumber(right)) return left.mul(right)
		if (isFeelNumber(left) && isFeelDayTimeDuration(right))
			return dayTime(FeelNumber.from(right.seconds).mul(left))
		if (isFeelNumber(left) && isFeelYearsMonthsDuration(right))
			return yearsMonths(FeelNumber.from(right.months).mul(left))
		if (isFeelDayTimeDuration(left) && isFeelNumber(right))
			return dayTime(FeelNumber.from(left.seconds).mul(right))
		if (isFeelYearsMonthsDuration(left) && isFeelNumber(right))
			return yearsMonths(FeelNumber.from(left.months).mul(right))
		return null
	}
	if (op === "/") {
		// Division by zero has no quotient, so it is null.
		if (isFeelNumber(left) && isFeelNumber(right)) return left.div(right)
		if (isFeelDayTimeDuration(left) && isFeelNumber(right))
			return dayTime(FeelNumber.from(left.seconds).div(right))
		if (isFeelYearsMonthsDuration(left) && isFeelNumber(right))
			return yearsMonths(FeelNumber.from(left.months).div(right))
		// How many times one duration fits in another: P1Y / P1M is 12.
		if (isFeelDayTimeDuration(left) && isFeelDayTimeDuration(right))
			return FeelNumber.from(left.seconds).div(FeelNumber.from(right.seconds))
		if (isFeelYearsMonthsDuration(left) && isFeelYearsMonthsDuration(right))
			return FeelNumber.from(left.months).div(FeelNumber.from(right.months))
		return null
	}
	if (op === "**") {
		// An integer exponent is exact; a fractional one goes through float64, as in feel-scala.
		// FEEL numbers have no NaN or infinity, so (-8) ** (1/3) is null.
		if (isFeelNumber(left) && isFeelNumber(right)) return left.pow(right)
		return null
	}

	// Comparison
	chargeFor(left)
	const cmp = compareValues(left, right)
	if (cmp === null) return null
	if (op === "<") return cmp < 0
	if (op === "<=") return cmp <= 0
	if (op === ">") return cmp > 0
	if (op === ">=") return cmp >= 0
	return null
}

/** A scaled duration: dividing by zero (or overflowing) has no duration, so it is null. */
function dayTime(scaled: FeelNumber | null): FeelValue {
	const seconds = scaled?.toNumber() ?? Number.NaN
	return Number.isFinite(seconds) ? { type: "days-time-duration", seconds: seconds || 0 } : null
}

/**
 * A scaled month count. A duration holds whole months, so a fraction rounds half away from
 * zero (P1Y2M * 0.1 is P1M), as in the Rust twin; a non-finite count is null.
 */
function yearsMonths(scaled: FeelNumber | null): FeelValue {
	const months = scaled?.round(0, "half-up").toNumber() ?? Number.NaN
	// The Rust evaluator (and feel-scala's long month count) overflow past
	// i64; anything that large has no duration, only null.
	if (!Number.isFinite(months) || Math.abs(months) >= 2 ** 63) return null
	return { type: "years-months-duration", months: months || 0 }
}

/**
 * Orders the arguments of a named invocation of a user-defined function. A
 * function that declares no parameter names, or that is handed a name it does
 * not declare, gets nulls rather than a silently mis-ordered argument list.
 */
function orderArgs(
	paramNames: string[] | undefined,
	argNames: string[],
	values: FeelValue[],
): FeelValue[] {
	if (!paramNames) return []
	return paramNames.map((param) => {
		const idx = argNames.indexOf(param)
		return idx >= 0 ? (values[idx] ?? null) : null
	})
}

/** Built-ins that answer without going through their arguments. */
const CONSTANT_TIME = new Set([
	"count",
	"is empty",
	"is defined",
	"get value",
	"get or else",
	"not",
])

/** Calls a function that may go through all of its arguments, however long they are. */
function callBuiltin(fn: FeelFunction, args: FeelValue[], name: string): FeelValue {
	charge(1)
	if (!CONSTANT_TIME.has(name)) chargeFor(...args)
	const result = fn.call(args)
	if (typeof result === "string") checkLength(result.length)
	return result
}

function evalCall(callee: string, argNodes: FeelNode[], ctx: Scope): FeelValue {
	const builtin = getBuiltin(callee)
	if (builtin) {
		return callBuiltin(builtin, evalAll(argNodes, ctx), callee)
	}
	const fn = lookupVar(ctx, callee)
	if (!isCallable(fn)) return null
	return fn.call(evalAll(argNodes, ctx))
}

type Binding = { name: string; domain: FeelNode }

/** Whether every use of `name` under `node` is `name[…]`, evaluated right there. */
function onlyIndexed(node: unknown, name: string): boolean {
	if (Array.isArray(node)) return node.every((n) => onlyIndexed(n, name))
	if (typeof node !== "object" || node === null) return true
	const n = node as { kind?: string; name?: string; callee?: string; base?: unknown }
	if (n.kind === "name" && n.name === name) return false
	if ((n.kind === "call" || n.kind === "call-named") && n.callee === name) return false
	// A function may run later, when the list has grown.
	if (n.kind === "function-def") return !mentions(node, name)
	const base = n.base as { kind?: string; name?: string } | undefined
	if (n.kind === "filter" && base?.kind === "name" && base.name === name) {
		return onlyIndexed((node as { condition?: unknown }).condition, name)
	}
	return Object.values(node).every((v) => onlyIndexed(v, name))
}

/** Whether `name` occurs anywhere under `node` as a name or a callee (conservatively). */
function mentions(node: unknown, name: string): boolean {
	if (Array.isArray(node)) return node.some((n) => mentions(n, name))
	if (typeof node !== "object" || node === null) return false
	const n = node as { kind?: string; name?: string; callee?: string }
	if (n.kind === "name" && n.name === name) return true
	if ((n.kind === "call" || n.kind === "call-named") && n.callee === name) return true
	return Object.values(node).some((v) => typeof v === "object" && mentions(v, name))
}

/**
 * Evaluates a `for`. Each binding's domain is evaluated with the bindings to
 * its left already in scope, so `for x in xs, y in x` works, and the body sees
 * the results produced so far as `partial`.
 */
function evalFor(bindings: Binding[], body: FeelNode, ctx: Scope): FeelValue {
	const results: FeelValue[] = []
	let failed = false
	let steps = 0
	const maxSteps = bindings.length * MAX_ITERATIONS
	// Copying the results for `partial` on every iteration is quadratic, so it is bound
	// only when the body can read it.
	const readsPartial = mentions(body, "partial")
	// Nor is a copy needed where the body only picks items out of the list.
	const picksPartial = readsPartial && onlyIndexed(body, "partial")
	const before = holding()

	const iterate = (idx: number, scope: Scope): void => {
		if (failed) return
		if (idx === bindings.length) {
			if (results.length >= MAX_ITERATIONS) {
				failed = true
				return
			}
			let bodyScope = scope
			if (readsPartial) {
				if (!picksPartial) charge(results.length >> 6)
				bodyScope = childCtx(scope, { partial: picksPartial ? results : [...results] })
			}
			const value = evalNode(body, bodyScope)
			hold(value)
			results.push(value)
			return
		}
		const binding = bindings[idx]
		if (!binding) return
		const domain = iterationValues(evalNode(binding.domain, scope))
		if (domain === null) {
			failed = true
			return
		}
		for (const value of domain) {
			if (failed) return
			charge(1)
			if (++steps > maxSteps) {
				failed = true
				return
			}
			iterate(idx + 1, childCtx(scope, { [binding.name]: value }))
		}
	}

	iterate(0, ctx)
	release(before)
	return failed ? null : results
}

/**
 * Evaluates `some`/`every`. A definite answer wins over an unknown one: one
 * true satisfies `some` whatever else the domain holds, and one false settles
 * `every`. Otherwise an unknown anywhere makes the whole answer unknown.
 */
function evalQuantifier(
	kind: "some" | "every",
	bindings: Binding[],
	satisfies: FeelNode,
	ctx: Scope,
): FeelValue {
	let sawTrue = false
	let sawFalse = false
	let sawUnknown = false
	let failed = false
	let visited = 0
	let steps = 0
	const maxSteps = bindings.length * MAX_ITERATIONS

	const visit = (idx: number, scope: Scope): void => {
		if (failed) return
		if (idx === bindings.length) {
			if (visited >= MAX_ITERATIONS) {
				failed = true
				return
			}
			visited++
			const result = asBoolean(evalNode(satisfies, scope))
			if (result === true) sawTrue = true
			else if (result === false) sawFalse = true
			else sawUnknown = true
			return
		}
		const binding = bindings[idx]
		if (!binding) return
		const domain = iterationValues(evalNode(binding.domain, scope))
		if (domain === null) {
			failed = true
			return
		}
		for (const value of domain) {
			if (failed) return
			charge(1)
			if (++steps > maxSteps) {
				failed = true
				return
			}
			visit(idx + 1, childCtx(scope, { [binding.name]: value }))
		}
	}

	visit(0, ctx)
	if (failed) return null
	if (kind === "some") return sawTrue ? true : sawUnknown ? null : false
	return sawFalse ? false : sawUnknown ? null : true
}

function asBoolean(v: FeelValue): boolean | null {
	return typeof v === "boolean" ? v : null
}

/** The FEEL type of a value, for deciding whether two values are comparable. */
function typeTag(v: FeelValue): string {
	if (v === null) return "null"
	if (isFeelNumber(v)) return "number"
	if (Array.isArray(v)) return "list"
	const t = typeof v
	if (t !== "object") return t
	return isFeelContext(v) ? "context" : (v as { type: string }).type
}

function deepEqual(a: FeelValue, b: FeelValue): boolean {
	if (a === b) return true
	if (a === null || b === null) return false
	if (isFeelNumber(a) || isFeelNumber(b)) return isFeelNumber(a) && isFeelNumber(b) && a.eq(b)
	if (typeof a !== typeof b) return false
	if (Array.isArray(a) && Array.isArray(b)) {
		if (a.length !== b.length) return false
		for (let i = 0; i < a.length; i++) {
			if (!deepEqual(a[i] ?? null, b[i] ?? null)) return false
		}
		return true
	}
	// A list is never equal to a context, even an empty one to {}.
	if (Array.isArray(a) !== Array.isArray(b)) return false
	if (typeof a === "object" && typeof b === "object") {
		const aKeys = Object.keys(a)
		const bKeys = Object.keys(b)
		if (aKeys.length !== bKeys.length) return false
		for (const k of aKeys) {
			// {a: null} is not {b: null}: a key missing on one side is not a null entry.
			if (!Object.hasOwn(b, k)) return false
			const av = (a as Record<string, FeelValue>)[k] ?? null
			const bv = (b as Record<string, FeelValue>)[k] ?? null
			if (!deepEqual(av, bv)) return false
		}
		return true
	}
	return false
}

function testIncludes(test: FeelValue, val: FeelValue): FeelValue {
	// Two lists are compared, not searched: [1,2,3] is a member of
	// [[1,2,3,4], [1,2,3]] rather than of its elements.
	if (isFeelList(test) && isFeelList(val)) return deepEqual(test, val)
	if (isFeelRange(test)) {
		// An open null endpoint is unbounded (what range("(..3]") makes); a closed
		// one ([null..10]) stays a comparison with null, hence unknown.
		const startOpenNull = test.start === null && !test.startIncluded
		const endOpenNull = test.end === null && !test.endIncluded
		const cmpStart = startOpenNull ? 0 : compareValues(val, test.start)
		const cmpEnd = endOpenNull ? 0 : compareValues(val, test.end)
		if (cmpStart === null || cmpEnd === null) return null
		const startOk = startOpenNull || (test.startIncluded ? cmpStart >= 0 : cmpStart > 0)
		const endOk = endOpenNull || (test.endIncluded ? cmpEnd <= 0 : cmpEnd < 0)
		return startOk && endOk
	}
	if (isFeelList(test)) {
		for (const t of test) {
			const r = testIncludes(t, val)
			if (r === true) return true
		}
		return false
	}
	return deepEqual(val, test)
}

function checkInstanceOf(val: FeelValue, typeName: string): boolean {
	// null is not an instance of anything, Any included: it is the absence of
	// a value rather than a value of some type.
	if (val === null) return typeName === "null" || typeName === "Null"
	switch (typeName) {
		case "number":
			return isFeelNumber(val)
		case "string":
			return typeof val === "string"
		case "boolean":
			return typeof val === "boolean"
		case "date":
			return isFeelDate(val)
		case "time":
			return isFeelTime(val)
		case "date and time":
			return isFeelDateTime(val)
		case "days and time duration":
		case "dayTimeDuration":
			return isFeelDayTimeDuration(val)
		case "years and months duration":
		case "yearMonthDuration":
			return isFeelYearsMonthsDuration(val)
		case "list":
			return Array.isArray(val)
		case "context":
			return isFeelContext(val)
		case "function":
			return isCallable(val)
		case "Any":
		case "any":
			return true
		case "null":
		case "Null":
			return false
		default:
			return false
	}
}

/**
 * Evaluates a unary test, keeping an unknown answer unknown. A range whose
 * bound is null, or an input of null, says nothing about membership.
 */
/** Whether an expression reads the unary-test input `?`, explicitly or implicitly. */
function readsInput(node: FeelNode): boolean {
	if (node.kind === "name") return node.name === "?"
	// These already test the input; their boolean is the outcome.
	if (node.kind === "unary-not" || node.kind === "unary-test-list" || node.kind === "any-input") {
		return true
	}
	for (const value of Object.values(node)) {
		if (Array.isArray(value)) {
			if (value.some((item) => isNode(item) && readsInput(item))) return true
		} else if (isNode(value) && readsInput(value)) {
			return true
		}
	}
	return false
}

function isNode(value: unknown): value is FeelNode {
	return (
		typeof value === "object" &&
		value !== null &&
		typeof (value as { kind?: unknown }).kind === "string"
	)
}

function unaryTestValue(node: FeelNode, input: FeelValue, ctx: Scope): FeelValue {
	chargeFor(input)
	const withInput: Scope = { ...ctx, input }
	const result = evalNode(node, withInput)
	// A boolean that does not depend on `?` (the literal `true` in a boolean input
	// column) is a value to compare with, not the outcome of the test.
	if (typeof result === "boolean" && typeof input === "boolean" && !readsInput(node)) {
		return result === input
	}
	if (typeof result === "boolean") return result
	// Range result in unary-test context → membership test
	if (isFeelRange(result)) return testIncludes(result, input)
	// List result → any element matches
	if (isFeelList(result)) {
		chargeFor(result)
		let unknown = false
		for (const item of result) {
			const match = testIncludes(item, input)
			if (match === true) return true
			if (match === null) unknown = true
		}
		return unknown ? null : false
	}
	// A plain expression in unary test mode is an equality test.
	// When the result is null: only match if the node itself is the null literal
	// (null arithmetic in comparisons also yields null but must not match anything).
	if (result !== null) return deepEqual(result, input)
	return node.kind === "null" ? input === null : false
}

/**
 * Evaluates a unary test against an input value. A decision table's rule
 * either matches or it does not, so an unknown answer is not a match.
 */
export function evaluateUnaryTest(node: FeelNode, input: unknown, ctx: EvalContext): boolean {
	return limited(() => unaryTestValue(node, fromJs(input), toScope(ctx))) === true
}

/** Evaluate a full unary-test node (the root returned by parseUnaryTests). */
export function evaluateUnaryTests(node: FeelNode, input: unknown, ctx: EvalContext): boolean {
	return evaluateUnaryTest(node, input, ctx)
}
