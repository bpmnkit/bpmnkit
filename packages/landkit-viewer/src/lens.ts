import type { ImpactCase, Lens, Model, Payload } from "./contract.js"
import { OWNER_HUES } from "./contract.js"
import { resolveNode } from "./views.js"

const within = (id: string, root: string): boolean => id === root || id.startsWith(`${root}.`)

/** Features count for their parent at relation ends (design D15). */
function lift(model: Model, id: string): string {
	const el = model.elements[id]
	return el?.kind === "feature" && el.parent ? el.parent : id
}

/** Mirrors Rust `impact_set`: transitive dependents (hard, then soft through async), processes, teams. */
export function impactSet(model: Model, id: string): ImpactCase {
	const hard = new Set<string>()
	const soft = new Set<string>()
	const reached = new Map<string, boolean>() // element -> soft?
	const queue: [string, boolean][] = [[id, false]]
	while (queue.length) {
		const next = queue.shift()
		if (!next) break
		const [target, wasSoft] = next
		for (const r of model.relations) {
			if (r.from.startsWith("process:")) continue
			const to = lift(model, r.to)
			const from = lift(model, r.from)
			if (!within(to, target) || within(from, id)) continue
			const isSoft = wasSoft || r.async
			const seen = reached.get(from)
			if (seen === false || seen === isSoft) continue
			reached.set(from, isSoft)
			queue.push([from, isSoft])
		}
	}
	for (const [el, isSoft] of reached) (isSoft ? soft : hard).add(el)
	for (const el of hard) soft.delete(el)
	const affected = [id, ...hard, ...soft]
	const processes = Object.entries(model.processes)
		.filter(([, p]) => p.steps.some((s) => s.uses.some((u) => affected.some((a) => within(u, a)))))
		.map(([pid]) => pid)
	const teams = new Set<string>()
	for (const el of affected) {
		const o = model.elements[el]?.owner
		if (o) teams.add(o)
	}
	const sort = (s: Iterable<string>): string[] => [...s].sort()
	return {
		impact: id,
		hard: sort(hard),
		soft: sort(soft),
		processes: sort(processes),
		teams: sort(teams),
	}
}

/** Elements a process touches (step targets). */
export function processTargets(model: Model, pid: string): string[] {
	return [...new Set(model.processes[pid]?.steps.flatMap((s) => s.uses) ?? [])]
}

/** Steps in BPMN order when known, else source order. */
export function orderedSteps(
	model: Model,
	pid: string,
): { element: string; uses: string[]; label: string }[] {
	const steps = (model.processes[pid]?.steps ?? []).map((s, i) => ({ s, i }))
	steps.sort(
		(a, b) =>
			(a.s.order ?? Number.MAX_SAFE_INTEGER) - (b.s.order ?? Number.MAX_SAFE_INTEGER) || a.i - b.i,
	)
	return steps.map(({ s }) => ({ element: s.element, uses: s.uses, label: s.name ?? s.element }))
}

export interface LensResult {
	/** node id -> classes to add */
	classes: Map<string, string[]>
	/** nodes to dim; `null` = no lens dimming */
	dim: Set<string> | null
}

export function ownerHue(model: Model, owner: string): number {
	const i = Object.keys(model.teams).sort().indexOf(owner)
	return (i < 0 ? 0 : i) % OWNER_HUES
}

/** Pure: classes a lens puts on the visible nodes of a view. */
export function applyLens(
	p: Payload,
	viewId: string,
	lens: Lens | undefined,
	select: string | undefined,
	step: number,
): LensResult {
	const view = p.views[viewId]
	const out: LensResult = { classes: new Map(), dim: null }
	if (!lens || !view) return out
	const add = (n: string, c: string): void => {
		out.classes.set(n, [...(out.classes.get(n) ?? []), c])
	}
	const mark = (targets: string[], cls: string): Set<string> => {
		const lit = new Set<string>()
		for (const t of targets) {
			const n = resolveNode(view, p.model, t)
			if (n) {
				lit.add(n)
				add(n, cls)
			}
		}
		return lit
	}
	const dimExcept = (lit: Set<string>): void => {
		// Nothing lit (no non-live node, unknown tag or process): dimming all would blank the view.
		if (lit.size === 0) return
		out.dim = new Set(view.nodes.filter((n) => !lit.has(n)))
	}
	if (lens === "owner") {
		for (const n of view.nodes) {
			const o = p.model.elements[n]?.owner
			if (o) add(n, `lk-lens-hue-${ownerHue(p.model, o)}`)
		}
	} else if (lens === "status") {
		const lit = new Set(view.nodes.filter((n) => p.model.elements[n]?.status !== "live"))
		dimExcept(lit)
	} else if (lens === "impact") {
		if (select) {
			const r = impactSet(p.model, select)
			const lit = mark([select], "lk-selected")
			for (const n of mark(r.hard, "lk-lens-hard")) lit.add(n)
			for (const n of mark(r.soft, "lk-lens-soft")) lit.add(n)
			dimExcept(lit)
		}
	} else if (lens.startsWith("tag:")) {
		const tag = lens.slice(4)
		const ids = Object.entries(p.model.elements)
			.filter(([, e]) => e.tags.includes(tag))
			.map(([id]) => id)
		dimExcept(mark(ids, "lk-lens-hard"))
	} else if (lens.startsWith("process:")) {
		const pid = lens.slice(8)
		const steps = orderedSteps(p.model, pid)
		const lit = mark(processTargets(p.model, pid), "lk-lens-step")
		const cur = steps[step]
		if (cur) for (const n of mark(cur.uses, "lk-selected")) lit.add(n)
		dimExcept(lit)
	}
	return out
}
