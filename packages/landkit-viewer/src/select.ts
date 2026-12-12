import type { Payload } from "./contract.js"
import { resolveNode } from "./views.js"

export interface Focus {
	nodes: Set<string>
	edges: Set<string>
}

/** Nodes and edges that stay lit while `select` is focused: itself, its edges and their ends. */
export function focusOf(p: Payload, viewId: string, select: string | undefined): Focus | undefined {
	const view = p.views[viewId]
	if (!select || !view) return undefined
	const node = resolveNode(view, p.model, select)
	if (!node) return undefined
	const nodes = new Set([node])
	const edges = new Set<string>()
	for (const e of view.edges) {
		if (e.from === node || e.to === node) {
			edges.add(e.id)
			nodes.add(e.from)
			nodes.add(e.to)
		}
	}
	return { nodes, edges }
}

/**
 * Next edge-neighbour of `select` (out = follows the arrow), stable by edge id. `back` is the node
 * the last arrow came from: pressing the opposite arrow returns there instead of the first edge.
 */
export function neighbour(
	p: Payload,
	viewId: string,
	select: string | undefined,
	dir: "out" | "in",
	back?: string,
): string | undefined {
	const view = p.views[viewId]
	if (!view) return undefined
	if (!select) return view.nodes[0]
	const node = resolveNode(view, p.model, select)
	if (!node) return view.nodes[0]
	const next = view.edges
		.filter((e) => (dir === "out" ? e.from === node : e.to === node))
		.map((e) => (dir === "out" ? e.to : e.from))
	return back !== undefined && next.includes(back) ? back : next[0]
}
