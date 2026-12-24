/**
 * A line format for a language model to write a process in.
 *
 * A model's time and cost are its output tokens, and a diagram as compact JSON
 * spends most of them on keys, quotes and ids nobody reads: flow ids, `"type":`,
 * `"from":`, the merge gateway every branch has to be routed into. This format
 * writes a path as `a > b > c`, declares a node inline the first time it is
 * used, and leaves ids, merges and the obvious gaps to {@link parseProcessText}
 * — about a quarter of the tokens of minified compact JSON on the repo's own
 * fixtures (`doc/drop-ai-generate-analysis.md` §2).
 *
 * Every line is a complete fact, so a diagram can be drawn while it is still
 * being written: {@link createProcessTextStream} reads lines as they finish.
 * JSON cannot do this without a brace scanner, and Workers AI's JSON mode cannot
 * stream at all.
 *
 * The parser never throws on its input. Anything it cannot use is reported as a
 * {@link ProcessTextProblem} and left out, and what it adds to complete the
 * diagram is listed in `fixes` — so the result always expands.
 *
 * @packageDocumentation
 */

import { parseExpression } from "@bpmnkit/feel"
import { slugify, uniqueId } from "../plan/slug.js"
import type { BpmnDefinitions, BpmnElementType } from "./bpmn-model.js"
import { expand } from "./compact.js"
import type {
	CompactDiagram,
	CompactElement,
	CompactFlow,
	CompactLane,
	CompactMessageFlow,
	CompactNote,
	CompactParticipant,
} from "./compact.js"
import { CONNECTOR_LINE, type ConnectorLine, parseConnectorLine } from "./connector-line.js"
import { FlowEdges } from "./flow-edges.js"
import { messageEndProblem } from "./swimlanes.js"

/**
 * How to write the format — the part of a system prompt that teaches it.
 *
 * It lives beside the parser so the two cannot drift: a test parses its example
 * and expects no problems.
 */
export const PROCESS_TEXT_GUIDE = `Format — one path per line, nothing else:
# Process name            (first line; add " | camunda=8.10" to target a Camunda version)
a > b > c                 sequence flow
id[kind Name]             declare a node the first time it appears; afterwards write only id
gw >(Label: condition) x  conditional branch, condition in FEEL (amount > 1000, status = "ok")
gw >(Label: default) y    branch taken when no condition holds
Kinds: start end task user service rule (DMN decision) send receive script manual call xor and or eventgw catch (wait for message or timer) throw boundary adhoc (an AI agent that chooses among tools)
Events take a trigger: start:message end:error catch:timer boundary:error (timer message signal error escalation terminate conditional compensate cancel)
Attributes after |: on=<task id> (required on boundary), nonint (non-interrupting), job=<job type>, each=<list variable> (once per item), after=<ISO duration> (timer), result=<variable>, feel=<FEEL expression> (last)
Names after |: msg=<message name> key=<FEEL> (key required where a message is waited for: catch, boundary, receive), signal=<name>, error=<code>, escalation=<code>, at=<ISO date-time> and every=<R/PT1H> (timers), called=<process id> (call)
Also after |: form=<form id> (start, user), in.<name>=<FEEL> and out.<name>=<FEEL> map variables in and out of a step (value runs to the next word=; write comparisons with spaces: a = 1)
Ad-hoc: agent[adhoc Name] is a container with flows like any node; tool[service Name | inside=agent] has no flows of its own; note <id>: text annotates a node
doc <id>: text            the element's documentation; for a tool inside an ad-hoc agent it is the description the agent chooses the tool by
lane sales[Sales team]: a, b  a and b are done by the Sales team: one line per role, after the paths
pool bank[Bank]           another party; msg pay >(Payment) bank is a message to it, msg bank > paid one from it
Ad-hoc example:
ask[start Question asked] > agent[adhoc Answer with tools] > review[user Review answer] > done[end Answered]
users[service Look up users | inside=agent]
doc users: Returns the list of sample users
note agent: Picks a tool by its description
Rules:
- One start event. Every node is on a path from it to an end event: never a node nothing leads to.
- An xor has two or more branches: exactly one is (Label: default), each other has a FEEL condition.
- A boundary starts its own line, on a task you declared, and leads to a task that handles it; never draw an arrow into a boundary.
- A boundary leads only to the handling. What happens next when nothing fails follows the task itself (read > count), never the boundary.
- A step that only works on process data (count, sum, filter, compare, pick, format a message) is a script task, never a service or plain task: its FEEL reads the variables earlier steps set with result=. read[service Read issues | result=issues] > count[script Count open issues | result=openCount feel=count(issues[state = "open"])]
- Branches that meet again are joined automatically; join parallel branches with an and node.
- Lanes and pools only when the description names roles or other parties; then every node is in one lane.
- Steps done at the same time start from an and node and meet at another. A deadline is a boundary:timer with after= on the task that may run late. A step done for every item of a list takes each=<list>; use it only when the description says every or each.

Example:
# Expense approval
start[start Expense submitted] > check[xor Amount over 1000?]
check >(Yes: amount > 1000) review[user Review expense] > pay[service Pay expense] > done[end Expense paid]
check >(No: default) auto[service Approve automatically] > pay
failed[boundary:error Payment failed | on=pay] > notify[send Notify submitter] > notice[end Payment failed]`

/** A line, or part of one, that {@link parseProcessText} could not use. */
export interface ProcessTextProblem {
	/** 1-based line number in the text. */
	line: number
	message: string
}

/**
 * A guess {@link parseProcessText} had to make, put as a question. Each answer
 * is a change request, written for a model to apply to the diagram.
 */
export interface ProcessTextQuestion {
	/** The element the guess is about. It may have been left out of the diagram. */
	elementId: string
	/** What was guessed, then the question. */
	text: string
	/** Ready answers. Empty when only the reader can say. */
	options: { label: string; change: string }[]
	/** The start of a change request for the reader to finish. */
	draft: string
}

/** What {@link parseProcessText} read. */
export interface ProcessTextResult {
	/** One process. Always valid input for `expand`. */
	diagram: CompactDiagram
	/** Text that was left out, with the line it came from. */
	problems: ProcessTextProblem[]
	/** What was added or changed to complete the diagram, e.g. a join gateway or a missing end event. */
	fixes: string[]
	/** The guesses behind the fixes that only the reader can confirm, in the order of the text. */
	questions: ProcessTextQuestion[]
	/**
	 * The `with` lines, each with the id of the element it configures. Not
	 * applied: `applyConnectorLines` from `@bpmnkit/core/connectors` writes them
	 * onto the expanded diagram.
	 */
	connectors: ConnectorRef[]
}

/** A `with` line, and the element it names in the diagram. */
export interface ConnectorRef extends ConnectorLine {
	elementId: string
}

export const KINDS: Record<string, BpmnElementType> = {
	start: "startEvent",
	end: "endEvent",
	task: "task",
	user: "userTask",
	service: "serviceTask",
	rule: "businessRuleTask",
	send: "sendTask",
	receive: "receiveTask",
	script: "scriptTask",
	manual: "manualTask",
	call: "callActivity",
	adhoc: "adHocSubProcess",
	xor: "exclusiveGateway",
	and: "parallelGateway",
	or: "inclusiveGateway",
	eventgw: "eventBasedGateway",
	catch: "intermediateCatchEvent",
	throw: "intermediateThrowEvent",
	boundary: "boundaryEvent",
}

/**
 * Words models write for a kind instead of the one the guide teaches, taken
 * from the Drop benchmark's recorded answers. Accepted without a problem: the
 * meaning is plain, and teaching them would only lengthen the prompt.
 */
export const ALIASES: Record<string, BpmnElementType> = {
	event: "intermediateCatchEvent",
	parallel: "parallelGateway",
	exclusive: "exclusiveGateway",
	gateway: "exclusiveGateway",
	inclusive: "inclusiveGateway",
	decision: "businessRuleTask",
	dmn: "businessRuleTask",
	human: "userTask",
}

export const TRIGGERS = new Set([
	"timer",
	"message",
	"signal",
	"error",
	"escalation",
	"terminate",
	"conditional",
	"compensate",
	"link",
	"cancel",
])

export const EVENTS = new Set<BpmnElementType>([
	"startEvent",
	"endEvent",
	"intermediateCatchEvent",
	"intermediateThrowEvent",
	"boundaryEvent",
])

const GATEWAYS = new Set<BpmnElementType>([
	"exclusiveGateway",
	"parallelGateway",
	"inclusiveGateway",
	"eventBasedGateway",
])

/** Gateways whose outgoing flows carry conditions, and so a default. */
const CONDITIONAL = new Set<BpmnElementType>(["exclusiveGateway", "inclusiveGateway"])

/** Task types that need a `zeebe:taskDefinition` to deploy; the id stands in when none is given. */
const JOB_TASKS = new Set<BpmnElementType>(["serviceTask", "sendTask"])

interface Node {
	element: CompactElement
	line: number
	/** The bracket text it was declared with, to tell a restatement from a new node. */
	spec: string
	/** Boundary host id, from `on=`. */
	on?: string
	/** The ad-hoc sub-process this node lives in, from `inside=`. */
	inside?: string
}

/** An id written on a `lane` or `msg` line. */
interface Ref {
	written: string
	/** The node it meant when the line was read; absent when it was not declared yet. */
	resolved?: string
}

interface Edge extends Omit<CompactFlow, "id"> {
	line: number
}

const ID = /^[A-Za-z_][\w.-]*/

/** `note <id>: text`, which is not a path and may hold any characters. */
export const NOTE_LINE = /^note\s+([A-Za-z_][\w.-]*)\s*:\s*(.*)$/i

/** `doc <id>: text`, the element's documentation; free text like a note. */
export const DOC_LINE = /^doc\s+([A-Za-z_][\w.-]*)\s*:\s*(.*)$/i

/**
 * `lane <id>[Name]: a, b`, the swimlane a role works in. Whitespace after the
 * keyword is required, so `lane_check[user …] > x` is still a path. The keywords
 * of this and the next two lines are lowercase only, as the guides teach them:
 * prose such as "Lane changes: move review into sales" starts with a capital.
 * Without a bracket the lane is named after its id, as a node is; `[]` leaves
 * it unnamed.
 */
export const LANE_LINE = /^lane\s+([A-Za-z_][\w.-]*)\s*(?:\[([^\]]*)\]\s*)?:\s*(.*)$/

/**
 * `pool <id>[Name]`, another party drawn as an empty pool; `[]` leaves it
 * unnamed. The bracket is required: without it, two words of prose such as
 * "pool party" would declare a pool.
 */
export const POOL_LINE = /^pool\s+([A-Za-z_][\w.-]*)\s*\[([^\]]*)\]\s*$/

/**
 * `msg a >(Label) b`, a message between a node and a pool. Its own keyword, so a
 * path can never mix sequence and message flows; the label is kept as written,
 * colons included, because a message has no condition.
 */
export const MESSAGE_LINE =
	/^msg\s+([A-Za-z_][\w.-]*)\s*-{0,2}>\s*(?:\(([^()]*)\)\s*)?([A-Za-z_][\w.-]*)\s*$/

/**
 * The most flows drawn in place of flows into boundary events. Each one into a
 * boundary becomes one per flow out of it, so a short text can ask for millions.
 */
const MAX_LED_FLOWS = 10_000

/** A title segment that is only attributes of a known key: `camunda=8.10`. */
// A separator is required between attributes, so a match cannot backtrack exponentially.
const HEADER_SEGMENT = /^[\s,]*(?:camunda=[^\s,|]*(?:[\s,]+|$))+$/

/** Index just past the whitespace that starts at `at`. */
function skipSpace(text: string, at: number): number {
	let i = at
	while (i < text.length && /\s/.test(text[i] as string)) i++
	return i
}

/** Index of the whitespace that ends at `end`, or `end` when there is none. */
function spaceBefore(text: string, end: number): number {
	let i = end
	while (i > 0 && /\s/.test(text[i - 1] as string)) i--
	return i
}

/** Whether `>`, `->` or `-->` starts at `at`. */
function isArrow(text: string, at: number): boolean {
	return text.startsWith(">", at) || text.startsWith("->", at) || text.startsWith("-->", at)
}

/**
 * A line that ends in an arrow, with or without a branch label: the path goes on
 * below. Read from the end, as only the last arrow counts and a line may hold many.
 *
 * @returns The line without that arrow and what follows it, or `undefined`.
 */
export function beforeDanglingArrow(text: string): string | undefined {
	let end = spaceBefore(text, text.length)
	if (text[end - 1] === ")") {
		let open = end - 2
		while (open >= 0 && text[open] !== "(" && text[open] !== ")") open--
		if (text[open] !== "(") return undefined
		end = spaceBefore(text, open)
	}
	if (text[end - 1] !== ">") return undefined
	end--
	for (let dashes = 0; dashes < 2 && text[end - 1] === "-"; dashes++) end--
	return text.slice(0, spaceBefore(text, end))
}

/**
 * The spaces and the name after a kind written without brackets
 * (` Notify sales? >(Yes) …`): up to the next arrow or the end of the text.
 *
 * @returns The text from `at` to the end of the name, or `undefined` when a
 * bracket, a parenthesis or a bar comes first.
 */
function bareName(text: string, at: number): string | undefined {
	let start = at
	while (text[start] === " ") start++
	if (start === at) return undefined
	const ends = (i: number) => i === text.length || isArrow(text, i)
	for (let i = start; ; ) {
		const next = skipSpace(text, i)
		if (i > start && ends(next)) return text.slice(at, i)
		if (next > i) {
			if (i === start && ends(next)) return text.slice(at, i + 1)
			i = next
			continue
		}
		if (i === text.length || "[]()>|".includes(text[i] as string)) break
		i++
	}
	// Two spaces or more straight before the arrow: the last of them is the name
	return start - at > 1 && ends(skipSpace(text, start)) ? text.slice(at, start) : undefined
}

/**
 * Where a bracket that is never closed ends: after a `)` or before the spaces
 * that an arrow follows, else at the end of the text.
 *
 * @returns The text from `at` to there, or `undefined` when a bracket comes first.
 */
function unclosedText(text: string, at: number): string | undefined {
	for (let i = at; i < text.length; ) {
		const next = skipSpace(text, i)
		if (next > i) {
			if (isArrow(text, next)) return text.slice(at, i)
			i = next
			continue
		}
		if (text[i] === "[" || text[i] === "]") return undefined
		if (text[i] === ")" && isArrow(text, skipSpace(text, i + 1))) return text.slice(at, i + 1)
		i++
	}
	return text.slice(at)
}

/**
 * Pairs every `open` in the text with the `close` that matches it, in one pass.
 * Quoted text is skipped, so a FEEL string holding a bracket does not end it.
 *
 * @returns The index of the `close` for the `open` at an index, or -1.
 */
function pairBrackets(text: string, open: string, close: string): (start: number) => number {
	const pairs = new Map<number, number>()
	// Whether a character is quoted depends on the quotes since the bracket that is
	// asked about, so those opened after an odd and an even number pair up apart.
	const opened: [number[], number[]] = [[], []]
	let quotes: 0 | 1 = 0
	for (let i = 0; i < text.length; i++) {
		const ch = text[i]
		if (ch === '"') quotes = quotes === 0 ? 1 : 0
		else if (ch === open) opened[quotes].push(i)
		else if (ch === close) {
			const start = opened[quotes].pop()
			if (start !== undefined) pairs.set(start, i)
		}
	}
	return (start) => pairs.get(start) ?? -1
}

/**
 * Splits `feel=` off a declaration's attributes. A FEEL expression has spaces and
 * commas, so it takes the rest of them: `| result=open feel=count(issues[state = "open"])`.
 *
 * @returns The other attributes, and the expression with its leading `=`, if any.
 */
export function splitFeel(attrs: string): { plain: string; feel?: string } {
	const at = /(?:^|[\s,|])feel=/.exec(attrs)
	if (!at) return { plain: attrs }
	const feel = attrs.slice(at.index + at[0].length).trim()
	if (feel === "") return { plain: attrs.slice(0, at.index) }
	return { plain: attrs.slice(0, at.index), feel: feel.startsWith("=") ? feel : `= ${feel}` }
}

/**
 * Takes the `in.<target>=<FEEL>` and `out.<target>=<FEEL>` mappings off a declaration's
 * attributes. A value runs up to the next ` <word>=` or the end, so it may hold spaces,
 * commas and `=` spaced as FEEL comparison is written (`if a = 1 then …`); an unspaced
 * ` a=1` inside it reads as the next attribute. Call {@link splitFeel} first: `feel=`
 * is last and takes the rest, mappings included.
 *
 * @returns The other attributes, and each mapping's target and FEEL, in order.
 */
export function splitMappings(attrs: string): {
	plain: string
	mappings: { direction: "in" | "out"; target: string; value: string }[]
} {
	const mappings: { direction: "in" | "out"; target: string; value: string }[] = []
	let plain = attrs
	for (;;) {
		const at = /(?:^|[\s,|])(in|out)\.([A-Za-z_][\w.-]*)=/.exec(plain)
		if (!at) return { plain, mappings }
		const start = at.index + at[0].length
		const next = /\s[A-Za-z_][\w.-]*=/.exec(plain.slice(start))
		const end = next ? start + next.index : plain.length
		mappings.push({
			direction: at[1] as "in" | "out",
			target: at[2] as string,
			// FEEL never ends in `|` or `,`: that is the separator before the next attribute
			value: plain
				.slice(start, end)
				.replace(/(?<![\s,|])[\s,|]+$/, "")
				.trim(),
		})
		plain = `${plain.slice(0, at.index)} ${plain.slice(end)}`
	}
}

/** Words that name the handling of a failure, a timeout or a cancellation. */
const HANDLING =
	/\b(?:fail\w*|error\w*|handle\w*|alert\w*|notify\w*|retr(?:y|ies)|escalat\w*|cancel\w*|reject\w*|abort\w*|roll\s?back|compensat\w*|timeout|timed out|late)\b/i

/** Whether `element` reads as the handling of what a boundary catches. */
function handles(element: CompactElement | undefined): boolean {
	if (element === undefined) return false
	return HANDLING.test(element.name ?? "") || HANDLING.test(element.id.replace(/[_.-]+/g, " "))
}

/**
 * The type a kind word names, or `undefined`. Own keys only: `KINDS["constructor"]`
 * would find `Object.prototype`'s member and make a node whose type is a function.
 */
export function kindOf(word: string): BpmnElementType | undefined {
	if (Object.hasOwn(KINDS, word)) return KINDS[word]
	if (Object.hasOwn(ALIASES, word)) return ALIASES[word]
	return undefined
}

/** The type a bare id suggests, for a node written without a kind or never declared. */
function typeFromId(id: string): BpmnElementType {
	// `pick > and`, `and > dispatch`: the kind written as if it were an id.
	const kind = kindOf(id.toLowerCase())
	if (kind !== undefined && GATEWAYS.has(kind)) return kind
	if (/^start/i.test(id)) return "startEvent"
	if (/^(end|done|finish)/i.test(id)) return "endEvent"
	return "task"
}

/**
 * `send_email` / `sendEmail` → "Send email": a readable name for a node, lane
 * or pool the model never named.
 */
export function nameFromId(id: string): string {
	const words = id
		.replace(/([a-z0-9])([A-Z])/g, "$1 $2")
		.replace(/[_.-]+/g, " ")
		.trim()
		.toLowerCase()
	return words.charAt(0).toUpperCase() + words.slice(1)
}

/** A path line split into its parts. */
export interface PathTokens {
	/** The nodes in the order written, each with the bracket text it was declared with, if any. */
	refs: { id: string; spec?: string }[]
	/** The label of each arrow, between `refs[k]` and `refs[k + 1]`. */
	labels: (string | undefined)[]
	/** A parenthesised note after the last node, which carries no meaning. */
	note?: string
	/** Ids written with spaces (`call back[…]`), and the id each was read as. */
	joined?: { written: string; id: string }[]
	/** Ids whose bracket was never closed, read as closed where the name ends. */
	unclosed?: string[]
	/** Kinds written with a name but no brackets after an arrow (`> end Done`), read as declared. */
	bracketless?: string[]
}

/**
 * Splits one complete path line (`a[kind Name] >(Label: cond) b > c`) into its
 * node references and arrow labels, or says where it stops making sense.
 *
 * Shared by {@link parseProcessText} and the change-script parser, so the two
 * read paths the same way.
 */
export function tokenizePath(text: string): PathTokens | { error: string } {
	const refs: PathTokens["refs"] = []
	const labels: PathTokens["labels"] = []
	const joined: NonNullable<PathTokens["joined"]> = []
	const unclosed: string[] = []
	const bracketless: string[] = []
	let note: string | undefined
	const closing = pairBrackets(text, "[", "]")
	const labelEnd = pairBrackets(text, "(", ")")
	let i = 0
	for (;;) {
		let id = ID.exec(text.slice(i))?.[0]
		// `1[service List runs] > 2[xor …]`: numbers for ids, which BPMN ids cannot start with
		const number =
			id === undefined ? /^\d[\w-]*(?=\s*(?:\[|-{0,2}>))/.exec(text.slice(i))?.[0] : undefined
		if (number !== undefined) {
			id = `n${number}`
			if (!joined.some((j) => j.id === id)) joined.push({ written: number, id })
			i += number.length
		} else if (id === undefined) {
			return { error: `expected a node id at "${text.slice(i, i + 20)}"` }
		} else {
			i += id.length
		}
		// `call back[service …]`: words before a bracket are one id
		const words = /^((?: +[A-Za-z_][\w.-]*)+)(?= *\[)/.exec(text.slice(i))?.[1]
		if (words !== undefined) {
			const written = `${id}${words}`
			id = written.split(/ +/).join("_")
			joined.push({ written, id })
			i += words.length
		}
		let spec: string | undefined
		// `… > xor Notify sales? >(Yes: …)`: a kind and a name without brackets, after an
		// arrow. At the start of a line it is more likely prose ("end of the answer").
		const bare = refs.length > 0 && Object.hasOwn(KINDS, id) ? bareName(text, i) : undefined
		if (bare !== undefined) {
			spec = `${id} ${bare.trim()}`
			bracketless.push(id)
			i += bare.length
		}
		// `done-end [end Done]`: a space before the bracket still declares.
		const gap = /^ +\[/.exec(text.slice(i))
		if (gap) i += gap[0].length - 1
		if (text[i] === "[") {
			let end = closing(i)
			let after = end + 1
			if (end < 0) {
				// `start[start HR) > …` or `end[Page created` at the end of the line: the
				// bracket closes where its name plainly ends, before the next arrow
				const open = unclosedText(text, i + 1)
				if (open === undefined || open.trim() === "") return { error: `"${id}[" is not closed` }
				const closer = open.endsWith(")") ? 1 : 0
				end = i + 1 + open.length - closer
				after = i + 1 + open.length
				unclosed.push(id)
			}
			spec = text.slice(i + 1, end).trim()
			i = after
		}
		refs.push({ id, spec })

		while (text[i] === " ") i++
		if (i >= text.length) break
		// `gr[xor Reproducible?]   (ADDED)`: a note after the last node, most
		// often marking what a change added.
		const trailing = /^\([^()]*\)\s*$/.exec(text.slice(i))?.[0]
		if (trailing !== undefined) {
			note = trailing.trim()
			break
		}
		// `->` and `-->` are what a model reaches for from Mermaid; take them too.
		const arrow = /^-{0,2}>/.exec(text.slice(i))?.[0]
		if (arrow === undefined) return { error: `expected ">" at "${text.slice(i, i + 20)}"` }
		i += arrow.length
		let label: string | undefined
		// `credit > (No: default) decision`: a space before the label
		const spaced = /^ +\(/.exec(text.slice(i))
		if (spaced) i += spaced[0].length - 1
		if (text[i] === "(") {
			const end = labelEnd(i)
			if (end < 0) return { error: "edge label is not closed" }
			label = text.slice(i + 1, end)
			i = end + 1
		}
		labels.push(label)
		while (text[i] === " ") i++
		// `gw >(No: default) > next`: a second arrow after the label.
		if (label !== undefined && text[i] === ">") {
			i++
			while (text[i] === " ") i++
		}
	}
	const tokens: PathTokens = { refs, labels }
	if (note !== undefined) tokens.note = note
	if (joined.length > 0) tokens.joined = joined
	if (unclosed.length > 0) tokens.unclosed = unclosed
	if (bracketless.length > 0) tokens.bracketless = bracketless
	return tokens
}

/**
 * Keeps a condition only if it is FEEL.
 *
 * Models write the branch they mean in prose as often as in FEEL
 * (`No: is not approved`). As an expression that fails at deploy time; as the
 * branch's label it still says what was meant, and the missing condition is
 * one the lint names and a reader can fill in.
 */
export function conditionOrLabel(edge: Pick<CompactFlow, "name" | "condition" | "isDefault">): {
	edge: Pick<CompactFlow, "name" | "condition" | "isDefault">
	problem?: string
} {
	if (edge.condition === undefined) return { edge }
	const prose = edge.condition.slice(1).trim()
	if (parseExpression(prose).errors.length === 0) return { edge }
	const { condition: _dropped, ...rest } = edge
	return {
		edge: { ...rest, name: edge.name ? `${edge.name}: ${prose}` : prose },
		problem: `condition "${prose}" is not FEEL; kept as the branch label`,
	}
}

class Reader {
	readonly nodes = new Map<string, Node>()
	/**
	 * The node each written id means now. Models reuse an id for a second node
	 * (`done[end Approved]`, later `done[end Rejected]`); the second becomes
	 * `done_2`, and a bare `done` after it means the latest one.
	 */
	private readonly current = new Map<string, string>()
	/** The latest node declared under each written id. */
	private readonly declared = new Map<string, string>()
	/** The first node declared under each written id. */
	private readonly firstDeclared = new Map<string, string>()
	/** The node each written id and bracket text declared. */
	private readonly statedAs = new Map<string, string>()
	/** The number at the end of the latest id made from each written id. */
	private readonly lastNumber = new Map<string, number>()
	private readonly taken = new Set<string>()
	readonly edges: Edge[] = []
	readonly problems: ProcessTextProblem[] = []
	/** What reading a declaration repaired, listed with the parser's other fixes. */
	readonly fixes: string[] = []
	/** `with` lines, with the written id resolved to the node it meant when read. */
	readonly connectors: ConnectorRef[] = []
	/** `note` lines, with the written id resolved to the node it meant when read. */
	readonly notes: { elementId: string; written: string; text: string; line: number }[] = []
	/** `doc` lines, with the written id resolved to the node it meant when read. */
	readonly docs: { elementId: string; written: string; text: string; line: number }[] = []
	/** `lane` lines. A member already declared is resolved when read, as a note is. */
	readonly lanes: {
		written: string
		name?: string
		/** Written with an empty `[]`: no name, not even one taken from the id. */
		unnamed?: true
		members: Ref[]
		line: number
	}[] = []
	/** `pool` lines. */
	readonly pools: { written: string; name?: string; line: number }[] = []
	/** `msg` lines. */
	readonly messages: { from: Ref; to: Ref; name?: string; line: number }[] = []
	/** Catch and boundary events written without a trigger, and made message events. */
	readonly guessedMessage = new Set<string>()
	title: string | undefined
	/** `executionPlatformVersion` from `# Name | camunda=8.10`. */
	platformVersion: string | undefined
	/** A line that ended in an arrow, waiting for the line that continues it. */
	private carry: { text: string; line: number } | undefined
	/** The last node of the last path read, which a line starting with an arrow continues. */
	private tail: string | undefined

	/** An id as written, and the node it meant when its line was read, if it was declared by then. */
	ref(written: string): Ref {
		const resolved = this.current.get(written)
		return resolved === undefined ? { written } : { written, resolved }
	}

	/**
	 * The node a reference means. One read before its node was declared means the
	 * first node declared under that id, as the line came before any reuse.
	 */
	resolve(ref: Ref): string {
		return ref.resolved ?? this.firstDeclared.get(ref.written) ?? ref.written
	}

	/** Reads `lane`, `pool` and `msg` lines. Returns whether the line was one. */
	private swimlane(text: string, n: number): boolean {
		const lane = LANE_LINE.exec(text)
		if (lane) {
			const name = lane[2]?.trim()
			const members = (lane[3] ?? "")
				.split(/[\s,]+/)
				.filter(Boolean)
				.map((id) => this.ref(id))
			this.lanes.push({
				written: lane[1] as string,
				...(name ? { name } : name === "" ? { unnamed: true } : {}),
				members,
				line: n,
			})
			return true
		}
		const pool = POOL_LINE.exec(text)
		if (pool) {
			const name = pool[2]?.trim()
			this.pools.push({ written: pool[1] as string, ...(name ? { name } : {}), line: n })
			return true
		}
		const message = MESSAGE_LINE.exec(text)
		if (message) {
			const name = message[2]?.trim()
			this.messages.push({
				from: this.ref(message[1] as string),
				to: this.ref(message[3] as string),
				...(name ? { name } : {}),
				line: n,
			})
			return true
		}
		return false
	}

	/** Reads the attributes after the bar of the title line. */
	private header(attrs: string, n: number): void {
		for (const attr of attrs.split(/[\s,|]+/).filter(Boolean)) {
			const [key, value = ""] = attr.split("=", 2)
			const version = /^(\d+)\.(\d+)(?:\.(\d+))?$/.exec(value)
			if (key === "camunda" && version) {
				this.platformVersion = `${version[1]}.${version[2]}.${version[3] ?? "0"}`
			} else {
				this.problems.push({ line: n, message: `unknown title attribute "${attr}"; ignored` })
			}
		}
	}

	/** Reads one line. Returns whether it added anything. */
	line(raw: string, n: number): boolean {
		let text = raw.trim()
		if (this.carry !== undefined) {
			if (text === "") return false
			text = `${this.carry.text} ${text}`
			this.carry = undefined
		}
		if (text === "" || text.startsWith("```") || text.startsWith("//")) return false
		if (text.startsWith("#")) {
			if (this.title === undefined) {
				const parts = text.replace(/^#+/, "").split("|")
				// Peel segments off the end while they are all `camunda=…`; anything else is
				// part of the name (`# Order | Payment flow`).
				let keep = parts.length
				while (keep > 1 && HEADER_SEGMENT.test(parts[keep - 1] ?? "")) keep--
				this.title = parts.slice(0, keep).join("|").trim() || undefined
				this.header(parts.slice(keep).join("|"), n)
			}
			return false
		}
		if (CONNECTOR_LINE.test(text)) {
			const connector = parseConnectorLine(text, n, this.problems)
			if (connector) {
				this.connectors.push({
					...connector,
					elementId: this.current.get(connector.id) ?? connector.id,
				})
			}
			return false
		}
		const note = NOTE_LINE.exec(text)
		if (note) {
			const written = note[1] as string
			this.notes.push({
				elementId: this.current.get(written) ?? written,
				written,
				text: (note[2] ?? "").trim(),
				line: n,
			})
			return true
		}
		const doc = DOC_LINE.exec(text)
		if (doc) {
			const written = doc[1] as string
			this.docs.push({
				elementId: this.current.get(written) ?? written,
				written,
				text: (doc[2] ?? "").trim(),
				line: n,
			})
			return true
		}
		if (this.swimlane(text, n)) return true
		// `> stop[end Done]`: the path above wrapped before its arrow
		if (/^-{0,2}>/.test(text) && this.tail !== undefined) {
			this.problems.push({
				line: n,
				message: `the line starts with ">"; read it as continuing "${this.tail}"`,
			})
			text = `${this.tail} ${text}`
		}
		// `engineer[user Fix issue] >` then the next step on the next line: models
		// wrap a long path. The line is read once it is complete.
		if (beforeDanglingArrow(text) !== undefined) {
			this.carry = { text, line: n }
			return false
		}
		return this.read(text, n)
	}

	/** Reads a line still waiting for its continuation, without its last arrow. */
	finish(): boolean {
		const carry = this.carry
		if (carry === undefined) return false
		this.carry = undefined
		this.problems.push({
			line: carry.line,
			message: 'the line ends with ">" and nothing follows; read without it',
		})
		return this.read(beforeDanglingArrow(carry.text) ?? carry.text, carry.line)
	}

	private read(text: string, n: number): boolean {
		// Parse the whole line before keeping any of it, so a line that fails half
		// way leaves nothing behind.
		const path = tokenizePath(text)
		if ("error" in path) return this.fail(n, path.error)
		if (path.note !== undefined) {
			this.problems.push({ line: n, message: `ignored the note "${path.note}"` })
		}
		for (const id of path.bracketless ?? []) {
			this.problems.push({
				line: n,
				message: `"${id} …" has no brackets; read it as declaring "${id}"`,
			})
		}
		for (const id of path.unclosed ?? []) {
			this.problems.push({
				line: n,
				message: `"${id}[" is not closed; closed it where its name ends`,
			})
		}
		for (const { written, id } of path.joined ?? []) {
			this.problems.push({ line: n, message: `"${written}" is not an id; read as "${id}"` })
		}
		const { refs, labels } = path

		// Declarations and references resolve left to right, so a chain that
		// reuses an id (`task[A] > task[B]`) links the nodes in the order written.
		const ids = refs.map((ref, k) =>
			ref.spec !== undefined
				? this.declare(ref.id, ref.spec, n, k > 0)
				: (this.current.get(ref.id) ?? ref.id),
		)
		for (let k = 0; k < labels.length; k++) {
			const from = ids[k]
			const to = ids[k + 1]
			if (from !== undefined && to !== undefined) {
				this.edges.push({ from, to, line: n, ...this.feelOrLabel(edgeLabel(labels[k]), n) })
			}
		}
		this.tail = ids.at(-1)
		return true
	}

	/** {@link conditionOrLabel}, with its problem recorded against line `n`. */
	private feelOrLabel(
		edge: Pick<CompactFlow, "name" | "condition" | "isDefault">,
		n: number,
	): Pick<CompactFlow, "name" | "condition" | "isDefault"> {
		const { edge: kept, problem } = conditionOrLabel(edge)
		if (problem !== undefined) this.problems.push({ line: n, message: problem })
		return kept
	}

	private fail(n: number, message: string): false {
		this.problems.push({ line: n, message })
		return false
	}

	/** {@link uniqueId}, but counting on from the last number given to `written`. */
	private freeId(written: string): string {
		let n = this.lastNumber.get(written) ?? 1
		let id = n === 1 ? written : `${written}_${n}`
		while (this.taken.has(id)) id = `${written}_${++n}`
		this.lastNumber.set(written, n)
		this.taken.add(id)
		return id
	}

	/**
	 * Declares a node and returns the id it was stored under.
	 *
	 * @param afterArrow - Whether it follows a `>` on its line. A reused id there
	 * is the next step of a path (`check > done[end Rejected]`); at the start of a
	 * line it is the model revising a node it has already written.
	 */
	private declare(written: string, spec: string, n: number, afterArrow: boolean): string {
		// Restating a node is harmless; the same id for something else is a new node.
		const stated = `${written} ${spec.toLowerCase()}`
		const same = this.statedAs.get(stated)
		if (same !== undefined) {
			this.current.set(written, same)
			return same
		}
		const earlierId = this.declared.get(written)
		const earlier = earlierId === undefined ? undefined : this.nodes.get(earlierId)
		if (earlierId !== undefined && earlier) {
			// Only a real kind after an arrow, or a boundary, makes a second node.
			// `and[kind and]` or `ord[id=ord kind=start]` annotate the node already
			// there, and `validate[xor …] > …` restarts from it.
			const word = spec.split(/[\s|]/, 1)[0]?.toLowerCase().split(":")[0] ?? ""
			const kind = kindOf(word)
			// A boundary is always new: it cannot be a revision of the task it sits on.
			// `send[…] > send[post Slack message to #support]`: a name of several words
			// after an arrow is a second node, whatever its kind word
			const named = afterArrow && !spec.includes("=") && spec.trim().split(/\s+/).length >= 3
			if ((kind === undefined && !named) || (!afterArrow && kind !== "boundaryEvent")) {
				this.problems.push({
					line: n,
					message: `"${written}" is already declared on line ${earlier.line}; ignored "${spec}"`,
				})
				return earlierId
			}
		}
		// Read before the id is remapped: in `pay[boundary:error … | on=pay]` the
		// host is the earlier `pay`.
		const meant = (ref: string) => this.current.get(ref) ?? ref
		const hostOf = new Map<string, string>()
		for (const match of spec.matchAll(/\b(?:on|inside)=([\w.-]+)/g)) {
			if (match[1]) hostOf.set(match[1], meant(match[1]))
		}
		const id = this.freeId(written)
		this.current.set(written, id)
		this.declared.set(written, id)
		if (!this.firstDeclared.has(written)) this.firstDeclared.set(written, id)
		this.statedAs.set(stated, id)
		if (earlier) {
			this.problems.push({
				line: n,
				message: `"${written}" on line ${earlier.line} is a different node; this one is "${id}"`,
			})
		}
		const bar = spec.indexOf("|")
		// `boundary:timer on=poll`: an attribute written before the bar is one still
		const loose =
			/(?<!\s)\s+((?:on|job|each|after|at|every|result|msg|key|signal|error|escalation|called)=\S+|nonint)(?=\s|$)/g
		const beforeBar = bar < 0 ? spec : spec.slice(0, bar)
		const head = beforeBar.replace(loose, "").trim()
		const attrs =
			[...beforeBar.matchAll(loose)].map((m) => m[1]).join(" ") +
			(bar < 0 ? "" : ` ${spec.slice(bar + 1)}`)
		const space = head.search(/\s/)
		const kindWord = space < 0 ? head : head.slice(0, space)
		const name = space < 0 ? undefined : head.slice(space + 1).trim() || undefined
		const [kind = "", trigger] = kindWord.toLowerCase().split(":")

		let type = kindOf(kind)
		let label = name
		if (type === undefined) {
			// Most often the kind was left out (`start[Order placed]`): the whole
			// head is the name, and the id is the best remaining hint at the type.
			type = typeFromId(id)
			label = head || undefined
			this.problems.push({ line: n, message: `unknown kind "${kind}" for "${id}"; used ${type}` })
		}
		const element: CompactElement = { id, type }
		if (trigger !== undefined) {
			if (!EVENTS.has(type)) {
				this.problems.push({
					line: n,
					message: `"${kind}" takes no trigger; ignored ":${trigger}"`,
				})
			} else if (!TRIGGERS.has(trigger)) {
				// `start:order received` — a name written where the trigger goes. When the
				// name already says it (`start:kyc Start KYC`), the word is only noise.
				const word = kindWord.slice(kindWord.indexOf(":") + 1)
				const said = label?.toLowerCase().split(/\W+/).includes(trigger) ?? false
				if (!said) label = [word, label].filter(Boolean).join(" ")
				this.problems.push({
					line: n,
					message: `unknown trigger "${trigger}" for "${id}"; ${said ? "ignored, the name already says it" : "read as part of the name"}`,
				})
			} else if (trigger === "link") {
				// A link event needs a link name and a partner, which this format cannot
				// write; in a path a model means a milestone by it.
				if (type === "intermediateCatchEvent") element.type = "intermediateThrowEvent"
				this.problems.push({
					line: n,
					message: `"${id}" cannot be a link event here; made it a plain event`,
				})
			} else {
				element.eventType = trigger
			}
		}
		// `paid[catch Paid | msg=payment-received]`: an attribute naming what the event
		// waits for or throws is its trigger, when the kind word did not say one
		if (EVENTS.has(element.type) && element.eventType === undefined) {
			const named = /(?:^|[\s,|])(msg|signal|error|escalation|at|every)=\S/.exec(attrs)?.[1]
			const trigger = named === undefined ? undefined : NAMED_TRIGGERS.get(named)
			if (trigger !== undefined && !(trigger === "timer" && element.type === "endEvent"))
				element.eventType = trigger
		}
		if (label) element.name = label
		// A catch or boundary event waits for something, and cannot deploy without
		// saying what. Unnamed, it is most often a message: "Payment confirmed".
		// `queue[event catch Send to SQS]` is named for a call it makes, not for what it waits
		// for: it is a service task, as every call to an outside system is
		const call =
			element.type === "intermediateCatchEvent" && element.eventType === undefined
				? /^(?:(?:catch|throw|event)\s+)?((?:send|post|publish|call|notify|invoke|push|upload|create|update|delete|run|trigger)\b.*)$/i.exec(
						label ?? "",
					)?.[1]
				: undefined
		if (call !== undefined) {
			element.type = "serviceTask"
			element.name = call
			this.problems.push({
				line: n,
				message: `"${id}" is named for a call it makes, "${call}"; made it a service task`,
			})
		} else if (
			(element.type === "intermediateCatchEvent" || element.type === "boundaryEvent") &&
			element.eventType === undefined
		) {
			element.eventType = "message"
			this.guessedMessage.add(id)
			this.problems.push({
				line: n,
				message: `"${id}" waits for nothing in particular; made it a message event`,
			})
		}

		const node: Node = { element, line: n, spec }
		const split = splitFeel(attrs)
		const { feel } = split
		const { plain, mappings } = splitMappings(split.plain)
		const mapped = { inputs: new Map<string, string>(), outputs: new Map<string, string>() }
		for (const { direction, target, value } of mappings) {
			const source = value.startsWith("=") ? value : `=${value}`
			if (value === "" || parseExpression(source.slice(1)).errors.length > 0) {
				this.problems.push({
					line: n,
					message: `${direction}.${target}= on "${id}" is not FEEL; kept for the reader to correct`,
				})
			}
			mapped[direction === "in" ? "inputs" : "outputs"].set(target, source)
		}
		if (mapped.inputs.size > 0) element.inputs = Object.fromEntries(mapped.inputs)
		if (mapped.outputs.size > 0) element.outputs = Object.fromEntries(mapped.outputs)
		const headers = new Map<string, string>()
		// `| on=pay | nonint`: a second bar is only another separator.
		for (const attr of plain.split(/[\s,|]+/).filter(Boolean)) {
			const [key, value] = attr.split("=", 2)
			if (key === "on" && value) node.on = hostOf.get(value) ?? value
			else if (key === "inside" && value) node.inside = hostOf.get(value) ?? value
			// `c[call Run child | job=child]`: what a call activity runs is a process, not a job
			else if (key === "job" && value && element.type === "callActivity")
				element.calledProcess = value
			else if (key === "job" && value) element.jobType = value
			else if (key === "called" && value && element.type === "callActivity")
				element.calledProcess = value
			else if (key === "decision" && value && element.type === "businessRuleTask")
				element.decisionId = value
			else if (
				key === "key" &&
				value &&
				(EVENTS.has(element.type) || element.type === "receiveTask")
			)
				element.correlationKey = value.startsWith("=") ? value : `=${value}`
			else if (key === "msg" && value && element.type === "receiveTask") element.messageName = value
			else if (key !== undefined && value && NAMED_TRIGGERS.has(key) && EVENTS.has(element.type)) {
				const trigger = NAMED_TRIGGERS.get(key)
				if (element.eventType !== trigger) {
					this.problems.push({
						line: n,
						message: `${key}= takes a ${trigger} event; ignored on "${id}"`,
					})
				} else if (key === "msg") element.messageName = value
				else if (key === "signal") element.signalName = value
				else if (key === "error") element.errorCode = value
				else if (key === "escalation") element.escalationCode = value
				else if (key === "at") element.timerDate = value
				else if (cycle(value) !== undefined) element.timerCycle = cycle(value)
				else
					this.problems.push({
						line: n,
						message: `every=${value} on "${id}" is not a repeating interval (R/PT1H); ignored`,
					})
			} else if (key === "nonint" && value === undefined) element.interrupting = false
			else if (
				key === "form" &&
				value &&
				(element.type === "startEvent" || element.type === "userTask")
			) {
				element.formId = value
				if (element.type === "userTask") element.nativeUserTask = true
			} else if (key === "form" && value) {
				this.problems.push({
					line: n,
					message: `form= takes a start or user node; ignored on "${id}"`,
				})
			} else if (key === "each" && value && GATEWAYS.has(element.type) && element.name) {
				// `and[and Process every recipient | each=recipients]`: a step, run per item
				this.problems.push({
					line: n,
					message: `"${id}" is a gateway with each=, named like a step; made it a task run per item`,
				})
				element.type = "task"
				element.multiInstance = {
					collection: value.startsWith("=") ? value : `=${value}`,
					element: itemOf(value.replace(/^=/, "")),
				}
			} else if (key === "each" && value && ACTIVITIES.has(element.type)) {
				element.multiInstance = {
					collection: value.startsWith("=") ? value : `=${value}`,
					element: itemOf(value.replace(/^=/, "")),
				}
			} else if (key === "after" && value && EVENTS.has(element.type) && duration(value)) {
				// `delay[boundary:error Timeout | after=P1D]`: only a timer waits for a time
				if (element.eventType !== "timer" && element.type !== "endEvent") {
					this.problems.push({
						line: n,
						message: `"${id}" waits ${value}, which only a timer does; made it a timer event`,
					})
					element.eventType = "timer"
				}
				element.timerDuration = duration(value)
			} else if (key === "result" && value && ACTIVITIES.has(element.type)) {
				element.resultVariable = value
			} else if (
				key === "retries" &&
				value &&
				(element.type === "serviceTask" || element.type === "sendTask")
			) {
				element.retries = value
			} else if (
				key?.startsWith("header.") &&
				key.length > 7 &&
				value &&
				ACTIVITIES.has(element.type)
			) {
				headers.set(key.slice(7), value)
			} else if (key !== undefined && value && USER_ATTRS.has(key) && element.type === "userTask") {
				const field = USER_ATTRS.get(key) as USERFIELD
				// `;` separates list items: `,` already separates attributes
				if (field === "priority") element.priority = /^\d+$/.test(value) ? Number(value) : value
				else element[field] = value.replace(/;/g, ",")
			} else if (key !== undefined && value && (key === "retries" || USER_ATTRS.has(key))) {
				this.problems.push({
					line: n,
					message: `${key}= takes a ${key === "retries" ? "service or send" : "user"} task; ignored on "${id}"`,
				})
			} else {
				const typo = /^([A-Za-z][\w.-]*)=+(.+)$/.exec(attr)
				const hint = attr.includes("==") && typo ? `; did you mean ${typo[1]}=${typo[2]}` : ""
				this.problems.push({
					line: n,
					message: `unknown attribute "${attr}" on "${id}"${hint}; ignored`,
				})
			}
		}
		if (headers.size > 0) element.taskHeaders = Object.fromEntries(headers)
		if (feel !== undefined) {
			// `calc[task Count open issues | feel=…]`: a step that evaluates FEEL is a script task
			if (element.type === "task") element.type = "scriptTask"
			if (EVENTS.has(element.type) && element.eventType === "conditional") {
				// `ready[catch:conditional | feel=stock > 0]`: the condition it waits for
				element.condition = feel
				if (parseExpression(feel.slice(1)).errors.length > 0) {
					this.problems.push({
						line: n,
						message: `feel= on "${id}" is not FEEL; kept for the reader to correct`,
					})
				}
			} else if (element.type === "scriptTask") {
				element.script = feel
				element.resultVariable ??= id
				if (parseExpression(feel.slice(1)).errors.length > 0) {
					this.problems.push({
						line: n,
						message: `feel= on "${id}" is not FEEL; kept for the reader to correct`,
					})
				}
			} else {
				this.problems.push({
					line: n,
					message: `only a script task evaluates feel=; ignored on "${id}"`,
				})
			}
		}
		// `late[catch:timer | on=poll after=PT5M]`: an event on a task is a boundary event
		const host = node.on === undefined ? undefined : this.nodes.get(node.on)?.element
		if (element.type === "intermediateCatchEvent" && host && ACTIVITIES.has(host.type)) {
			element.type = "boundaryEvent"
			this.problems.push({
				line: n,
				message: `"${id}" is a catch event on "${node.on}"; made it a boundary event`,
			})
		}
		// "Send email to each stakeholder": a step its name says is done per item runs once
		// per item of the list of them, whose variable only the reader can name for sure
		const per = /\b(?:each|every)\s+([a-z]{3,})\b/i.exec(label ?? "")?.[1]?.toLowerCase()
		if (
			per &&
			!TIME_WORDS.has(per) &&
			ACTIVITIES.has(element.type) &&
			element.multiInstance === undefined
		) {
			const list =
				per.endsWith("y") && !/[aeiou]y$/.test(per) ? `${per.slice(0, -1)}ies` : `${per}s`
			element.multiInstance = { collection: `=${list}`, element: per }
			this.fixes.push(`"${id}" runs once per ${per}, over the list "${list}"`)
		}
		// `late[boundary:timer 5 minutes | on=poll]`: a timer's name says how long it waits
		if (element.eventType === "timer" && element.timerDuration === undefined && label) {
			const said = duration(label)
			if (said) element.timerDuration = said
		}
		this.nodes.set(id, node)
		return id
	}
}

type USERFIELD = "assignee" | "candidateGroups" | "candidateUsers" | "dueDate" | "priority"
/** Text attribute → user task field (assignment, schedule, priority). */
const USER_ATTRS = new Map<string, USERFIELD>([
	["assignee", "assignee"],
	["groups", "candidateGroups"],
	["users", "candidateUsers"],
	["due", "dueDate"],
	["priority", "priority"],
])

/** "Every day" is a schedule, not a list. */
const TIME_WORDS = new Set([
	"second",
	"minute",
	"hour",
	"day",
	"week",
	"month",
	"quarter",
	"year",
	"morning",
	"evening",
	"night",
	"time",
	"other",
])

/** Element types `each=` makes multi-instance. */
const ACTIVITIES = new Set<BpmnElementType>([
	"task",
	"serviceTask",
	"sendTask",
	"receiveTask",
	"userTask",
	"manualTask",
	"scriptTask",
	"businessRuleTask",
	"callActivity",
	"subProcess",
])

/** The variable one item of a list is in: `recipients` → `recipient`, else `item`. */
function itemOf(collection: string): string {
	if (!/^[A-Za-z_]\w*$/.test(collection)) return "item"
	if (collection.endsWith("ies") && collection.length > 4) return `${collection.slice(0, -3)}y`
	if (collection.endsWith("s") && !collection.endsWith("ss") && collection.length > 3)
		return collection.slice(0, -1)
	return "item"
}

const UNITS: Record<string, string> = { s: "S", m: "M", h: "H", d: "D", w: "W" }

/**
 * An ISO 8601 duration from what models write: `PT5M` as it is, `5m`, `5 min`,
 * `5 minutes`, `2 hours` or `1 day`, also inside a name ("Wait 5 minutes").
 */
/** A readable decision id from a task name: `Assess risk` → `assess-risk`. */
export function decisionIdFrom(name: string): string | undefined {
	const id = name
		.trim()
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, "-")
		.replace(/^-+|-+$/g, "")
	if (id === "") return undefined
	return /^[a-z]/.test(id) ? id : `decision-${id}`
}

/** The trigger an attribute names (`msg=` a message): {@link parseProcessText} reads it as the event's. */
const NAMED_TRIGGERS = new Map([
	["msg", "message"],
	["signal", "signal"],
	["error", "error"],
	["escalation", "escalation"],
	["at", "timer"],
	["every", "timer"],
])

/**
 * A timer cycle from `every=`: an ISO 8601 repeating interval (`R/PT1H`, `R3/PT10M`)
 * as written, or a duration (`PT1H`, `1h`, `2 days`) repeated forever.
 */
export function cycle(text: string): string | undefined {
	if (/^R\d*\/P\S+$/i.test(text)) return text.toUpperCase()
	const each = duration(text)
	return each === undefined ? undefined : `R/${each}`
}

export function duration(text: string): string | undefined {
	// `p1d` is P1D: models write ISO durations in lower case too
	const iso = /\bP(?:\d+[YMWD])*(?:T(?:\d+[HMS])+)?\b/i.exec(text)?.[0]?.toUpperCase()
	if (iso && iso !== "P" && iso !== "PT") return iso
	// The lookbehind keeps the search from starting again at every digit of a long number.
	const m =
		/(?<!\d)(\d+)\s*(s|sec|secs|seconds?|m|min|mins|minutes?|h|hrs?|hours?|d|days?|w|weeks?)\b/i.exec(
			text,
		)
	if (!m?.[1] || !m[2]) return undefined
	const unit = UNITS[m[2][0]?.toLowerCase() ?? ""]
	if (unit === undefined) return undefined
	return unit === "D" || unit === "W" ? `P${m[1]}${unit}` : `PT${m[1]}${unit}`
}

export function edgeLabel(
	label: string | undefined,
): Pick<CompactFlow, "name" | "condition" | "isDefault"> {
	if (label === undefined) return {}
	const colon = label.indexOf(":")
	const name = (colon < 0 ? label : label.slice(0, colon)).trim()
	const rest = colon < 0 ? "" : label.slice(colon + 1).trim()
	const out: Pick<CompactFlow, "name" | "condition" | "isDefault"> = {}
	if (name.toLowerCase() === "default" && rest === "") return { isDefault: true }
	if (name) out.name = name
	if (rest.toLowerCase() === "default") out.isDefault = true
	else if (rest) out.condition = rest.startsWith("=") ? rest : `= ${rest}`
	return out
}

/** Branch labels that read as "otherwise" — the branch a gateway should default to. */
const OTHERWISE =
	/^(no|not|else|otherwise|default|false|reject(ed)?|fail(ed|ure)?|invalid|denied|declined)\b/i

/** `"A", "B" and "C"` */
function listOf(items: string[]): string {
	return items.length < 2
		? (items[0] ?? "")
		: `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`
}

/** `Status approved?` → `statusApproved`: a FEEL variable name for the question a gateway asks. */
function variableFrom(text: string): string {
	const words = text
		.replace(/([a-z0-9])([A-Z])/g, "$1 $2")
		.split(/[^A-Za-z0-9]+/)
		.filter(Boolean)
		.map((word, k) => {
			const lower = word.toLowerCase()
			return k === 0 ? lower : lower.charAt(0).toUpperCase() + lower.slice(1)
		})
	const name = words.join("")
	return /^[A-Za-z_]/.test(name) ? name : `_${name}`
}

/**
 * Turns what the reader holds into a diagram `expand` accepts.
 *
 * `final` is false while the text is still arriving: an edge to a node not yet
 * declared is only waiting, so it is left out without a problem, and nothing is
 * added at the ends of paths that are still being written. Once final, the
 * result also keeps the modelling rules `lintDiagram` checks — see
 * {@link parseProcessText}.
 */
function assemble(reader: Reader, final: boolean): ProcessTextResult {
	const problems = [...reader.problems]
	const fixes: string[] = [...reader.fixes]
	// Asked once the names are final, so a question uses the names the diagram shows.
	const asks: { line: number; ask: () => ProcessTextQuestion }[] = []
	const nodes = new Map<string, Node>()
	for (const [id, node] of reader.nodes) {
		nodes.set(id, { ...node, element: { ...node.element } })
	}
	// Copies: a stream assembles every frame from the same reader, which must stay as read
	const edgesRead = reader.edges.map((edge) => ({ ...edge }))
	const taken = new Set(nodes.keys())
	const typeOf = (id: string) => nodes.get(id)?.element.type
	const nameOf = (id: string) => nodes.get(id)?.element.name ?? nameFromId(id)
	const add = (id: string, type: BpmnElementType, line: number, name?: string) => {
		const element: CompactElement = name === undefined ? { id, type } : { id, type, name }
		nodes.set(id, { element, line, spec: "" })
	}

	// An id used in a flow but never declared (`review > pay`) would take every
	// flow on it down with it. Once the text is complete, it becomes a task named
	// from its id instead — while streaming it may yet be declared. An id only an
	// `on=` names is not added: nothing would lead to it.
	if (final) {
		for (const edge of edgesRead) {
			for (const id of [edge.from, edge.to]) {
				if (nodes.has(id)) continue
				const type = typeFromId(id)
				add(id, type, edge.line, GATEWAYS.has(type) ? undefined : nameFromId(id))
				taken.add(id)
				problems.push({ line: edge.line, message: `"${id}" is never declared; added as a ${type}` })
			}
		}
	}

	// `inside=<adhoc>`: a task that lives in an ad-hoc sub-process and takes no part in the flow, so
	// it is taken out of the flow rules below. One that cannot live there stays where it is written.
	const childNodes: Node[] = []
	const adHocs = [...nodes.values()].filter((n) => n.element.type === "adHocSubProcess")
	for (const [id, node] of [...nodes]) {
		let parentId = node.inside
		if (parentId === undefined) continue
		let parent = nodes.get(parentId)
		const type = node.element.type
		if (parent === undefined && !final) {
			nodes.delete(id) // container still to come
			continue
		}
		// `inside=agnet`: with one ad-hoc sub-process in the diagram there is no doubt which was meant
		const sole = adHocs.length === 1 ? adHocs[0] : undefined
		if (parent === undefined && sole !== undefined && !sole.inside) {
			const written = parentId
			const name = node.element.name ?? nameFromId(id)
			node.inside = parentId = sole.element.id
			parent = sole
			fixes.push(
				`read inside=${written} on "${id}" as inside="${parentId}", the only ad-hoc sub-process`,
			)
			asks.push({
				line: node.line,
				ask: () => ({
					elementId: id,
					text: `inside=${written} on "${name}" names no ad-hoc sub-process, so it was put in "${nameOf(parentId ?? "")}", the only one. Is that where it belongs?`,
					options: [],
					draft: `Move "${name}" to `,
				}),
			})
		}
		const why =
			parent === undefined
				? `"${parentId}" is never declared`
				: parent.element.type !== "adHocSubProcess"
					? `"${parentId}" is not an ad-hoc sub-process`
					: parent.inside !== undefined
						? `"${parentId}" is itself inside another sub-process`
						: EVENTS.has(type) || GATEWAYS.has(type) || type === "adHocSubProcess"
							? `only a task can be inside an ad-hoc sub-process, not ${type}`
							: undefined
		if (why !== undefined) {
			// A node nothing leads to is dropped later as unconnected; say so rather than "stays"
			const drawn = edgesRead.some((edge) => edge.from === id || edge.to === id)
			problems.push({
				line: node.line,
				message: `inside=${parentId} on "${id}": ${why}; "${id}" ${drawn ? "stays at the top level" : "has no flows, so it is left out"}`,
			})
			node.inside = undefined
			continue
		}
		nodes.delete(id)
		childNodes.push(node)
	}
	const insideIds = new Set(childNodes.map((node) => node.element.id))
	// Flows would make the task run in the main path, which an ad-hoc tool does not
	const flowing: Edge[] = []
	const outside: Edge[] = []
	for (const edge of edgesRead) {
		if (insideIds.has(edge.from) || insideIds.has(edge.to)) flowing.push(edge)
		else outside.push(edge)
	}
	if (final) {
		for (const edge of flowing) {
			const child = insideIds.has(edge.from) ? edge.from : edge.to
			const parent = reader.nodes.get(child)?.inside
			problems.push({
				line: edge.line,
				message: `"${child}" is inside "${parent}", where a task has no flows; flow ${edge.from} > ${edge.to} left out`,
			})
		}
	}

	// Boundary events: a host that is an activity, in this process.
	for (const [id, node] of nodes) {
		if (node.element.type !== "boundaryEvent") continue
		// `send > wait[boundary:timer …]` without on=: the one task drawn into it is its host
		const drawn = node.on === undefined ? edgesRead.filter((edge) => edge.to === id) : []
		const from = drawn.length === 1 ? nodes.get(drawn[0]?.from ?? "") : undefined
		if (from && drawn[0] && !EVENTS.has(from.element.type) && !GATEWAYS.has(from.element.type)) {
			node.on = from.element.id
			edgesRead.splice(edgesRead.indexOf(drawn[0]), 1)
			fixes.push(`put boundary "${id}" on "${from.element.id}", the task drawn into it`)
		}
		const host = node.on === undefined ? undefined : nodes.get(node.on)
		const hostType = host?.element.type
		if (hostType !== undefined && !EVENTS.has(hostType) && !GATEWAYS.has(hostType)) {
			node.element.attachedTo = node.on
			continue
		}
		if (!final && node.on !== undefined && host === undefined) {
			nodes.delete(id) // host still to come
			continue
		}
		problems.push({
			line: node.line,
			message:
				node.on === undefined
					? `boundary "${id}" has no on=<task id>; left out`
					: host === undefined
						? `boundary "${id}" is on "${node.on}", which is never declared; left out`
						: `boundary "${id}" is on "${node.on}", which is not a task; left out`,
		})
		nodes.delete(id)
	}

	// A branch drawn into a boundary event (`check >(No) failed[boundary:error … |
	// on=pay] > notify`) means the path that boundary leads to. Nothing can flow
	// into a boundary, so the branch goes to its handler instead of being lost.
	const leaving = new Map<string, Edge[]>()
	for (const edge of edgesRead) {
		const list = leaving.get(edge.from)
		if (list) list.push(edge)
		else leaving.set(edge.from, [edge])
	}
	let led = 0
	const written = outside.flatMap((edge) => {
		const target = reader.nodes.get(edge.to)
		if (target?.element.type !== "boundaryEvent") return [edge]
		// `poll > late[… | on=poll]`: the arrow from its own task only says where it sits
		if (target.on === edge.from) return []
		const next = leaving.get(edge.to) ?? []
		if (next.length === 0) return [edge]
		if (led + next.length > MAX_LED_FLOWS) {
			if (final) {
				problems.push({
					line: edge.line,
					message: `more than ${MAX_LED_FLOWS} flows are led past boundary events; flow ${edge.from} > ${edge.to} left out`,
				})
			}
			return []
		}
		led += next.length
		if (final) {
			fixes.push(
				`led ${edge.from} > ${edge.to} to what the boundary leads to, since nothing flows into a boundary event`,
			)
		}
		return next.map((out) => ({ ...edge, to: out.to }))
	})

	// Edges: both ends declared, pointing a way BPMN allows, once.
	const seen = new Set<string>()
	const edges = new FlowEdges<Edge>()
	for (const edge of written) {
		const from = typeOf(edge.from)
		const to = typeOf(edge.to)
		if (from === undefined || to === undefined) {
			if (final) {
				const missing = from === undefined ? edge.from : edge.to
				const why = reader.nodes.has(missing) ? "was left out" : "is never declared"
				problems.push({
					line: edge.line,
					message: `"${missing}" ${why}; flow ${edge.from} > ${edge.to} left out`,
				})
			}
			continue
		}
		const wrong =
			from === "endEvent"
				? "an end event has no outgoing flow"
				: to === "startEvent"
					? "a start event has no incoming flow"
					: to === "boundaryEvent"
						? "a boundary event has no incoming flow"
						: edge.from === edge.to
							? "a flow cannot lead back to where it starts"
							: undefined
		if (wrong) {
			problems.push({
				line: edge.line,
				message: `${wrong}; flow ${edge.from} > ${edge.to} left out`,
			})
			continue
		}
		const key = `${edge.from}>${edge.to}`
		if (seen.has(key)) continue
		seen.add(key)
		edges.add({ ...edge })
	}

	// Defaults: only on a conditional gateway, at most one each.
	const defaulted = new Set<string>()
	for (const edge of edges) {
		if (!edge.isDefault) continue
		const from = typeOf(edge.from)
		if (from === undefined || !CONDITIONAL.has(from) || defaulted.has(edge.from)) {
			problems.push({
				line: edge.line,
				message: defaulted.has(edge.from)
					? `"${edge.from}" already has a default branch; this one is not the default`
					: `only an xor or or gateway has a default branch; ${edge.from} > ${edge.to} is not`,
			})
			edge.isDefault = undefined
			continue
		}
		defaulted.add(edge.from)
	}

	const outOf = (id: string) => edges.outOf(id)
	const into = (id: string) => edges.into(id)

	if (final) {
		// A boundary leads to the handling of what it catches, and to nothing else:
		// the work that goes on when nothing goes wrong follows the task. A model
		// often writes that work through the boundary instead (`read >
		// err[boundary:error … | on=read] > handle`, then `err > count > post`),
		// which would run it only when the task fails. The ways out named for
		// handling it stay (the first, when none is), and the rest move to the task. A bare end the task led to goes: it only stood in for
		// the work that now follows.
		for (const node of [...nodes.values()]) {
			const { id, type, attachedTo } = node.element
			if (type !== "boundaryEvent" || attachedTo === undefined) continue
			const out = outOf(id)
			if (out.length < 2) continue
			const handling = out.filter((edge) => handles(nodes.get(edge.to)?.element))
			const rest =
				handling.length > 0 ? out.filter((edge) => !handling.includes(edge)) : out.slice(1)
			if (rest.length === 0) continue
			for (const edge of outOf(attachedTo)) {
				const end = nodes.get(edge.to)?.element
				if (end?.type !== "endEvent" || end.eventType !== undefined) continue
				if (into(end.id).length > 1) continue
				nodes.delete(end.id)
				edges.delete(edge)
				fixes.push(
					`removed end event "${end.id}" after "${attachedTo}", whose work followed its boundary`,
				)
			}
			for (const edge of rest) edges.setSource(edge, attachedTo)
			fixes.push(
				`moved ${rest.map((edge) => `${id} > ${edge.to}`).join(", ")} onto "${attachedTo}": a boundary leads only to its handling`,
			)
		}

		// One blank start: a process that starts twice with no trigger to tell the
		// two apart is two processes. The later one goes, and what it led to is
		// placed as any path nothing leads to is, below.
		const blank = [...nodes.values()]
			.filter((node) => node.element.type === "startEvent" && node.element.eventType === undefined)
			.sort((a, b) => a.line - b.line)
		for (const extra of blank.slice(1)) {
			const id = extra.element.id
			nodes.delete(id)
			for (const edge of outOf(id)) edges.delete(edge)
			problems.push({
				line: extra.line,
				message: `"${id}" is a second blank start event; left out`,
			})
		}

		// Start: one where none was written, and a start the model left unconnected
		// leads to the first path that has no way in.
		const roots = [...nodes.values()].filter(
			(node) =>
				node.element.type !== "startEvent" &&
				node.element.type !== "boundaryEvent" &&
				node.element.type !== "endEvent" &&
				into(node.element.id).length === 0,
		)
		const first = roots[0]?.element.id
		const starts = [...nodes.values()].filter((node) => node.element.type === "startEvent")
		if (starts.length === 0) {
			const start = uniqueId("start", taken)
			add(start, "startEvent", 0, "Process started")
			if (first) edges.addFirst({ from: start, to: first, line: 0 })
			fixes.push(`added start event "${start}"${first ? ` before "${first}"` : ""}`)
		} else {
			const idle = starts.find((node) => outOf(node.element.id).length === 0)
			if (idle && first) {
				edges.add({ from: idle.element.id, to: first, line: idle.line })
				fixes.push(`connected start event "${idle.element.id}" to "${first}"`)
			}
		}

		// Reachability: every node lies on a path from a start event.
		const attached = new Map<string, string[]>()
		for (const { element } of nodes.values()) {
			if (element.attachedTo === undefined) continue
			const hosted = attached.get(element.attachedTo)
			if (hosted) hosted.push(element.id)
			else attached.set(element.attachedTo, [element.id])
		}
		const reached = new Set<string>()
		// Reached nodes a path stops at short of an end event
		const open = new Set<string>()
		const reachFrom = (ids: string[]) => {
			for (let id = ids.pop(); id !== undefined; id = ids.pop()) {
				if (reached.has(id)) continue
				reached.add(id)
				const out = outOf(id)
				if (out.length === 0 && nodes.has(id) && typeOf(id) !== "endEvent") open.add(id)
				for (const edge of out) ids.push(edge.to)
				for (const hosted of attached.get(id) ?? []) ids.push(hosted)
			}
		}
		reachFrom(
			[...nodes.values()]
				.filter((node) => node.element.type === "startEvent")
				.map((node) => node.element.id),
		)
		// A task or gateway nothing leads to, written after a path that stops short,
		// is most often that path's next step with the arrow left out
		// (`… > label` then `gw[xor Done?] > dispatch`): it continues the latest
		// such path written before it. Events are not guessed at — a loose timer
		// or message could belong anywhere.
		const order = new Map([...nodes.keys()].map((id, index) => [id, index]))
		for (const node of [...nodes.values()].sort((a, b) => a.line - b.line)) {
			const { id, type } = node.element
			if (reached.has(id) || EVENTS.has(type) || into(id).length > 0) continue
			let from: string | undefined
			let fromLine = 0
			for (const other of open) {
				const line = nodes.get(other)?.line ?? 0
				if (line > node.line) continue
				const later =
					line > fromLine ||
					(line === fromLine && (order.get(other) ?? 0) > (order.get(from ?? "") ?? 0))
				if (from !== undefined && !later) continue
				from = other
				fromLine = line
			}
			if (from === undefined) continue
			edges.add({ from, to: id, line: node.line })
			fixes.push(`connected "${from}" to "${id}", which nothing led to`)
			open.delete(from)
			reachFrom([id])
		}
		// What is still unreached is a fragment the model never connected, and
		// drawing it loose is worse than leaving it out.
		for (const [id, node] of nodes) {
			if (reached.has(id)) continue
			problems.push({
				line: node.line,
				message: `"${id}" is not connected to a start event; left out`,
			})
			nodes.delete(id)
			const { type, name = nameFromId(id) } = node.element
			if (EVENTS.has(type) || GATEWAYS.has(type)) continue
			asks.push({
				line: node.line,
				ask: () => ({
					elementId: id,
					text: `"${name}" was left out: nothing leads to it. Where does it belong?`,
					options: [],
					draft: `Put "${name}" after `,
				}),
			})
		}
		for (const edge of edges) {
			if (!reached.has(edge.from) || !reached.has(edge.to)) edges.delete(edge)
		}

		// Ends: every path that stops elsewhere, including a boundary with nowhere to go.
		const addEnds = () => {
			for (const node of [...nodes.values()]) {
				const { id, type } = node.element
				if (type === "endEvent" || outOf(id).length > 0) continue
				const end = uniqueId(`${id}_end`, taken)
				const name = EVENTS.has(type) ? node.element.name : undefined
				add(end, "endEvent", node.line, name ?? "Process completed")
				edges.add({ from: id, to: end, line: node.line })
				fixes.push(`added end event "${end}" after "${id}"`)
			}
		}
		addEnds()

		// Exits: a loop with no way out never ends. Its last decision gets a branch
		// to an end event; the condition rules below give it a condition. A loop
		// with no decision in it (`and > it[task IT] > and`, parallel branches
		// drawn back into their own split) is not a loop anyone meant: its flows
		// back go, and each path then ends.
		const ends = new Set<string>()
		for (;;) {
			const queue = [...nodes.values()]
				.filter((node) => node.element.type === "endEvent" && !ends.has(node.element.id))
				.map((node) => node.element.id)
			for (let id = queue.pop(); id !== undefined; id = queue.pop()) {
				if (ends.has(id)) continue
				ends.add(id)
				for (const edge of into(id)) queue.push(edge.from)
			}
			const stuck = [...nodes.values()].filter(
				(node) => !ends.has(node.element.id) && node.element.type !== "boundaryEvent",
			)
			let decision: Node | undefined
			for (const node of stuck) {
				if (!CONDITIONAL.has(node.element.type)) continue
				if (decision === undefined || node.line > decision.line) decision = node
			}
			if (decision === undefined) {
				if (stuck.length === 0) break
				const inStuck = new Set(stuck.map((node) => node.element.id))
				const backs = new Set<Edge>()
				const done = new Set<string>()
				const onPath = new Set<string>()
				const visit = (id: string) => {
					onPath.add(id)
					for (const edge of outOf(id)) {
						if (onPath.has(edge.to)) {
							if (inStuck.has(edge.to)) backs.add(edge)
						} else if (!done.has(edge.to)) visit(edge.to)
					}
					onPath.delete(id)
					done.add(id)
				}
				for (const node of nodes.values()) {
					if (node.element.type === "startEvent") visit(node.element.id)
				}
				for (const edge of backs) {
					problems.push({
						line: edge.line,
						message: `flow ${edge.from} > ${edge.to} loops with no way out; left out`,
					})
				}
				for (const edge of backs) edges.delete(edge)
				addEnds()
				if (backs.size > 0) continue
				for (const node of stuck) {
					problems.push({
						line: node.line,
						message: `"${node.element.id}" is in a loop with no way out`,
					})
				}
				break
			}
			const id = decision.element.id
			const end = uniqueId(`${id}_end`, taken)
			add(end, "endEvent", decision.line, "Process completed")
			edges.add({ from: id, to: end, line: decision.line, name: "Otherwise" })
			fixes.push(`added an exit from the loop at "${id}" to end event "${end}"`)
			asks.push({
				line: decision.line,
				ask: () => {
					const name = nameOf(id)
					return {
						elementId: id,
						text: `The loop at "${name}" had no way out, so one was added. When does it end?`,
						options: [],
						draft: `Leave the loop at "${name}" when `,
					}
				},
			})
		}

		// `fork[and] > pick > pack > label > joined[and]`: steps between an and split and an
		// and join with nothing beside them are the parallel branches, drawn in a row
		for (const [id, node] of nodes) {
			if (node.element.type !== "parallelGateway") continue
			if (into(id).length !== 1 || outOf(id).length !== 1) continue
			const chain: string[] = []
			let at = outOf(id)[0]?.to
			while (at !== undefined) {
				const next = nodes.get(at)?.element
				if (!next || GATEWAYS.has(next.type) || EVENTS.has(next.type)) break
				if (into(at).length !== 1 || outOf(at).length !== 1) break
				chain.push(at)
				at = outOf(at)[0]?.to
			}
			const join = at === undefined ? undefined : nodes.get(at)
			if (
				chain.length < 2 ||
				!join ||
				at === undefined ||
				join.element.type !== "parallelGateway" ||
				into(at).length !== 1
			) {
				continue
			}
			const end = at
			for (const from of [id, ...chain]) for (const edge of outOf(from)) edges.delete(edge)
			for (const step of chain) {
				edges.add({ from: id, to: step, line: node.line })
				edges.add({ from: step, to: end, line: node.line })
			}
			fixes.push(
				`ran ${chain.map((c) => `"${c}"`).join(", ")} in parallel between "${id}" and "${end}", as their and nodes say`,
			)
		}

		// Pass-through gateways: one way in and one way out decides nothing. Most
		// often a question the model asked and then answered only one way.
		const dedupe = () => {
			const once = new Set<string>()
			for (const edge of edges) {
				const key = `${edge.from}>${edge.to}`
				if (once.has(key)) edges.delete(edge)
				once.add(key)
			}
		}
		for (let removed = true; removed; ) {
			removed = false
			// Removing one gateway can leave two flows between the same nodes: one is enough
			dedupe()
			for (const [id, node] of nodes) {
				if (!GATEWAYS.has(node.element.type)) continue
				const [inEdge, ...moreIn] = into(id)
				const [outEdge, ...moreOut] = outOf(id)
				if (!inEdge || !outEdge || moreIn.length > 0 || moreOut.length > 0) continue
				if (inEdge.from === outEdge.to) continue
				// `pack[and Pack into box]`: a step written with a gateway's kind is that step
				if (
					node.element.name &&
					(node.element.type === "parallelGateway" || node.element.type === "inclusiveGateway")
				) {
					node.element.type = "task"
					problems.push({
						line: node.line,
						message: `"${id}" is a gateway with one way in and out, named like a step; made it a task`,
					})
					continue
				}
				const target = typeOf(outEdge.to)
				if (
					node.element.type === "eventBasedGateway" &&
					target !== "intermediateCatchEvent" &&
					target !== "receiveTask"
				) {
					// Waiting for one event is a catch event, not a race between events.
					node.element.type = "intermediateCatchEvent"
					node.element.eventType = "message"
					problems.push({
						line: node.line,
						message: `"${id}" waits for only one event; made it a message catch event`,
					})
					continue
				}
				edges.setTarget(inEdge, outEdge.to)
				edges.delete(outEdge)
				nodes.delete(id)
				problems.push({ line: node.line, message: `"${id}" has only one branch; gateway removed` })
				if (CONDITIONAL.has(node.element.type)) {
					// Most often a question the model asked and answered only one way.
					const name = node.element.name ?? `${nameFromId(id)}?`
					asks.push({
						line: node.line,
						ask: () => ({
							elementId: id,
							text: `"${name}" had only one way to go, so it was removed. What happens otherwise?`,
							options: [],
							draft: `At "${name}", otherwise `,
						}),
					})
				}
				removed = true
			}
		}
		dedupe()

		// Implicit splits: a task or event with several ways out forks the token
		// without saying so. Labelled branches are a decision. Unlabelled ones that
		// all wait, at least one on a catch event (`poll > timeout[catch:timer 5m]`,
		// `poll > get[receive Report]`), are a race: whichever happens first. Other
		// unlabelled ones run in parallel, which is what the flows mean in BPMN.
		for (const node of [...nodes.values()]) {
			const { id, type } = node.element
			const out = outOf(id)
			if (GATEWAYS.has(type) || out.length < 2) continue
			// A DMN decision's outcomes are alternatives, labelled or not
			const decides =
				type === "businessRuleTask" ||
				out.some((edge) => edge.condition !== undefined || edge.name !== undefined)
			const targets = out.map((edge) => nodes.get(edge.to)?.element)
			const races =
				!decides &&
				targets.every((t) => t?.type === "intermediateCatchEvent" || t?.type === "receiveTask") &&
				targets.some((t) => t?.type === "intermediateCatchEvent")
			const split = uniqueId(`${id}_split`, taken)
			const gatewayType = decides
				? "exclusiveGateway"
				: races
					? "eventBasedGateway"
					: "parallelGateway"
			const name = decides ? `${node.element.name ?? nameFromId(id)} outcome?` : undefined
			add(split, gatewayType, node.line, name)
			for (const edge of out) edges.setSource(edge, split)
			edges.add({ from: id, to: split, line: node.line })
			if (races) {
				// Camunda 8 waits on catch events only after an event-based gateway.
				for (const target of targets) {
					if (!target) continue
					if (target.type === "receiveTask") target.type = "intermediateCatchEvent"
					target.eventType ??= "message"
				}
			}
			const kind = decides ? "xor" : races ? "event" : "and"
			fixes.push(`split the flows out of "${id}" with ${kind} gateway "${split}"`)
			if (kind === "and") {
				// Read now: a join below may take a branch's place as its target.
				const targetIds = out.map((edge) => edge.to)
				asks.push({
					line: node.line,
					ask: () => {
						const name = nameOf(id)
						const branches = listOf(targetIds.map((to) => `"${nameOf(to)}"`))
						return {
							elementId: split,
							text: `After "${name}", ${branches} run at the same time. Is that right?`,
							options: [
								{
									label: "Only one of them",
									change: `After "${name}", only one of ${branches} happens: decide which with an xor gateway.`,
								},
								{
									label: "One after the other",
									change: `After "${name}", do ${branches} one after the other, not at the same time.`,
								},
							],
							draft: `After "${name}", `,
						}
					},
				})
			}
		}
	}

	// Joins: branches that meet at anything but a join gateway meet at a join
	// gateway first. Camunda style keeps one incoming flow per task and one role
	// per gateway, and it is the piece of structure a model most often leaves out.
	// The join matches the split the branches came from: an xor join after a
	// parallel split would run what follows once per branch.
	const splitOf = (edge: Edge): string | undefined => {
		const visited = new Set<string>()
		for (let id = edge.from; !visited.has(id); ) {
			visited.add(id)
			if (GATEWAYS.has(typeOf(id) ?? "task") && outOf(id).length > 1) return id
			const [only, ...more] = into(id)
			if (!only || more.length > 0) return undefined
			id = only.from
		}
		return undefined
	}
	for (const [target, node] of [...nodes]) {
		const incoming = into(target)
		const type = node.element.type
		if (incoming.length < 2 || (GATEWAYS.has(type) && outOf(target).length < 2)) continue
		const splits = new Set(incoming.map(splitOf))
		const [split] = splits
		const splitType = splits.size === 1 && split !== undefined ? typeOf(split) : undefined
		const joinType =
			splitType === "parallelGateway" || splitType === "inclusiveGateway"
				? splitType
				: "exclusiveGateway"
		const join = uniqueId(`${target}_join`, taken)
		add(join, joinType, node.line)
		for (const edge of incoming) edges.setTarget(edge, join)
		edges.add({ from: join, to: target, line: node.line })
		const kind =
			joinType === "parallelGateway" ? "and" : joinType === "inclusiveGateway" ? "or" : "xor"
		fixes.push(`joined ${incoming.length} flows into "${target}" with ${kind} gateway "${join}"`)
	}

	if (final) {
		// Conditions: every branch of a decision has a FEEL condition, or is its one
		// default; every other flow carries neither, nor a label that implies one.
		for (const [id, node] of nodes) {
			const out = outOf(id)
			if (!CONDITIONAL.has(node.element.type) || out.length < 2) {
				for (const edge of out) {
					if (edge.condition !== undefined) {
						fixes.push(`dropped the condition on ${id} > ${edge.to}, which is not a decision`)
					}
					edge.condition = undefined
					edge.isDefault = undefined
					edge.name = undefined
				}
				continue
			}
			if (!out.some((edge) => edge.isDefault)) {
				const plain = out.filter((edge) => edge.condition === undefined)
				const pool = plain.length > 0 ? plain : out
				const otherwise = pool.find((edge) => OTHERWISE.test(edge.name ?? ""))
				const chosen = otherwise ?? pool[pool.length - 1]
				if (chosen && otherwise === undefined) {
					// Read now: the loop below gives every other branch a label.
					const labels = new Map(out.map((edge) => [edge, edge.name?.split(":")[0]?.trim()]))
					asks.push({
						line: node.line,
						ask: () => {
							const name = nameOf(id)
							const label = (edge: Edge) => labels.get(edge) || nameOf(edge.to)
							return {
								elementId: id,
								text: `When no condition at "${name}" holds, it takes "${label(chosen)}". Is that the right fallback?`,
								options: out
									.filter((edge) => edge !== chosen)
									.map((edge) => ({
										label: label(edge),
										change: `At "${name}", make "${label(edge)}" the default branch.`,
									})),
								draft: `At "${name}", when nothing else holds, `,
							}
						},
					})
				}
				if (chosen) {
					chosen.isDefault = true
					if (chosen.condition !== undefined) {
						chosen.condition = undefined
						fixes.push(
							`made ${id} > ${chosen.to} the default branch of "${id}" instead of its condition`,
						)
					} else {
						fixes.push(`made ${id} > ${chosen.to} the default branch of "${id}"`)
					}
				}
			}
			const variable = variableFrom(node.element.name ?? id)
			let madeUp = false
			for (const edge of out) {
				if (edge.isDefault) {
					edge.condition = undefined
					continue
				}
				if (edge.condition === undefined) {
					// A branch the model described in prose, or not at all: a condition on
					// a variable named for the question keeps the gateway deployable and
					// says plainly which variable decides it.
					const label = (edge.name ?? nodes.get(edge.to)?.element.name ?? edge.to)
						.split(":")[0]
						?.trim()
						.replace(/"/g, "")
					edge.condition = /^(yes|true)\b/i.test(label ?? "")
						? `= ${variable} = true`
						: /^(no|false)\b/i.test(label ?? "")
							? `= ${variable} = false`
							: `= ${variable} = "${label}"`
					fixes.push(`gave ${id} > ${edge.to} the condition "${edge.condition}"`)
					madeUp = true
				}
				edge.name ??= edge.condition.replace(/^=\s*/, "")
			}
			if (madeUp) {
				asks.push({
					line: node.line,
					ask: () => {
						const name = nameOf(id)
						return {
							elementId: id,
							text: `"${name}" decides on "${variable}", a variable the diagram made up. What data decides it?`,
							options: [],
							draft: `At "${name}", decide on `,
						}
					},
				})
			}
		}

		// Names: every event, task and decision says what it is.
		let named = 0
		for (const [id, node] of nodes) {
			const { element } = node
			if (element.name?.trim()) continue
			if (element.type === "parallelGateway" || element.type === "eventBasedGateway") continue
			if (GATEWAYS.has(element.type) && outOf(id).length < 2) continue
			element.name = GATEWAYS.has(element.type) ? `${nameFromId(id)}?` : nameFromId(id)
			named++
		}
		for (const { element } of childNodes) {
			if (element.name?.trim()) continue
			element.name = nameFromId(element.id)
			named++
		}
		if (named > 0) fixes.push(`named ${named} unnamed element(s) from their ids`)

		for (const id of reader.guessedMessage) {
			const node = nodes.get(id)
			if (node?.element.eventType !== "message") continue
			asks.push({
				line: node.line,
				ask: () => {
					const name = nameOf(id)
					return {
						elementId: id,
						text: `"${name}" was written without a trigger, so it waits for a message. Is it something else?`,
						options: [
							{ label: "A timer", change: `"${name}" waits for a timer, not a message.` },
							{ label: "A signal", change: `"${name}" waits for a signal, not a message.` },
							{
								label: "Nothing",
								change: `"${name}" waits for nothing: make it a plain event, or the end.`,
							},
						],
						draft: `"${name}" waits for `,
					}
				},
			})
		}
	}

	for (const node of [...nodes.values(), ...childNodes]) {
		const el = node.element
		if (JOB_TASKS.has(el.type) && el.jobType === undefined) {
			el.jobType = el.id
		}
		// What an element sends, throws, waits for or calls needs a name to deploy; the id
		// stands in, as it does for a job type. A correlation key has no such stand-in.
		const throws = el.type === "intermediateThrowEvent" || el.type === "endEvent"
		if (el.type === "callActivity") el.calledProcess ??= el.id
		if (el.eventType === "message" || el.type === "receiveTask") el.messageName ??= el.id
		if (el.eventType === "message" && throws) el.jobType ??= el.id
		if (el.eventType === "signal") el.signalName ??= el.id
		// A caught error or escalation without a code catches every one
		if (el.eventType === "error" && throws) el.errorCode ??= el.id
		if (el.eventType === "escalation" && throws) el.escalationCode ??= el.id
		// A DMN task needs a decision to deploy. Its name reads better as the DMN's id than an
		// element id does, and the DMN file is written to match it.
		if (
			node.element.type === "businessRuleTask" &&
			node.element.jobType === undefined &&
			node.element.decisionId === undefined
		) {
			const decision = decisionIdFrom(node.element.name ?? "") ?? node.element.id
			node.element.decisionId = decision
			fixes.push(`"${node.element.id}" calls decision "${decision}"; set decision= to call another`)
		}
	}

	// Before the process and flow ids are chosen, so those step around lane and pool ids.
	const lanes = readLanes(reader, nodes, childNodes, taken, final, problems)
	if (lanes.length > 0) fillLanes(lanes, nodes, edges, fixes)
	const pools = readPools(reader, nodes, lanes, taken, problems)
	const messageFlows = readMessages(reader, nodes, pools, taken, final, problems)

	const processBase = reader.title ? slugify(reader.title) : "Process_1"
	const processId = uniqueId(
		/^[A-Za-z_]/.test(processBase) ? processBase : `Process_${processBase}`,
		taken,
	)
	let flowNumber = 0
	const flows: CompactFlow[] = [...edges].map(({ line: _line, ...edge }) => {
		let id: string
		do id = `Flow_${++flowNumber}`
		while (taken.has(id))
		taken.add(id)
		const flow: CompactFlow = { id, ...edge }
		for (const key of ["name", "condition", "isDefault"] as const) {
			if (flow[key] === undefined) delete flow[key]
		}
		return flow
	})

	for (const child of childNodes) {
		const parent = nodes.get(child.inside ?? "")
		if (parent === undefined) {
			// Its container was left out above; a child alone would be drawn loose
			if (final) {
				problems.push({
					line: child.line,
					message: `"${child.element.id}" is inside "${child.inside}", which was left out; left out`,
				})
			}
			continue
		}
		const content = parent.element.children ?? { elements: [], flows: [] }
		content.elements.push(child.element)
		parent.element.children = content
	}

	const notes: CompactNote[] = []
	for (const note of reader.notes) {
		const present =
			nodes.has(note.elementId) ||
			childNodes.some(
				(child) => child.element.id === note.elementId && nodes.has(child.inside ?? ""),
			)
		if (present && note.text !== "") notes.push({ elementId: note.elementId, text: note.text })
		else if (final) {
			problems.push({
				line: note.line,
				message:
					note.text === ""
						? `note ${note.written}: has no text; ignored`
						: `note ${note.written}: names no node of the diagram; ignored`,
			})
		}
	}

	// Documentation goes on the element itself, a tool inside an ad-hoc sub-process included
	const everyElement = new Map<string, CompactElement>()
	for (const node of nodes.values()) everyElement.set(node.element.id, node.element)
	for (const child of childNodes) {
		if (nodes.has(child.inside ?? "")) everyElement.set(child.element.id, child.element)
	}
	for (const doc of reader.docs) {
		const element = everyElement.get(doc.elementId)
		if (element !== undefined && doc.text !== "") element.documentation = doc.text
		else if (final) {
			problems.push({
				line: doc.line,
				message:
					doc.text === ""
						? `doc ${doc.written}: has no text; ignored`
						: `doc ${doc.written}: names no node of the diagram; ignored`,
			})
		}
	}

	// A `with` line configures a node of the diagram; one whose node was left out, or
	// never written, has nothing to configure.
	const connectors: ConnectorRef[] = []
	for (const ref of reader.connectors) {
		// A tool inside an ad-hoc sub-process is a node too, though it is not in `nodes`
		const tool = childNodes.some(
			(child) => child.element.id === ref.elementId && nodes.has(child.inside ?? ""),
		)
		if (nodes.has(ref.elementId) || tool) connectors.push(ref)
		else if (final) {
			problems.push({
				line: ref.line,
				message: `"with ${ref.id}:" names no node of the diagram; ignored`,
			})
		}
	}

	return {
		diagram: {
			id: "Definitions_1",
			...(reader.platformVersion ? { executionPlatformVersion: reader.platformVersion } : {}),
			processes: [
				{
					id: processId,
					...(reader.title ? { name: reader.title } : {}),
					elements: [...nodes.values()].map((node) => node.element),
					flows,
					...(notes.length > 0 ? { notes } : {}),
					...(lanes.length > 0 ? { lanes } : {}),
				},
			],
			...(pools.size > 0 ? { participants: [...pools.values()] } : {}),
			...(messageFlows.length > 0 ? { messageFlows } : {}),
		},
		problems: problems.sort((a, b) => a.line - b.line),
		fixes,
		questions: asks.sort((a, b) => a.line - b.line).map(({ ask }) => ask()),
		connectors,
	}
}

/**
 * The `lane` lines as compact lanes, in the order first written. A lane written
 * twice gathers both lines' members; a node listed in two lanes stays in the
 * later one. Members that are not top-level nodes are left out: while streaming
 * silently, since they may yet be declared.
 */
function readLanes(
	reader: Reader,
	nodes: ReadonlyMap<string, Node>,
	childNodes: readonly Node[],
	taken: Set<string>,
	final: boolean,
	problems: ProcessTextProblem[],
): CompactLane[] {
	const byWritten = new Map<string, CompactLane & { members: string[] }>()
	const laneOfNode = new Map<string, CompactLane & { members: string[] }>()
	const listedOn = new Map<string, number>()
	for (const line of reader.lanes) {
		let lane = byWritten.get(line.written)
		if (lane === undefined) {
			let id = line.written
			if (taken.has(id)) {
				id = uniqueId(`${line.written}_lane`, taken)
				problems.push({
					line: line.line,
					message: `lane ${line.written}: the id is ${clashOwner(line.written, nodes, byWritten.values())}; wrote the lane as "${id}"`,
				})
			} else taken.add(id)
			lane = line.unnamed
				? { id, members: [] }
				: { id, name: line.name ?? nameFromId(line.written), members: [] }
			byWritten.set(line.written, lane)
		} else if (line.name !== undefined) lane.name = line.name
		for (const ref of line.members) {
			const id = reader.resolve(ref)
			if (!nodes.has(id)) {
				const container = childNodes.find((child) => child.element.id === id)?.inside
				if (container !== undefined) {
					problems.push({
						line: line.line,
						message: `lane ${line.written}: "${ref.written}" is inside "${container}", and a lane holds only top-level nodes; left out`,
					})
				} else if (final) {
					problems.push({
						line: line.line,
						message: `lane ${line.written}: "${ref.written}" is not a node of the diagram; left out`,
					})
				}
				continue
			}
			const before = laneOfNode.get(id)
			if (before === lane) continue
			if (before !== undefined) {
				before.members = before.members.filter((member) => member !== id)
				problems.push({
					line: line.line,
					message: `lane ${line.written}: "${ref.written}" is already in lane ${before.id}; moved it to ${lane.id}`,
				})
			}
			lane.members.push(id)
			laneOfNode.set(id, lane)
			listedOn.set(id, line.line)
		}
	}
	const lanes = [...byWritten.values()]
	keepBoundariesWithHosts(lanes, laneOfNode, nodes, listedOn, problems)
	return lanes
}

/** What an id already in use names, for a problem: "a node's" or "a lane's". */
function clashOwner(
	id: string,
	nodes: ReadonlyMap<string, Node>,
	lanes: Iterable<CompactLane>,
): string {
	if (nodes.has(id)) return "a node's"
	for (const lane of lanes) if (lane.id === id) return "a lane's"
	return "already used"
}

/**
 * Moves a boundary event a lane line put apart from its host into the host's
 * lane. Layout draws it on the host's border, so any other lane would claim a
 * node it does not contain.
 */
function keepBoundariesWithHosts(
	lanes: readonly (CompactLane & { members: string[] })[],
	laneOfNode: Map<string, CompactLane & { members: string[] }>,
	nodes: ReadonlyMap<string, Node>,
	listedOn: ReadonlyMap<string, number>,
	problems: ProcessTextProblem[],
): void {
	for (const lane of lanes) {
		for (const id of [...lane.members]) {
			const host = nodes.get(id)?.element.attachedTo
			const hostLane = host === undefined ? undefined : laneOfNode.get(host)
			if (hostLane === undefined || hostLane === lane) continue
			lane.members = lane.members.filter((member) => member !== id)
			hostLane.members.push(id)
			laneOfNode.set(id, hostLane)
			problems.push({
				line: listedOn.get(id) ?? 0,
				message: `lane ${lane.id}: "${id}" is a boundary event on "${host}"; put it in ${host}'s lane ${hostLane.id}`,
			})
		}
	}
}

/**
 * Puts every node no lane names in a neighbour's lane: a boundary event in its
 * host's, anything else in its first predecessor's, else its first
 * successor's, else the first lane. Join gateways and end events the parser
 * added are such nodes, so they land beside what they connect.
 */
function fillLanes(
	lanes: readonly CompactLane[],
	nodes: ReadonlyMap<string, Node>,
	edges: FlowEdges<Edge>,
	fixes: string[],
): void {
	const laneOf = new Map<string, CompactLane>()
	for (const lane of lanes) for (const id of lane.members ?? []) laneOf.set(id, lane)
	const put = (id: string, lane: CompactLane) => {
		lane.members = [...(lane.members ?? []), id]
		laneOf.set(id, lane)
		fixes.push(`put "${id}", which no lane named, in lane ${lane.id}`)
	}
	const unassigned = () => [...nodes.keys()].filter((id) => !laneOf.has(id))
	const byNeighbour = (id: string, side: "from" | "to"): CompactLane | undefined => {
		for (const edge of side === "from" ? edges.into(id) : edges.outOf(id)) {
			const lane = laneOf.get(edge[side])
			if (lane !== undefined) return lane
		}
		return undefined
	}
	// Passes over the nodes in order, each placing every node with a placed neighbour,
	// until none is left. `ready` holds only the nodes a pass would place, by the pass
	// and position it would reach them at, so a pass costs what it places.
	const ids = [...nodes.keys()]
	const at = new Map(ids.map((id, index) => [id, index]))
	const attached = new Map<string, string[]>()
	for (const [id, { element }] of nodes) {
		if (element.attachedTo === undefined) continue
		const hosted = attached.get(element.attachedTo)
		if (hosted) hosted.push(id)
		else attached.set(element.attachedTo, [id])
	}
	const ready = new MinHeap()
	// Positions of the nodes with a placed successor, which count once `ready` is empty
	const leading = new MinHeap()
	const readyNeighbours = (id: string, time: number) => {
		const next = [
			...(attached.get(id) ?? []),
			...edges
				.outOf(id)
				.map((edge) => edge.to)
				.filter((to) => nodes.get(to)?.element.attachedTo === undefined),
		]
		for (const other of next) {
			const index = at.get(other)
			if (index === undefined || laneOf.has(other)) continue
			// The first time after `time` that a pass is at this position
			const pass = Math.max(0, Math.ceil((time + 1 - index) / ids.length))
			ready.push(pass * ids.length + index)
		}
		for (const edge of edges.into(id)) {
			const index = at.get(edge.from)
			if (index !== undefined && !laneOf.has(edge.from)) leading.push(index)
		}
	}
	for (const id of ids) if (laneOf.has(id)) readyNeighbours(id, -1)
	for (let time = 0; ; ) {
		for (let next = ready.pop(); next !== undefined; next = ready.pop()) {
			time = next
			const id = ids[next % ids.length] as string
			if (laneOf.has(id)) continue
			const host = nodes.get(id)?.element.attachedTo
			const lane = host !== undefined ? laneOf.get(host) : byNeighbour(id, "from")
			if (lane === undefined) continue
			put(id, lane)
			readyNeighbours(id, time)
		}
		// No predecessor left to follow: the first node with a placed successor
		let index = leading.pop()
		while (index !== undefined && laneOf.has(ids[index] as string)) index = leading.pop()
		if (index === undefined) break
		const id = ids[index] as string
		put(id, byNeighbour(id, "to") as CompactLane)
		time = (Math.floor(time / ids.length) + 1) * ids.length - 1
		readyNeighbours(id, time)
	}
	const first = lanes[0]
	if (first !== undefined) for (const id of unassigned()) put(id, first)
}

/** Numbers taken out smallest first. */
class MinHeap {
	private readonly items: number[] = []

	push(value: number): void {
		const items = this.items
		let i = items.length
		while (i > 0) {
			const parent = (i - 1) >> 1
			if ((items[parent] as number) <= value) break
			items[i] = items[parent] as number
			i = parent
		}
		items[i] = value
	}

	pop(): number | undefined {
		const items = this.items
		const smallest = items[0]
		const last = items.pop()
		if (last === undefined || items.length === 0) return smallest
		let i = 0
		for (;;) {
			let child = 2 * i + 1
			if (child >= items.length) break
			if (child + 1 < items.length && (items[child + 1] as number) < (items[child] as number)) {
				child++
			}
			if ((items[child] as number) >= last) break
			items[i] = items[child] as number
			i = child
		}
		items[i] = last
		return smallest
	}
}

/** The `pool` lines as black-box participants, keyed by the id they were written with. */
function readPools(
	reader: Reader,
	nodes: ReadonlyMap<string, Node>,
	lanes: readonly CompactLane[],
	taken: Set<string>,
	problems: ProcessTextProblem[],
): Map<string, CompactParticipant> {
	const pools = new Map<string, CompactParticipant>()
	for (const line of reader.pools) {
		const known = pools.get(line.written)
		if (known !== undefined) {
			if (line.name !== undefined) known.name = line.name
			continue
		}
		let id = line.written
		if (taken.has(id)) {
			id = uniqueId(`${line.written}_pool`, taken)
			problems.push({
				line: line.line,
				message: `pool ${line.written}: the id is ${clashOwner(line.written, nodes, lanes)}; wrote the pool as "${id}"`,
			})
		} else taken.add(id)
		pools.set(line.written, line.name === undefined ? { id } : { id, name: line.name })
	}
	return pools
}

/** One end of a `msg` line, resolved. */
type MessageEnd =
	| { kind: "pool"; id: string }
	| { kind: "node"; id: string; element: CompactElement }

/**
 * Resolves the two ends of a `msg` line. An id that names both a node and a
 * pool (the pool was renamed `<id>_pool`) means whichever makes one end a node
 * and the other a pool; when both ends are such ids, a node sends to a pool.
 */
function messageEnds(
	reader: Reader,
	nodes: ReadonlyMap<string, Node>,
	pools: ReadonlyMap<string, CompactParticipant>,
	from: Ref,
	to: Ref,
): [MessageEnd | undefined, MessageEnd | undefined] {
	const candidates = (ref: Ref) => {
		const pool = pools.get(ref.written)
		const id = reader.resolve(ref)
		const element = nodes.get(id)?.element
		return {
			pool: pool === undefined ? undefined : ({ kind: "pool", id: pool.id } as const),
			node: element === undefined ? undefined : ({ kind: "node", id, element } as const),
		}
	}
	const a = candidates(from)
	const b = candidates(to)
	if (a.pool && a.node && b.pool && b.node) return [a.node, b.pool]
	if (a.pool && a.node) return [b.pool && !b.node ? a.node : a.pool, b.pool ?? b.node]
	if (b.pool && b.node) return [a.pool ?? a.node, a.pool && !a.node ? b.node : b.pool]
	return [a.pool ?? a.node, b.pool ?? b.node]
}

/**
 * The `msg` lines as message flows. One end is a node of the process and the
 * other a pool: the process's own pool has no line, so a message inside it
 * would be a sequence flow drawn the wrong way.
 */
function readMessages(
	reader: Reader,
	nodes: ReadonlyMap<string, Node>,
	pools: ReadonlyMap<string, CompactParticipant>,
	taken: Set<string>,
	final: boolean,
	problems: ProcessTextProblem[],
): CompactMessageFlow[] {
	const flows: CompactMessageFlow[] = []
	const seen = new Set<string>()
	let number = 0
	for (const line of reader.messages) {
		const what = `msg ${line.from.written} > ${line.to.written}`
		const [from, to] = messageEnds(reader, nodes, pools, line.from, line.to)
		const refuse = (reason: string) =>
			problems.push({ line: line.line, message: `${what}: ${reason}; left out` })
		if (from === undefined || to === undefined) {
			const missing = from === undefined ? line.from.written : line.to.written
			if (final) refuse(`"${missing}" is not a node or a pool`)
			continue
		}
		if (from.kind === "pool" && to.kind === "pool") {
			refuse("both ends are pools; one end must be a node of the process")
			continue
		}
		if (from.kind === "node" && to.kind === "node") {
			refuse("both ends are in this process; a message goes to or comes from a pool line")
			continue
		}
		const reason =
			(from.kind === "node"
				? messageEndProblem(from.element.type, from.element.eventType, "source")
				: undefined) ??
			(to.kind === "node"
				? messageEndProblem(to.element.type, to.element.eventType, "target")
				: undefined)
		if (reason !== undefined) {
			refuse(reason)
			continue
		}
		const source = from.id
		const target = to.id
		if (seen.has(`${source}>${target}`)) continue
		seen.add(`${source}>${target}`)
		let id: string
		do id = `MessageFlow_${++number}`
		while (taken.has(id))
		taken.add(id)
		flows.push({ id, source, target, ...(line.name !== undefined ? { name: line.name } : {}) })
	}
	return flows
}

/**
 * Reads a process written in the line format ({@link PROCESS_TEXT_GUIDE}).
 *
 * Never throws. The returned diagram always expands, and keeps the structural
 * rules `lintDiagram` checks; what could not be used is in `problems`, what was
 * added or changed to complete the diagram is in `fixes`:
 *
 * - flow ids are generated, and a repeated edge is written once;
 * - a missing start event is added before the first node without an incoming
 *   flow, and a start left unconnected leads there;
 * - every node lies on a path from a start event: a task or gateway nothing
 *   leads to continues the latest path written before it that stops short of
 *   an end event, and a fragment that still cannot be reached is left out,
 *   never drawn loose;
 * - an end event is added after every path that stops elsewhere;
 * - a gateway with one way in and one way out is removed;
 * - a task or event with several ways out gets a split gateway: xor when the
 *   branches are labelled, and otherwise parallel;
 * - branches meeting at a task, an event or a splitting gateway are joined
 *   first, by a gateway of the type they were split with;
 * - every decision has a default branch, and every other branch a FEEL
 *   condition — a prose one becomes a condition on a variable named for the
 *   gateway's question; flows out of anything else carry no condition or label;
 * - an unnamed event, task or decision is named from its id;
 * - a service or send task without `job=` uses its id as its job type, and a
 *   rule task its name, kebab-cased, as its decision id (`decision=` names another).
 *
 * @example
 * ```typescript
 * const { diagram, problems } = parseProcessText(modelOutput)
 * const xml = Bpmn.export(expand(diagram))
 * ```
 */
export function parseProcessText(text: string): ProcessTextResult {
	const reader = new Reader()
	text.split(/\r?\n/).forEach((line, index) => reader.line(line, index + 1))
	reader.finish()
	return assemble(reader, true)
}

/** A process read line by line as it arrives. See {@link createProcessTextStream}. */
export interface ProcessTextStream {
	/**
	 * Adds the next piece of text.
	 *
	 * @returns The diagram as it now stands, laid out, or `null` when the chunk
	 * completed no line that added anything.
	 */
	push(chunk: string): BpmnDefinitions | null
	/** Reads the last, unterminated line and returns the finished result, as {@link parseProcessText}. */
	end(): ProcessTextResult
}

/**
 * Reads the line format while it is being written, for a live preview.
 *
 * Only complete lines are read, so every frame is built from whole facts. A
 * frame leaves out edges whose far end has not been declared yet and adds no
 * start or end events; {@link ProcessTextStream.end} applies the full
 * {@link parseProcessText} rules.
 *
 * @example
 * ```typescript
 * const stream = createProcessTextStream()
 * for await (const chunk of tokens) {
 *   const defs = stream.push(chunk)
 *   if (defs) render(defs)
 * }
 * const { diagram, problems } = stream.end()
 * ```
 */
export function createProcessTextStream(): ProcessTextStream {
	const reader = new Reader()
	let pending = ""
	let lineNumber = 0

	return {
		push(chunk: string): BpmnDefinitions | null {
			pending += chunk
			let changed = false
			for (let nl = pending.indexOf("\n"); nl >= 0; nl = pending.indexOf("\n")) {
				changed = reader.line(pending.slice(0, nl), ++lineNumber) || changed
				pending = pending.slice(nl + 1)
			}
			if (!changed || reader.nodes.size === 0) return null
			// A frame is a preview of text still arriving, never deployed: no gate.
			return expand(assemble(reader, false).diagram, { validate: false })
		},
		end(): ProcessTextResult {
			if (pending !== "") reader.line(pending, ++lineNumber)
			reader.finish()
			pending = ""
			return assemble(reader, true)
		},
	}
}
