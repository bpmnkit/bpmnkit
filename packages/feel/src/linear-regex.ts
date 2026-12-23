/**
 * A regular expression matcher whose time grows with the text, not with the ways to match it.
 *
 * JavaScript's own engine goes back and tries again, which for a pattern such as `(a+)+$` takes
 * twice as long with every character; Java and Rust run FEEL's patterns elsewhere, and patterns
 * come from process definitions. {@link BoundedRegExp} keeps the built-in engine for whatever it
 * is certain to finish quickly and follows all ways to match at once for the rest.
 *
 * Whether a text matches is the same either way. What is matched can differ from JavaScript in one
 * case, as it does in Java and Rust: a repeated part that prefers to match nothing, `(a??)*`.
 */

import { LimitExceeded, charge, checkLength } from "./limits.js"

type Assertion = "^" | "$" | "\\b" | "\\B"

type Node =
	| { kind: "char"; source: string }
	| { kind: "assert"; what: Assertion }
	| { kind: "sequence"; items: Node[] }
	| { kind: "either"; options: Node[] }
	| { kind: "group"; index: number; body: Node }
	| { kind: "repeat"; body: Node; min: number; max: number; greedy: boolean; groups: number[] }
	/** A look-around or a back-reference: a match then depends on more than one position. */
	| { kind: "unsupported"; body?: Node }

interface Pattern {
	root: Node
	groups: number
	supported: boolean
}

class PatternParser {
	private i = 0
	private groups = 0
	private supported = true

	constructor(private readonly source: string) {}

	parse(): Pattern {
		const root = this.either()
		return { root, groups: this.groups, supported: this.supported }
	}

	private either(): Node {
		const options = [this.sequence()]
		while (this.source[this.i] === "|") {
			this.i++
			options.push(this.sequence())
		}
		return options.length === 1 ? (options[0] as Node) : { kind: "either", options }
	}

	private sequence(): Node {
		const items: Node[] = []
		while (this.i < this.source.length && !"|)".includes(this.source[this.i] as string)) {
			const firstGroup = this.groups + 1
			items.push(this.quantified(this.atom(), firstGroup))
		}
		return { kind: "sequence", items }
	}

	private quantified(body: Node, firstGroup: number): Node {
		const counted = /^\{(\d+)(?:(,)(\d*))?\}/.exec(this.source.slice(this.i, this.i + 32))
		const sign = this.source[this.i]
		let min = 0
		let max = Number.POSITIVE_INFINITY
		if (counted) {
			min = Number(counted[1])
			max = counted[2] ? (counted[3] ? Number(counted[3]) : max) : min
			this.i += counted[0].length
		} else if (sign === "*" || sign === "+" || sign === "?") {
			min = sign === "+" ? 1 : 0
			if (sign === "?") max = 1
			this.i++
		} else {
			return body
		}
		const greedy = this.source[this.i] !== "?"
		if (!greedy) this.i++
		const groups = Array.from({ length: this.groups - firstGroup + 1 }, (_, k) => firstGroup + k)
		return { kind: "repeat", body, min, max, greedy, groups }
	}

	private atom(): Node {
		const c = this.source[this.i] as string
		if (c === "^" || c === "$") {
			this.i++
			return { kind: "assert", what: c }
		}
		if (c === "(") return this.group()
		if (c === "[") {
			const start = this.i++
			while (this.i < this.source.length && this.source[this.i] !== "]") {
				this.i += this.source[this.i] === "\\" ? 2 : 1
			}
			this.i++
			return { kind: "char", source: this.source.slice(start, this.i) }
		}
		if (c === "\\") return this.escape()
		this.i++
		return { kind: "char", source: c }
	}

	private group(): Node {
		const open = /^\((?:\?(?::|<?[=!]|<[^>]*>))?/.exec(this.source.slice(this.i))?.[0] ?? "("
		this.i += open.length
		const captures = open === "(" || /^\(\?<[^=!]/.test(open)
		const index = captures ? ++this.groups : 0
		// The names would be lost; a pattern that has them is rare enough to do without.
		const plain = open === "(" || open === "(?:"
		const body = this.either()
		this.i++ // the closing parenthesis
		if (!plain) {
			this.supported = false
			return { kind: "unsupported", body }
		}
		return captures ? { kind: "group", index, body } : body
	}

	private escape(): Node {
		const rest = this.source.slice(this.i, this.i + 6)
		const next = rest[1] ?? ""
		if (next === "b" || next === "B") {
			this.i += 2
			return { kind: "assert", what: next === "b" ? "\\b" : "\\B" }
		}
		if (/[1-9k]/.test(next)) {
			this.supported = false
			this.i += 2
			return { kind: "unsupported" }
		}
		const source =
			/^\\(?:x[0-9a-fA-F]{2}|u[0-9a-fA-F]{4}|c[a-zA-Z]|0[0-7]{0,2})/.exec(rest)?.[0] ??
			rest.slice(0, 2)
		this.i += source.length
		return { kind: "char", source }
	}
}

type Step =
	| { op: "char"; accepts: (code: number) => boolean }
	| { op: "assert"; what: Assertion }
	| { op: "split"; first: number; second: number }
	| { op: "jump"; to: number }
	| { op: "save"; slot: number }
	| { op: "clear"; groups: number[] }
	| { op: "match" }

/** Longest program a pattern may become: counted repetitions are written out. */
const MAX_PROGRAM = 10_000

function compile(pattern: Pattern, flags: string): Step[] {
	const steps: Step[] = []
	const tests = new Map<string, (code: number) => boolean>()
	const emit = (step: Step): number => {
		if (steps.length >= MAX_PROGRAM) throw new LimitExceeded("Pattern is too large")
		return steps.push(step) - 1
	}
	const split = (greedy: boolean, body: number, after: number): Step =>
		greedy
			? { op: "split", first: body, second: after }
			: { op: "split", first: after, second: body }

	const visit = (node: Node): void => {
		switch (node.kind) {
			case "char": {
				let accepts = tests.get(node.source)
				if (!accepts) {
					accepts = charTest(node.source, flags)
					tests.set(node.source, accepts)
				}
				emit({ op: "char", accepts })
				return
			}
			case "assert":
				emit({ op: "assert", what: node.what })
				return
			case "sequence":
				for (const item of node.items) visit(item)
				return
			case "either": {
				const ends: number[] = []
				node.options.forEach((option, k) => {
					if (k === node.options.length - 1) return visit(option)
					const at = emit({ op: "jump", to: 0 })
					visit(option)
					ends.push(emit({ op: "jump", to: 0 }))
					steps[at] = split(true, at + 1, steps.length)
				})
				for (const end of ends) steps[end] = { op: "jump", to: steps.length }
				return
			}
			case "group":
				emit({ op: "save", slot: node.index * 2 })
				visit(node.body)
				emit({ op: "save", slot: node.index * 2 + 1 })
				return
			case "repeat": {
				// Every pass starts without the groups that the one before it captured.
				const pass = (): void => {
					if (node.groups.length > 0) emit({ op: "clear", groups: node.groups })
					const size = steps.length
					visit(node.body)
					// Nothing to repeat: the count alone would keep this loop going.
					if (steps.length === size) emit({ op: "jump", to: size + 1 })
				}
				for (let k = 0; k < node.min; k++) pass()
				if (node.max === Number.POSITIVE_INFINITY) {
					const at = emit({ op: "jump", to: 0 })
					pass()
					emit({ op: "jump", to: at })
					steps[at] = split(node.greedy, at + 1, steps.length)
					return
				}
				const skips: number[] = []
				for (let k = node.min; k < node.max; k++) {
					skips.push(emit({ op: "jump", to: 0 }))
					pass()
				}
				for (const at of skips) steps[at] = split(node.greedy, at + 1, steps.length)
				return
			}
			case "unsupported":
				throw new LimitExceeded("Pattern cannot be matched in linear time")
		}
	}
	emit({ op: "save", slot: 0 })
	visit(pattern.root)
	emit({ op: "save", slot: 1 })
	emit({ op: "match" })
	return steps
}

/** Whether one character matches, asked of the built-in engine once per character. */
function charTest(source: string, flags: string): (code: number) => boolean {
	const re = new RegExp(`^(?:${source})$`, flags.replace(/[gm]/g, ""))
	const known = new Map<number, boolean>()
	return (code) => {
		let accepted = known.get(code)
		if (accepted === undefined) {
			accepted = re.test(String.fromCharCode(code))
			known.set(code, accepted)
		}
		return accepted
	}
}

function isWord(code: number): boolean {
	return (
		(code >= 0x30 && code <= 0x39) ||
		(code >= 0x41 && code <= 0x5a) ||
		(code >= 0x61 && code <= 0x7a) ||
		code === 0x5f
	)
}

function isLineEnd(code: number): boolean {
	return code === 0x0a || code === 0x0d || code === 0x2028 || code === 0x2029
}

/** Where a match is, then where each of its groups is: start, end, start, end, … */
type Slots = (number | undefined)[]

/** The leftmost match at or after `from`, the one the built-in engine would find. */
function search(steps: Step[], multiline: boolean, text: string, from: number): Slots | null {
	// The position at which each step was last reached. A second way to get there is less
	// preferred and is dropped, and that is what keeps the time linear.
	const reached = new Int32Array(steps.length).fill(-1)
	let threads: { pc: number; slots: Slots }[] = []
	let found: Slots | null = null
	let work = 0

	/** Follows everything that takes no character, keeping the preferred way first. */
	const follow = (list: typeof threads, start: number, given: Slots, at: number): void => {
		const open = [{ pc: start, slots: given }]
		for (let thread = open.pop(); thread; thread = open.pop()) {
			let { pc, slots } = thread
			while (reached[pc] !== at) {
				reached[pc] = at
				work++
				const step = steps[pc] as Step
				if (step.op === "char" || step.op === "match") {
					list.push({ pc, slots })
					break
				}
				if (step.op === "assert" && !holds(step.what, multiline, text, at)) break
				if (step.op === "save") {
					slots = slots.slice()
					slots[step.slot] = at
				} else if (step.op === "clear") {
					slots = slots.slice()
					for (const g of step.groups) slots[g * 2] = undefined
				} else if (step.op === "split") {
					open.push({ pc: step.second, slots })
				}
				pc = step.op === "jump" ? step.to : step.op === "split" ? step.first : pc + 1
			}
		}
	}

	for (let at = from; at <= text.length; at++) {
		if (!found) follow(threads, 0, [], at)
		else if (threads.length === 0) break
		const next: typeof threads = []
		const code = text.charCodeAt(at)
		for (const { pc, slots } of threads) {
			const step = steps[pc] as Step
			if (step.op === "match") {
				// The threads after this one lead to matches that are less preferred.
				found = slots
				break
			}
			work++
			if (at < text.length && step.op === "char" && step.accepts(code)) {
				follow(next, pc + 1, slots, at + 1)
			}
		}
		threads = next
		// Charged on the way, so that a long search ends as soon as the budget does.
		if (work >= 1024) {
			charge(work >> 4)
			work = 0
		}
	}
	charge(work >> 4)
	return found
}

function holds(what: Assertion, multiline: boolean, text: string, at: number): boolean {
	if (what === "^") return at === 0 || (multiline && isLineEnd(text.charCodeAt(at - 1)))
	if (what === "$") return at === text.length || (multiline && isLineEnd(text.charCodeAt(at)))
	// Past either end the code is NaN, which is no word character.
	const boundary = isWord(text.charCodeAt(at - 1)) !== isWord(text.charCodeAt(at))
	return boundary === (what === "\\b")
}

/** What the built-in engine may have to try for a pattern. */
interface Risk {
	/** Parts that match a varying number of characters. */
	varying: number
	/** Ways to choose among alternatives. */
	branches: number
	/** Characters the pattern spells out. */
	size: number
	/** Passes of a repetition around one of the above, where the ways multiply; 0 for none. */
	passes: number
}

function riskOf(node: Node): Risk {
	const risk: Risk = { varying: 0, branches: 1, size: 0, passes: 0 }
	const parts =
		node.kind === "sequence" ? node.items : node.kind === "either" ? node.options : undefined
	if (parts) {
		let sum = 0
		for (const part of parts) {
			const r = riskOf(part)
			risk.varying += r.varying
			risk.size += r.size
			risk.passes += r.passes
			risk.branches *= r.branches
			sum += r.branches
		}
		if (node.kind === "either") risk.branches = sum
		return risk
	}
	if (node.kind === "repeat") {
		const r = riskOf(node.body)
		const least = Math.max(1, node.min)
		r.size *= least
		if (node.max > 1 && (r.varying > 0 || r.branches > 1 || r.passes > 0)) {
			r.passes = least * Math.max(1, r.passes)
		}
		if (node.min !== node.max) r.varying++
		return r
	}
	if (node.kind === "group") return riskOf(node.body)
	if (node.kind === "unsupported") {
		// A back-reference compares as many characters as its group took.
		return node.body ? riskOf(node.body) : { ...risk, varying: 1 }
	}
	return { ...risk, size: 1 }
}

/** Attempts the built-in engine may need for one text; above it, the linear search is used. */
const MAX_ATTEMPTS = 10_000_000

/** An upper bound for the attempts of the built-in engine on a text of `length` characters. */
function attempts({ varying, branches, size, passes }: Risk, length: number): number {
	if (passes > 0) return (1 + varying + branches) ** (length + passes) * size
	// The ways to place a start and the end of each varying part along the text.
	let ways = branches * Math.max(1, Math.min(size, length))
	for (let k = 1; k <= varying + 1; k++) ways *= (length + k) / k
	return ways
}

/** A JavaScript regular expression whose time is bounded whatever the pattern and the text. */
export class BoundedRegExp {
	private readonly native: RegExp
	private readonly pattern: Pattern
	private readonly risk: Risk
	/** Undefined until needed, null for a pattern that has no linear form. */
	private steps: Step[] | null | undefined

	/** @throws SyntaxError for an invalid pattern. */
	constructor(source: string, flags: string) {
		this.native = new RegExp(source, flags.includes("g") ? flags : `${flags}g`)
		this.pattern = new PatternParser(source).parse()
		this.risk = riskOf(this.pattern.root)
	}

	/** Whether the pattern occurs, or null when that cannot be told in a bounded time. */
	test(text: string): boolean | null {
		if (this.isQuick(text)) {
			this.native.lastIndex = 0
			return this.native.test(text)
		}
		const steps = this.linear()
		return steps && search(steps, this.native.multiline, text, 0) !== null
	}

	/** `String.prototype.replace` for every match, with the same `$` forms in `by`. */
	replace(text: string, by: string): string | null {
		if (this.isQuick(text)) return text.replace(this.native, by)
		const steps = this.linear()
		if (!steps) return null
		let out = ""
		let done = 0
		for (const m of this.each(steps, text)) {
			const [start = 0, end = 0] = m
			out += text.slice(done, start) + this.expand(by, text, m)
			checkLength(out.length)
			done = end
		}
		return out + text.slice(done)
	}

	/** `String.prototype.split`. */
	split(text: string): string[] | null {
		if (this.isQuick(text)) return text.split(this.native)
		const steps = this.linear()
		if (!steps) return null
		if (text === "") return search(steps, this.native.multiline, text, 0) ? [] : [""]
		const parts: string[] = []
		let done = 0
		for (const m of this.each(steps, text)) {
			const [start = 0, end = 0] = m
			// An empty match splits between characters, not at the ends nor after a match.
			if (start >= text.length || end === done) continue
			parts.push(text.slice(done, start))
			for (let g = 1; g <= this.pattern.groups; g++) parts.push(captured(text, m, g) as string)
			done = end
		}
		parts.push(text.slice(done))
		return parts
	}

	/** Every match and where it starts. */
	matchAll(text: string): { text: string; index: number }[] | null {
		if (this.isQuick(text)) {
			return Array.from(text.matchAll(this.native), (m) => ({ text: m[0], index: m.index }))
		}
		const steps = this.linear()
		if (!steps) return null
		const all = Array.from(this.each(steps, text))
		return all.map(([start = 0, end = 0]) => ({ text: text.slice(start, end), index: start }))
	}

	private isQuick(text: string): boolean {
		const cost = attempts(this.risk, text.length)
		// Not so for an overflow to NaN.
		if (!(cost <= MAX_ATTEMPTS)) return false
		charge(Math.floor(cost / 4096))
		return true
	}

	private linear(): Step[] | null {
		if (this.steps === undefined) {
			try {
				this.steps = this.pattern.supported ? compile(this.pattern, this.native.flags) : null
			} catch (error) {
				if (!(error instanceof LimitExceeded)) throw error
				this.steps = null
			}
		}
		return this.steps
	}

	private *each(steps: Step[], text: string): Generator<Slots> {
		for (let from = 0; from <= text.length; ) {
			const m = search(steps, this.native.multiline, text, from)
			if (!m) return
			yield m
			const [start = 0, end = 0] = m
			from = end === start ? end + 1 : end
		}
	}

	private expand(by: string, text: string, m: Slots): string {
		const [start = 0, end = 0] = m
		return by.replace(/\$(?:([$&`'])|(\d)(\d)?)/g, (whole, sign, first, second) => {
			if (sign === "$") return "$"
			if (sign === "&") return text.slice(start, end)
			if (sign === "`") return text.slice(0, start)
			if (sign === "'") return text.slice(end)
			const both = Number(`${first}${second ?? ""}`)
			if (second !== undefined && both >= 1 && both <= this.pattern.groups) {
				return captured(text, m, both) ?? ""
			}
			const one = Number(first)
			if (one < 1 || one > this.pattern.groups) return whole
			return (captured(text, m, one) ?? "") + (second ?? "")
		})
	}
}

/** What a group captured; undefined when it took no part in the match. */
function captured(text: string, m: Slots, group: number): string | undefined {
	const start = m[group * 2]
	return start === undefined ? undefined : text.slice(start, m[group * 2 + 1])
}
