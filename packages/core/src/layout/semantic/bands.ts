import type { BpmnBoundaryEvent, BpmnFlowElement, BpmnSequenceFlow } from "../../bpmn/bpmn-model.js"
import type { SemanticGraph } from "./graph.js"
import { chainOf, entersDetour, reachesEnd } from "./graph.js"

/**
 * Vertical narrative roles for one process scope.
 *
 * Band 0 is the spine — the primary path from the start event to an end event.
 * Positive bands sit below it, negative bands above. Branch meaning decides the
 * side: error handlers go down, escalation handlers go up, and plain
 * alternatives alternate down/up so neither side runs away from the spine.
 */
export interface BandLayout {
	/** node id → band. 0 is the spine, > 0 below it, < 0 above it. */
	bands: Map<string, number>
	/** Ids of the nodes on the primary path. */
	spine: Set<string>
	/** Flow ids that continue the spine and should be routed as one segment. */
	straightFlows: Set<string>
}

/** A contiguous run of nodes that leaves the spine and rejoins (or ends). */
interface Branch {
	nodes: string[]
	side: 1 | -1
	/** How far this branch already is from the spine, in branch hops. */
	depth: number
	minRank: number
	maxRank: number
}

function isDefaultFlow(source: BpmnFlowElement | undefined, flow: BpmnSequenceFlow): boolean {
	if (!source) return false
	const gateway = source as { default?: string }
	return gateway.default !== undefined && gateway.default === flow.id
}

/**
 * Escalation handlers read as "upward" exceptions; everything else reads downward.
 * A titled host sends every handler down: its title is centred on the top border,
 * so nothing docks there. Placement docks the event on the same side.
 */
export function boundarySide(event: BpmnBoundaryEvent, hostTitled: boolean): 1 | -1 {
	if (hostTitled) return 1
	return event.eventDefinitions.some((d) => d.type === "escalation") ? -1 : 1
}

export function assignBands(
	graph: SemanticGraph,
	/** Hosts whose title is drawn along their top border; see {@link boundarySide}. */
	titled: ReadonlySet<string> = new Set(),
	/**
	 * The side each source's plain alternatives start on, decided on the first
	 * pass and kept when the exception row re-ranks and bands are assigned again:
	 * judged on the new ranks the decision could flip back under the handlers.
	 */
	plainSides: Map<string, 1 | -1> = new Map(),
): BandLayout {
	const bands = new Map<string, number>()
	const spine = new Set<string>()
	const straightFlows = new Set<string>()
	const branches: Branch[] = []

	for (const start of graph.starts) {
		if (!start) continue
		traceSpine(graph, start, spine, straightFlows)
	}
	for (const id of spine) bands.set(id, 0)

	// Branch off the spine first, then off already-placed branches, so a nested
	// alternative always fans farther from the spine than its parent.
	const sources: Array<{ id: string; depth: number; side: 1 | -1 }> = []
	for (const node of graph.nodes) {
		if (spine.has(node.id)) sources.push({ id: node.id, depth: 0, side: 1 })
	}

	const assigned = new Set<string>(spine)
	const spans = handlerSpans(graph, titled)
	for (let i = 0; i < sources.length; i++) {
		const source = sources[i]
		if (!source) continue
		for (const branch of branchesFrom(graph, source, assigned, titled, spans, plainSides)) {
			branches.push(branch)
			for (const id of branch.nodes) {
				assigned.add(id)
				sources.push({ id, depth: branch.depth, side: branch.side })
			}
		}
	}

	for (const [id, band] of compact(branches)) bands.set(id, band)
	placeUnassigned(graph, bands, assigned)
	reduceCrossings(graph, bands)
	return { bands, spine, straightFlows }
}

interface RankedEdge {
	source: string
	target: string
	x1: number
	x2: number
}

/**
 * Two edges cross when their rank spans overlap and their endpoints swap order
 * vertically on the way across. Counting those inversions estimates the
 * crossings a band assignment will produce, without routing anything.
 */
function inversions(edges: readonly RankedEdge[], bands: Map<string, number>): number {
	const placed = edges.map((e) => ({
		x1: e.x1,
		y1: bands.get(e.source) ?? 0,
		x2: e.x2,
		y2: bands.get(e.target) ?? 0,
	}))

	let count = 0
	for (let i = 0; i < placed.length; i++) {
		const a = placed[i]
		if (!a) continue
		for (let j = i + 1; j < placed.length; j++) {
			const b = placed[j]
			if (!b) continue
			// Only edges travelling over the same ranks can cross.
			if (Math.min(a.x1, a.x2) >= Math.max(b.x1, b.x2)) continue
			if (Math.min(b.x1, b.x2) >= Math.max(a.x1, a.x2)) continue
			const left = Math.sign(a.y1 - b.y1)
			const right = Math.sign(a.y2 - b.y2)
			if (left !== 0 && right !== 0 && left !== right) count++
		}
	}
	return count
}

/**
 * Swap neighbouring bands where doing so untangles the edges between them.
 *
 * Compaction picks a band from where a branch starts and how far from the spine
 * it belongs, which says nothing about the edges running past it: two branches
 * that leave in one order and rejoin in the other end up crossing. Trading two
 * neighbouring bands keeps each on its own side of the spine, so the narrative
 * survives while the crossings drop.
 */
function reduceCrossings(graph: SemanticGraph, bands: Map<string, number>): void {
	const levels = [...new Set(bands.values())].filter((band) => band !== 0).sort((a, b) => a - b)
	if (levels.length < 2) return

	const edges: RankedEdge[] = []
	for (const [host, flows] of graph.outgoing) {
		for (const flow of flows) {
			if (graph.backEdges.has(flow.id)) continue
			// A boundary event has no rank of its own; it travels with its host.
			edges.push({
				source: host,
				target: flow.targetRef,
				x1: graph.ranks.get(host) ?? 0,
				x2: graph.ranks.get(flow.targetRef) ?? 0,
			})
		}
	}

	// Who is in each band, and which edges end there. No level lies between two
	// neighbours, so their swap only reorders pairs of edges that both end in one
	// of the two: recounting those alone gives the same difference as all of them.
	const members = new Map<number, string[]>()
	for (const [id, band] of bands) {
		const list = members.get(band)
		if (list) list.push(id)
		else members.set(band, [id])
	}
	const touching = new Map<number, Set<RankedEdge>>()
	for (const edge of edges) {
		for (const id of [edge.source, edge.target]) {
			const band = bands.get(id) ?? 0
			const set = touching.get(band)
			if (set) set.add(edge)
			else touching.set(band, new Set([edge]))
		}
	}

	for (let sweep = 0; sweep < levels.length; sweep++) {
		let improved = false
		for (let i = 0; i + 1 < levels.length; i++) {
			const lower = levels[i]
			const upper = levels[i + 1]
			// Only bands on the same side of the spine may trade places.
			if (lower === undefined || upper === undefined) continue
			if (Math.sign(lower) !== Math.sign(upper)) continue

			const down = members.get(lower) ?? []
			const up = members.get(upper) ?? []
			const near = [...new Set([...(touching.get(lower) ?? []), ...(touching.get(upper) ?? [])])]
			const before = inversions(near, bands)
			for (const id of down) bands.set(id, upper)
			for (const id of up) bands.set(id, lower)

			if (inversions(near, bands) < before) {
				improved = true
				members.set(lower, up)
				members.set(upper, down)
				const moved = touching.get(lower) ?? new Set<RankedEdge>()
				touching.set(lower, touching.get(upper) ?? new Set())
				touching.set(upper, moved)
			} else {
				for (const id of down) bands.set(id, lower)
				for (const id of up) bands.set(id, upper)
			}
		}
		if (!improved) break
	}
}

/**
 * Give the nodes no traversal reached — a scope entered only through a loop, say
 * — a band of their own rather than dropping them on the spine, where they would
 * land on top of whatever already occupies their rank.
 */
function placeUnassigned(
	graph: SemanticGraph,
	bands: Map<string, number>,
	assigned: Set<string>,
): void {
	const taken = new Set<string>()
	for (const node of graph.nodes) {
		if (!assigned.has(node.id)) continue
		taken.add(`${graph.ranks.get(node.id) ?? 0}:${bands.get(node.id) ?? 0}`)
	}

	for (const node of graph.nodes) {
		if (assigned.has(node.id)) continue
		const rank = graph.ranks.get(node.id) ?? 0

		// Start from whatever this node is connected to, so it lands near it.
		let preferred = 0
		const neighbours = [
			...(graph.outgoing.get(node.id) ?? []).map((f) => f.targetRef),
			...(graph.incoming.get(node.id) ?? []).map((f) => f.sourceRef),
		]
		for (const neighbour of neighbours) {
			if (!assigned.has(neighbour)) continue
			preferred = bands.get(neighbour) ?? 0
			break
		}

		let band = preferred
		for (let step = 0; step <= graph.nodes.length; step++) {
			band = preferred + (step % 2 === 0 ? step / 2 : -(step + 1) / 2)
			if (!taken.has(`${rank}:${band}`)) break
		}
		bands.set(node.id, band)
		taken.add(`${rank}:${band}`)
	}
}

/**
 * The spine is picked one edge at a time: prefer a target that can still reach
 * an end event, then the gateway's default flow, then declaration order. That
 * stops a dead-end alternative from becoming the main narrative just because it
 * was declared first.
 */
function traceSpine(
	graph: SemanticGraph,
	start: string,
	spine: Set<string>,
	straightFlows: Set<string>,
): void {
	let current = start
	while (!spine.has(current)) {
		spine.add(current)
		const candidates = (graph.outgoing.get(current) ?? []).filter(
			(f) => !graph.backEdges.has(f.id) && !spine.has(f.targetRef),
		)
		if (candidates.length === 0) return

		const source = graph.byId.get(current)
		const scored = candidates.map((flow, index) => ({
			flow,
			index,
			// A handler path leaving a boundary event is an exception, never the
			// narrative — it only continues the spine if nothing else can.
			handler: flow.sourceRef === current ? 0 : 1,
			ends: reachesEnd(graph, flow.targetRef) ? 0 : 1,
			// A detour stacked under its sibling target is a side trip, not the narrative.
			detour: entersDetour(graph, flow) ? 1 : 0,
			isDefault: isDefaultFlow(source, flow) ? 0 : 1,
		}))
		scored.sort(
			(a, b) =>
				a.handler - b.handler ||
				a.ends - b.ends ||
				a.detour - b.detour ||
				a.isDefault - b.isDefault ||
				a.index - b.index,
		)

		const next = scored[0]
		if (!next) return
		straightFlows.add(next.flow.id)
		current = next.flow.targetRef
	}
}

/**
 * Collect the alternatives leaving one node: its non-spine sequence flows plus
 * the handler paths of any boundary event attached to it.
 */
function branchesFrom(
	graph: SemanticGraph,
	source: { id: string; depth: number; side: 1 | -1 },
	assigned: Set<string>,
	titled: ReadonlySet<string>,
	spans: HandlerSpans = { below: [], above: [] },
	plainSides: Map<string, 1 | -1> = new Map(),
): Branch[] {
	const out: Branch[] = []
	const node = graph.byId.get(source.id)

	const alternatives = (graph.outgoing.get(source.id) ?? []).filter(
		(f) => !graph.backEdges.has(f.id) && !assigned.has(f.targetRef),
	)

	// A gateway with a default flow keeps its alternatives on one side; without
	// one they alternate below / above / farther below / farther above.
	const hasDefault = alternatives.some((f) => isDefaultFlow(node, f))
	const first = plainSides.get(source.id) ?? plainSide(spans, graph.ranks.get(source.id) ?? 0)
	plainSides.set(source.id, first)
	let below = 0
	let above = 0
	for (let i = 0; i < alternatives.length; i++) {
		const flow = alternatives[i]
		if (!flow) continue
		const handler = handlerSideOf(graph, source.id, flow, titled)
		let side: 1 | -1
		if (handler !== undefined) side = handler
		else if (hasDefault) side = first
		else side = i % 2 === 0 ? first : (-first as 1 | -1)
		const step = side === 1 ? ++below : ++above
		const branch = follow(graph, flow.targetRef, side, source.depth + step, assigned)
		if (branch) out.push(branch)
	}
	return out
}

/** Rank spans of boundary handler chains, per side of their host. */
interface HandlerSpans {
	below: Array<[number, number]>
	above: Array<[number, number]>
}

function handlerSpans(graph: SemanticGraph, titled: ReadonlySet<string>): HandlerSpans {
	const spans: HandlerSpans = { below: [], above: [] }
	for (const [host, events] of graph.attachers)
		for (const event of events)
			for (const flow of graph.outgoing.get(host) ?? []) {
				if (flow.sourceRef !== event.id || graph.backEdges.has(flow.id)) continue
				let to = graph.ranks.get(host) ?? 0
				for (const id of chainOf(graph, flow.targetRef)) to = Math.max(to, graph.ranks.get(id) ?? 0)
				const span: [number, number] = [graph.ranks.get(host) ?? 0, to]
				if (boundarySide(event, titled.has(host)) === 1) spans.below.push(span)
				else spans.above.push(span)
			}
	return spans
}

/**
 * Plain alternatives start below the spine, unless a boundary handler's flow
 * runs below past the rank they leave from (and none runs above): the branch's
 * trunk would drop through the handlers' row and cross that flow.
 */
function plainSide(spans: HandlerSpans, rank: number): 1 | -1 {
	const hit = (list: Array<[number, number]>) => list.some(([a, b]) => a <= rank && rank < b)
	return hit(spans.below) && !hit(spans.above) ? -1 : 1
}

/** The side a flow inherits when it leaves a boundary event of this host. */
function handlerSideOf(
	graph: SemanticGraph,
	hostId: string,
	flow: BpmnSequenceFlow,
	titled: ReadonlySet<string>,
): 1 | -1 | undefined {
	if (flow.sourceRef === hostId) return undefined
	const event = (graph.attachers.get(hostId) ?? []).find((e) => e.id === flow.sourceRef)
	return event ? boundarySide(event, titled.has(hostId)) : undefined
}

/**
 * Follow a branch forward until it rejoins placed flow or runs out.
 *
 * A branch reserves its complete span — out to the rank it rejoins at, not just
 * the ranks its own nodes occupy — because the edge back to the join still has
 * to travel along that band. Reserving only the nodes lets a second branch share
 * the band and be crossed by the first one's last edge.
 */
function follow(
	graph: SemanticGraph,
	entry: string,
	side: 1 | -1,
	depth: number,
	assigned: Set<string>,
): Branch | null {
	const nodes: string[] = []
	const local = new Set<string>()
	let current: string | undefined = entry
	let minRank = Number.POSITIVE_INFINITY
	let maxRank = Number.NEGATIVE_INFINITY

	while (current !== undefined && !assigned.has(current) && !local.has(current)) {
		nodes.push(current)
		local.add(current)
		const rank = graph.ranks.get(current) ?? 0
		minRank = Math.min(minRank, rank)
		maxRank = Math.max(maxRank, rank)
		const next: BpmnSequenceFlow | undefined = (graph.outgoing.get(current) ?? []).find(
			(f) => !graph.backEdges.has(f.id) && !assigned.has(f.targetRef) && !local.has(f.targetRef),
		)
		current = next?.targetRef
	}

	if (nodes.length === 0) return null

	// The walk stops before the node the branch rejoins at, because that node is
	// already placed. Reserve out to it anyway: the edge back into it still
	// travels along this band.
	const last = nodes[nodes.length - 1]
	if (last !== undefined) {
		for (const flow of graph.outgoing.get(last) ?? []) {
			if (graph.backEdges.has(flow.id)) continue
			maxRank = Math.max(maxRank, graph.ranks.get(flow.targetRef) ?? maxRank)
		}
	}

	return { nodes, side, depth, minRank, maxRank }
}

/**
 * Pack branches into physical bands. A band reservation covers the ranks the
 * branch spans, so two branches that never overlap horizontally can share one
 * band; overlapping narratives cannot.
 */
function compact(branches: Branch[]): Map<string, number> {
	const bands = new Map<string, number>()

	for (const side of [1, -1] as const) {
		const mine = branches
			.filter((b) => b.side === side)
			.sort((a, b) => a.minRank - b.minRank || a.depth - b.depth)
		/** physical level (1-based) → rank intervals already reserved on it. */
		const reserved: Array<Array<[number, number]>> = []

		for (const branch of mine) {
			let level = 0
			while (true) {
				const slots = reserved[level]
				if (!slots) {
					reserved[level] = [[branch.minRank, branch.maxRank]]
					break
				}
				const overlaps = slots.some(([from, to]) => branch.minRank <= to && from <= branch.maxRank)
				if (!overlaps) {
					slots.push([branch.minRank, branch.maxRank])
					break
				}
				level++
			}
			for (const id of branch.nodes) bands.set(id, side * (level + 1))
		}
	}

	return bands
}
