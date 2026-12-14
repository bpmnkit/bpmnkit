// Mirrors the Rust contracts of doc/landkit/03-plan.md §2.3 (model, `landkit export json`) and
// §2.7 (page payload). Optional fields are omitted from the JSON when absent, never `null`.

export const KINDS = [
	"group",
	"actor",
	"system",
	"component",
	"store",
	"queue",
	"feature",
	"secret",
] as const
export type Kind = (typeof KINDS)[number]

export const STATUSES = ["planned", "live", "deprecated", "retired"] as const
export type Status = (typeof STATUSES)[number]

export const ORIGINS = ["land", "job", "bpmn"] as const
export type Origin = (typeof ORIGINS)[number]

export const DIRECTIONS = ["down", "right"] as const
export type Direction = (typeof DIRECTIONS)[number]

export const SEVERITIES = ["error", "warning", "info"] as const
export type Severity = (typeof SEVERITIES)[number]

/** `[file, line]` of the declaring statement. */
export type Src = [file: string, line: number]
export type MetaValue = string | number | boolean | string[]
export type Meta = Record<string, MetaValue>

export interface Landscape {
	title?: string
	strict: boolean
	require: string[]
}

export interface Team {
	title: string
	contact?: string
	desc?: string
	tags: string[]
	links: string[]
	meta: Meta
	src: Src
}

export interface Element {
	kind: Kind
	title: string
	parent?: string
	children: string[]
	desc?: string
	tech?: string
	/** Effective owner, inherited from the nearest ancestor that declares one. */
	owner?: string
	/** Ancestor the owner came from; absent when declared on the element. */
	ownerFrom?: string
	tags: string[]
	status: Status
	external: boolean
	implicit: boolean
	job: string[]
	links: string[]
	repo?: string
	/** Secrets only: FQN of the element storing it. */
	in?: string
	path?: string
	env?: string
	/** How and where to create the secret. */
	create?: string
	/** Rotation interval, e.g. `90d`. */
	rotate?: string
	meta: Meta
	src: Src
}

export interface Relation {
	/** `from->to`, plus `#slug(label)` when labelled. */
	id: string
	/** Element FQN or `process:<id>`. */
	from: string
	to: string
	label?: string
	async: boolean
	tech?: string
	tags: string[]
	desc?: string
	/** Process id of a relation derived from process steps. */
	derived?: string
	src: Src
}

export interface BpmnRef {
	file: string
	processId: string
	found: boolean
}

export interface Step {
	element: string
	name?: string
	type?: string
	order?: number
	uses: string[]
	note?: string
	origin: Origin
}

export interface Process {
	title: string
	owner?: string
	desc?: string
	tags: string[]
	bpmn?: BpmnRef
	steps: Step[]
	meta: Meta
	src: Src
}

export interface ViewDef {
	auto: boolean
	title: string
	of?: string
	include: string[]
	exclude: string[]
	depth: number
	direction: Direction
	/** Visible FQNs. */
	elements: string[]
}

export interface Fix {
	file: string
	/** `[line, col, endLine, endCol]`, 1-based, end exclusive. */
	range: [number, number, number, number]
	text: string
}

export interface Diagnostic {
	code: string
	name: string
	severity: Severity
	file: string
	line: number
	col: number
	endLine: number
	endCol: number
	message: string
	hint?: string
	fix?: Fix
}

export interface Model {
	landkit: 1
	landscape: Landscape
	teams: Record<string, Team>
	elements: Record<string, Element>
	relations: Relation[]
	processes: Record<string, Process>
	views: Record<string, ViewDef>
	diagnostics: Diagnostic[]
}

/** One drawn edge; `id` is the relation id or `from=>to` when lifted or merged. */
export interface PayloadEdge {
	id: string
	from: string
	to: string
	rels: string[]
}

export interface PayloadView {
	title: string
	/** SVG of the DOM contract (§2.7). */
	svg: string
	nodes: string[]
	edges: PayloadEdge[]
}

/** JSON in `<script type="application/json" id="lk-data">`, and `/data.json` of `serve`. */
export interface Payload {
	landkit: 1
	live: boolean
	model: Model
	views: Record<string, PayloadView>
}

export const LENSES = ["owner", "status", "impact", "secrets"] as const
/** `#lens=` values: a fixed lens, `tag:<t>` or `process:<id>`. */
export type Lens = (typeof LENSES)[number] | `tag:${string}` | `process:${string}`

/** URL hash state: `#view=<id>&select=<fqn>&lens=<lens>` (URL-encoded). */
export interface UrlState {
	view?: string
	select?: string
	lens?: Lens
}

/** Expected impact sets, shared with Rust `impact_set` (`lens-cases.json`). */
export interface ImpactCase {
	impact: string
	hard: string[]
	soft: string[]
	processes: string[]
	teams: string[]
}

/** State classes the viewer toggles on `[data-id]` groups; styled by Rust `VIEW_CSS`. */
export const STATE_CLASSES = [
	"lk-selected",
	"lk-dim",
	"lk-hover",
	"lk-lens-hard",
	"lk-lens-soft",
	"lk-lens-step",
	"lk-lens-secret",
	"lk-lens-uses",
	"lk-lens-store",
] as const
export const OWNER_HUES = 8
