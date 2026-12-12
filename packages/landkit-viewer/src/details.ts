import type { Payload } from "./contract.js"
import { h } from "./dom.js"
import { orderedSteps } from "./lens.js"

export interface DetailsCtx {
	p: Payload
	select?: string
	lens?: string
	step: number
	onSelect(id: string): void
	onStep(i: number): void
	copy(text: string): void
}

const within = (id: string, root: string): boolean => id === root || id.startsWith(`${root}.`)

function list(items: Node[]): HTMLElement {
	return h("ul", { class: "lkv-list" }, ...items.map((n) => h("li", {}, n)))
}

function link(ctx: DetailsCtx, id: string, label = id): HTMLElement {
	const b = h("button", { class: "lkv-link", type: "button", "data-go": id }, label)
	b.addEventListener("click", () => ctx.onSelect(id))
	return b
}

function section(title: string, body: Node): HTMLElement {
	return h("section", {}, h("h3", {}, title), body)
}

const count = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`

export function commandFor(id: string): string {
	return `landkit describe ${id}`
}

export function renderDetails(ctx: DetailsCtx): HTMLElement {
	const { p } = ctx
	const root = h("div", { class: "lkv-details-body" })
	const proc = ctx.lens?.startsWith("process:") ? ctx.lens.slice(8) : undefined
	if (proc && p.model.processes[proc]) {
		const pr = p.model.processes[proc]
		root.append(h("h2", {}, pr.title), h("p", { class: "lkv-meta" }, `process · ${proc}`))
		const steps = orderedSteps(p.model, proc)
		const ol = h("ol", { class: "lkv-steps" })
		steps.forEach((s, i) => {
			const b = h("button", { class: "lkv-link", type: "button", "data-step": String(i) }, s.label)
			if (i === ctx.step) b.setAttribute("aria-current", "step")
			b.addEventListener("click", () => ctx.onStep(i))
			ol.append(h("li", {}, b, h("span", { class: "lkv-meta" }, ` → ${s.uses.join(", ") || "—"}`)))
		})
		root.append(section("Steps", ol))
		return root
	}
	const id = ctx.select
	const el = id ? p.model.elements[id] : undefined
	if (!id || !el) {
		const m = p.model
		const errors = m.diagnostics.filter((d) => d.severity === "error").length
		root.append(
			h("h2", {}, m.landscape.title ?? "Landscape"),
			h(
				"p",
				{ class: "lkv-meta lkv-stats" },
				...[
					count(Object.keys(m.elements).length, "element"),
					count(Object.keys(m.processes).length, "process", "processes"),
					count(Object.keys(m.teams).length, "team"),
					count(errors, "error"),
				].map((t) => h("span", {}, t)),
			),
			h("p", { class: "lkv-hint" }, "Select a node to see its details."),
		)
		return root
	}
	root.append(h("h2", {}, el.title), h("p", { class: "lkv-meta" }, `${el.kind} · ${id}`))
	const props = h("dl", { class: "lkv-props" })
	const row = (k: string, v: string | undefined): void => {
		if (v) props.append(h("dt", {}, k), h("dd", {}, v))
	}
	row("status", el.status + (el.external ? " · external" : ""))
	row("tech", el.tech)
	row(
		"owner",
		el.owner
			? `${p.model.teams[el.owner]?.title ?? el.owner}${el.ownerFrom ? ` (from ${el.ownerFrom})` : ""}`
			: undefined,
	)
	row("tags", el.tags.join(", "))
	row("job", el.job.join(", "))
	row("repo", el.repo)
	row("source", `${el.src[0]}:${el.src[1]}`)
	root.append(props)
	if (el.desc) root.append(h("p", { class: "lkv-desc" }, el.desc))
	const features = el.children.filter((c) => p.model.elements[c]?.kind === "feature")
	if (features.length)
		root.append(
			section("Features", list(features.map((f) => link(ctx, f, p.model.elements[f]?.title ?? f)))),
		)
	const out = p.model.relations.filter((r) => within(r.from, id))
	const inn = p.model.relations.filter((r) => within(r.to, id) && !within(r.from, id))
	const rel = (r: (typeof out)[number], dir: "out" | "in"): Node => {
		const other = dir === "out" ? r.to : r.from
		return h(
			"span",
			{},
			dir === "out" ? "→ " : "← ",
			link(ctx, other),
			r.label ? ` ${r.label}` : "",
			r.async ? " (async)" : "",
		)
	}
	if (out.length) root.append(section("Relations out", list(out.map((r) => rel(r, "out")))))
	if (inn.length) root.append(section("Relations in", list(inn.map((r) => rel(r, "in")))))
	const procs = Object.entries(p.model.processes).flatMap(([pid, pr]) =>
		pr.steps
			.filter((s) => s.uses.some((u) => within(u, id)))
			.map((s) => `${pr.title}: ${s.name ?? s.element}`),
	)
	if (procs.length) root.append(section("Processes", list(procs.map((t) => h("span", {}, t)))))
	if (el.links.length) root.append(section("Links", list(el.links.map((l) => h("span", {}, l)))))
	const cmd = commandFor(id)
	const btn = h("button", { class: "lkv-btn", type: "button", "data-copy": cmd }, "Copy")
	btn.addEventListener("click", () => ctx.copy(cmd))
	root.append(section("Command", h("div", { class: "lkv-cmd" }, h("code", {}, cmd), btn)))
	return root
}
