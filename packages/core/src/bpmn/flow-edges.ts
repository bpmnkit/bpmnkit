/** The two ends an edge needs to be kept by. */
interface Ends {
	from: string
	to: string
}

/**
 * The edges of a graph that is still being edited, kept by both ends.
 *
 * Rules that complete a diagram ask what leads into or out of a node once per
 * node, and change edges as they go. Filtering one list for each question costs
 * nodes × edges; this answers from the node's own edges. Every answer is in the
 * order the edges were added, whatever was moved or removed since.
 */
export class FlowEdges<E extends Ends> implements Iterable<E> {
	/** Position of each edge. Iterates in that order. */
	private position = new Map<E, number>()
	private next = 0
	private readonly bySource = new Map<string, E[]>()
	private readonly byTarget = new Map<string, E[]>()

	constructor(edges: Iterable<E> = []) {
		for (const edge of edges) this.add(edge)
	}

	[Symbol.iterator](): Iterator<E> {
		return this.position.keys()
	}

	/** The edges that leave `id`; a copy, so they can be moved while iterating. */
	outOf(id: string): E[] {
		return [...(this.bySource.get(id) ?? [])]
	}

	/** The edges that lead to `id`; a copy, as {@link outOf} is. */
	into(id: string): E[] {
		return [...(this.byTarget.get(id) ?? [])]
	}

	add(edge: E): void {
		this.position.set(edge, this.next++)
		this.insert(this.bySource, edge.from, edge)
		this.insert(this.byTarget, edge.to, edge)
	}

	/** Adds an edge before all others. Costs a pass over them, so not for a loop. */
	addFirst(edge: E): void {
		const first = this.position.values().next().value ?? 0
		this.position = new Map([[edge, first - 1], ...this.position])
		this.insert(this.bySource, edge.from, edge)
		this.insert(this.byTarget, edge.to, edge)
	}

	delete(edge: E): void {
		if (!this.position.delete(edge)) return
		this.take(this.bySource, edge.from, edge)
		this.take(this.byTarget, edge.to, edge)
	}

	/** Makes `edge` leave `from` instead, keeping its place in the order. */
	setSource(edge: E, from: string): void {
		this.take(this.bySource, edge.from, edge)
		edge.from = from
		this.insert(this.bySource, from, edge)
	}

	/** Makes `edge` lead to `to` instead, keeping its place in the order. */
	setTarget(edge: E, to: string): void {
		this.take(this.byTarget, edge.to, edge)
		edge.to = to
		this.insert(this.byTarget, to, edge)
	}

	private insert(index: Map<string, E[]>, id: string, edge: E): void {
		const list = index.get(id)
		if (list === undefined) {
			index.set(id, [edge])
			return
		}
		const at = this.position.get(edge) ?? 0
		let k = list.length
		while (k > 0 && (this.position.get(list[k - 1] as E) ?? 0) > at) k--
		list.splice(k, 0, edge)
	}

	private take(index: Map<string, E[]>, id: string, edge: E): void {
		const list = index.get(id)
		const at = list?.indexOf(edge) ?? -1
		if (at >= 0) list?.splice(at, 1)
	}
}
