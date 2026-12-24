import type { FeelValue } from "./types.js"
import { isFeelContext, isFeelFunction, isFeelNumber, isFeelRange } from "./types.js"

/**
 * Most elements a range expands to, and most binding combinations one
 * `for`/`some`/`every` visits. Beyond it the expression is null instead of
 * running for minutes or exhausting memory; Camunda has no such bound. The
 * Rust `bpmnkit-feel` uses the same number so both evaluators agree.
 *
 * Values that lead to no combination, because a later domain is empty, count too: with `n`
 * bindings, `n` times this many values. Fewer combinations than the limit never reach that.
 */
export const MAX_ITERATIONS = 1_000_000

/**
 * Work one evaluation may do, all its loops, filters and function calls together. The limit
 * per loop does not bound loops inside loops, nor functions that call themselves.
 */
const MAX_STEPS = 10 * MAX_ITERATIONS

// The next four are those of the Rust `bpmnkit-feel`.
/** Most nodes the values under construction may hold; a list shared twice counts twice. */
const MAX_VALUE_SIZE = 10 * MAX_ITERATIONS
/** Deepest nesting of a value. */
const MAX_VALUE_DEPTH = 640
/** Deepest nesting of an evaluation, those inside called functions included. */
const MAX_DEPTH = 640
/** Longest string an operator or a built-in produces. */
const MAX_STRING_LENGTH = 64 << 20

/** Characters that count as one node: about the memory a node takes. */
const CHARS_PER_NODE = 64

/** Ends an evaluation that went past a limit; {@link limited} turns it into null. */
export class LimitExceeded extends Error {}

/** Size and depth of a value, as {@link measure} found them. */
interface Extent {
	nodes: number
	depth: number
}

// Evaluation is synchronous, so what one evaluation used up is kept here instead of being
// passed through every call; built-ins and function values would otherwise lose it.
let active = false
let depth = 0
let steps = 0
let held = 0
let extents = new WeakMap<object, Extent>()

/**
 * Runs an evaluation, or a part of the one under way. Past a limit the whole evaluation is
 * null. So it is when the engine runs out of stack or string length, which a caller deep in
 * its own stack reaches before the limits here.
 */
export function limited(run: () => FeelValue): FeelValue {
	if (active) return run()
	active = true
	depth = 0
	steps = 0
	held = 0
	extents = new WeakMap()
	try {
		return run()
	} catch (error) {
		if (error instanceof LimitExceeded || error instanceof RangeError) return null
		throw error
	} finally {
		active = false
	}
}

export function enter(): void {
	if (++depth > MAX_DEPTH) throw new LimitExceeded("Evaluation is nested too deeply")
}

export function leave(): void {
	depth--
}

/** Counts work against the evaluation's budget; a built-in called on its own has none. */
export function charge(work: number): void {
	if (!active) return
	steps += work
	if (steps > MAX_STEPS) throw new LimitExceeded("Evaluation takes too many steps")
}

/** Counts the work of looking through whole values, as comparing them does. */
export function chargeFor(...values: FeelValue[]): void {
	for (const v of values) {
		if (typeof v === "string") charge(v.length >> 10)
		else if (typeof v === "object" && v !== null && !isFeelNumber(v)) charge(measure(v) >> 4)
	}
}

/** Counts a value that is being kept; give the result of {@link holding} back when done. */
export function hold(v: FeelValue): void {
	held += measure(v)
	if (held > MAX_VALUE_SIZE) throw new LimitExceeded("Value exceeds the size limit")
}

export function holding(): number {
	return held
}

export function release(before: number): void {
	held = before
}

export function checkLength(length: number): void {
	if (length > MAX_STRING_LENGTH) throw new LimitExceeded("String exceeds the size limit")
}

/** The nodes in a value. */
export function measure(v: FeelValue): number {
	if (typeof v === "string") return 1 + Math.floor(v.length / CHARS_PER_NODE)
	if (typeof v !== "object" || v === null || isFeelNumber(v)) return 1
	return extentOf(v, 1).nodes
}

function extentOf(v: object, level: number): Extent {
	const known = extents.get(v)
	if (level + (known?.depth ?? 1) - 1 > MAX_VALUE_DEPTH) {
		throw new LimitExceeded("Value is nested too deeply")
	}
	if (known) return known
	const out: Extent = { nodes: 1, depth: 1 }
	const add = (child: FeelValue): void => {
		if (typeof child === "object" && child !== null && !isFeelNumber(child)) {
			const inner = extentOf(child, level + 1)
			out.nodes += inner.nodes
			out.depth = Math.max(out.depth, inner.depth + 1)
		} else {
			out.nodes += measure(child)
		}
		if (out.nodes > MAX_VALUE_SIZE) throw new LimitExceeded("Value exceeds the size limit")
	}
	const value = v as FeelValue
	if (Array.isArray(value)) for (const item of value) add(item)
	else if (isFeelRange(value)) {
		add(value.start)
		add(value.end)
	} else if (!isFeelFunction(value) && !isFeelContext(value)) {
		// A date, time or duration is one value, unless a context only looks like one.
		for (const part of Object.values(v) as FeelValue[]) {
			if (typeof part === "object" || typeof part === "string") add(part)
		}
		out.nodes = Math.max(1, out.nodes - 1)
	} else if (!isFeelFunction(value)) {
		for (const [key, item] of Object.entries(v)) {
			out.nodes += 1 + Math.floor(key.length / CHARS_PER_NODE)
			add(item as FeelValue)
		}
	}
	// Remembering a small value costs more than counting it again.
	if (out.nodes >= 32) extents.set(v, out)
	return out
}
