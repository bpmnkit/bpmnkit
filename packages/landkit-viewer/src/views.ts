import type { Model, Payload, PayloadView } from "./contract.js"

export const INDEX = "index"

export function viewOf(p: Payload, id: string): PayloadView | undefined {
	return p.views[id]
}

/** Parent chain of `fqn` (excluding itself), stopping at a repeat so a cyclic payload cannot hang. */
function* ancestors(model: Model, fqn: string): Generator<string> {
	const seen = new Set<string>([fqn])
	for (
		let cur = model.elements[fqn]?.parent;
		cur && !seen.has(cur);
		cur = model.elements[cur]?.parent
	) {
		seen.add(cur)
		yield cur
	}
}

/** Nearest view up the hierarchy: the closest ancestor element that has a view, else `index`. */
export function parentView(p: Payload, id: string): string | undefined {
	if (id === INDEX) return undefined
	for (const cur of ancestors(p.model, id)) {
		if (p.views[cur]) return cur
	}
	return INDEX in p.views ? INDEX : undefined
}

/** Breadcrumb chain, root first, ending in `id`. */
export function crumbs(p: Payload, id: string): { id: string; title: string }[] {
	const out: { id: string; title: string }[] = []
	for (let cur: string | undefined = id; cur; cur = parentView(p, cur)) {
		out.unshift({ id: cur, title: p.views[cur]?.title ?? cur })
		if (out.length > 32) break
	}
	return out
}

/** Visible node that stands for `fqn` in a view: itself, else the longest visible ancestor. */
export function resolveNode(view: PayloadView, model: Model, fqn: string): string | undefined {
	if (view.nodes.includes(fqn)) return fqn
	for (const cur of ancestors(model, fqn)) {
		if (view.nodes.includes(cur)) return cur
	}
	return undefined
}

/** A view that lists `fqn` as a node: the current one, its parent's, else the smallest. */
function listing(p: Payload, fqn: string, current: string): string | undefined {
	if (p.views[current]?.nodes.includes(fqn)) return current
	const parent = p.model.elements[fqn]?.parent
	if (parent && p.views[parent]?.nodes.includes(fqn)) return parent
	return Object.entries(p.views)
		.filter(([, v]) => v.nodes.includes(fqn))
		.sort((a, b) => a[1].nodes.length - b[1].nodes.length || a[0].localeCompare(b[0]))[0]?.[0]
}

/** Best view to show an element: one that lists it, else one that lists its nearest listed ancestor. */
export function viewFor(p: Payload, fqn: string, current: string): string {
	const own = listing(p, fqn, current)
	if (own) return own
	for (const cur of ancestors(p.model, fqn)) {
		const v = listing(p, cur, current)
		if (v) return v
	}
	return INDEX in p.views ? INDEX : (Object.keys(p.views)[0] ?? INDEX)
}
