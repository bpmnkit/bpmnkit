import type { Model, Payload, PayloadView } from "./contract.js"

export const INDEX = "index"

export function viewOf(p: Payload, id: string): PayloadView | undefined {
	return p.views[id]
}

/** Nearest view up the hierarchy: the closest ancestor element that has a view, else `index`. */
export function parentView(p: Payload, id: string): string | undefined {
	if (id === INDEX) return undefined
	const el = p.model.elements[id]
	for (let cur = el?.parent; cur; cur = p.model.elements[cur]?.parent) {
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
	for (let cur: string | undefined = fqn; cur; cur = model.elements[cur]?.parent) {
		if (view.nodes.includes(cur)) return cur
	}
	return undefined
}

/** Best view to show an element: one that lists it, preferring its own parent's view. */
export function viewFor(p: Payload, fqn: string, current: string): string {
	if (p.views[current]?.nodes.includes(fqn)) return current
	const parent = p.model.elements[fqn]?.parent
	if (parent && p.views[parent]?.nodes.includes(fqn)) return parent
	const hits = Object.entries(p.views)
		.filter(([, v]) => v.nodes.includes(fqn))
		.sort((a, b) => a[1].nodes.length - b[1].nodes.length || a[0].localeCompare(b[0]))
	if (hits[0]) return hits[0][0]
	for (let cur = p.model.elements[fqn]?.parent; cur; cur = p.model.elements[cur]?.parent) {
		const v = viewFor(p, cur, current)
		if (p.views[v]?.nodes.includes(cur)) return v
	}
	return INDEX in p.views ? INDEX : (Object.keys(p.views)[0] ?? INDEX)
}
