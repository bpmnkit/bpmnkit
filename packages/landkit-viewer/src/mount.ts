import { buildChrome } from "./chrome.js"
import type { Lens, Payload } from "./contract.js"
import { renderDetails } from "./details.js"
import { h } from "./dom.js"
import { bindKeys } from "./keys.js"
import { applyLens, orderedSteps, ownerHue } from "./lens.js"
import { connectLive } from "./live.js"
import { createPan } from "./pan.js"
import { search } from "./search.js"
import { focusOf, neighbour } from "./select.js"
import { type State, type Store, createStore } from "./store.js"
import { formatHash, parseHash } from "./url.js"
import { INDEX, crumbs, parentView, resolveNode, viewFor } from "./views.js"

export interface Viewer {
	store: Store
	update(p: Payload): void
	destroy(): void
}

const STATE_CLS = [
	"lk-selected",
	"lk-dim",
	"lk-hover",
	"lk-lens-hard",
	"lk-lens-soft",
	"lk-lens-step",
	"lk-lens-secret",
	"lk-lens-uses",
	"lk-lens-store",
]
const HUE_RE = /^lk-lens-hue-\d$/

function theme0(): "light" | "dark" {
	try {
		const t = localStorage.getItem("bpmnkit-theme")
		if (t === "light" || t === "dark") return t
	} catch {
		// storage unavailable
	}
	return globalThis.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light"
}

/**
 * Lookups by user-controlled ids (`#select=constructor`) must not hit `Object.prototype`, so the
 * id-keyed maps become prototype-less copies.
 */
function sealed(p: Payload): Payload {
	return {
		...p,
		model: {
			...p.model,
			elements: Object.assign(Object.create(null), p.model.elements),
			processes: Object.assign(Object.create(null), p.model.processes),
			teams: Object.assign(Object.create(null), p.model.teams),
		},
		views: Object.assign(Object.create(null), p.views),
	}
}

export function mount(el: HTMLElement, initial: Payload): Viewer {
	let p = sealed(initial)
	el.classList.add("lkv")
	el.setAttribute("data-theme", theme0())
	const c = buildChrome(el)
	const home = (): string => (INDEX in p.views ? INDEX : (Object.keys(p.views)[0] ?? INDEX))
	const fromHash = parseHash(location.hash)
	const store = createStore({
		view: fromHash.view && p.views[fromHash.view] ? fromHash.view : home(),
		searchOpen: false,
		step: 0,
		...(fromHash.select ? { select: fromHash.select } : {}),
		...(fromHash.lens ? { lens: fromHash.lens } : {}),
	})
	let shownView = ""
	let hits: { id: string }[] = []
	let hitIdx = 0

	const syncUrl = (push: boolean): void => {
		const s = store.get()
		const hash = formatHash({
			view: s.view,
			...(s.select ? { select: s.select } : {}),
			...(s.lens ? { lens: s.lens } : {}),
		})
		if (hash === location.hash) return
		try {
			if (push) history.pushState(null, "", hash || location.pathname)
			else history.replaceState(null, "", hash || location.pathname)
		} catch {
			// file:// in some browsers
		}
	}
	const go = (patch: Partial<State>): void => {
		const viewChanged = patch.view !== undefined && patch.view !== store.get().view
		store.set(patch)
		syncUrl(viewChanged)
	}
	const pan = createPan(c.stage, c.canvas, () => {
		const v = c.canvas.querySelector("svg")
		return {
			w: Number(v?.getAttribute("width")) || 800,
			h: Number(v?.getAttribute("height")) || 600,
		}
	})

	const svgRoot = (): SVGSVGElement | null => c.canvas.querySelector("svg")
	const nodeEls = (): Element[] => [...c.canvas.querySelectorAll(".lk-node")]
	const edgeEls = (): Element[] => [...c.canvas.querySelectorAll(".lk-edge")]

	const renderCrumbs = (): void => {
		const chain = crumbs(p, store.get().view)
		c.crumbs.replaceChildren(
			...chain.map((x, i) => {
				const b = h("button", { type: "button", "data-view": x.id }, x.title)
				if (i === chain.length - 1) b.setAttribute("aria-current", "page")
				b.addEventListener("click", () => go({ view: x.id, select: undefined }))
				return b
			}),
		)
	}
	const renderSelects = (): void => {
		c.views.replaceChildren(
			...Object.entries(p.views)
				.sort(([a], [b]) => (a === INDEX ? -1 : b === INDEX ? 1 : a.localeCompare(b)))
				.map(([id, v]) => h("option", { value: id }, `${id} — ${v.title}`)),
		)
		const tags = [...new Set(Object.values(p.model.elements).flatMap((e) => e.tags))].sort()
		const opts: [string, string][] = [
			["", "lens: none"],
			["owner", "owner"],
			["status", "status"],
			["impact", "impact"],
			["secrets", "secrets"],
		]
		for (const t of tags) opts.push([`tag:${t}`, `tag: ${t}`])
		for (const [id, pr] of Object.entries(p.model.processes))
			opts.push([`process:${id}`, `process: ${pr.title}`])
		c.lens.replaceChildren(...opts.map(([v, l]) => h("option", { value: v }, l)))
	}

	const swapView = (): void => {
		const v = p.views[store.get().view]
		c.canvas.innerHTML = v?.svg ?? ""
		const svg = svgRoot()
		if (svg) svg.setAttribute("focusable", "false")
		shownView = store.get().view
		pan.fit()
	}

	const paint = (): void => {
		const s = store.get()
		const view = p.views[s.view]
		for (const g of [...nodeEls(), ...edgeEls()]) {
			for (const k of [...g.classList])
				if (STATE_CLS.includes(k) || HUE_RE.test(k)) g.classList.remove(k)
		}
		if (!view) return
		const lens = applyLens(p, s.view, s.lens, s.select, s.step)
		const focus =
			s.lens === "impact" || s.lens === "secrets" || s.lens?.startsWith("process:")
				? undefined
				: focusOf(p, s.view, s.select)
		const dimNode = new Set<string>(lens.dim ?? [])
		const sel = s.select ? resolveNode(view, p.model, s.select) : undefined
		for (const g of nodeEls()) {
			const id = g.getAttribute("data-id") ?? ""
			const compound = g.classList.contains("lk-compound")
			for (const k of lens.classes.get(id) ?? []) g.classList.add(k)
			if (sel === id && s.lens !== "impact") g.classList.add("lk-selected")
			const dim = (dimNode.has(id) || (focus && !focus.nodes.has(id))) && !compound
			if (dim) g.classList.add("lk-dim")
			g.setAttribute("aria-pressed", String(sel === id))
		}
		for (const g of edgeEls()) {
			const id = g.getAttribute("data-id") ?? ""
			const ends = [g.getAttribute("data-from") ?? "", g.getAttribute("data-to") ?? ""]
			const dim =
				(focus && !focus.edges.has(id)) || (lens.dim && ends.some((e) => lens.dim?.has(e)))
			if (dim) g.classList.add("lk-dim")
			if (s.hoverEdge === id) g.classList.add("lk-hover")
		}
		if (s.hoverEdge) {
			const e = view.edges.find((x) => x.id === s.hoverEdge)
			for (const n of nodeEls())
				if (e && (n.getAttribute("data-id") === e.from || n.getAttribute("data-id") === e.to))
					n.classList.add("lk-hover")
		}
	}

	const renderDetailsPanel = (): void => {
		const s = store.get()
		c.details.replaceChildren(
			renderDetails({
				p,
				...(s.select ? { select: s.select } : {}),
				...(s.lens ? { lens: s.lens } : {}),
				step: s.step,
				onSelect: (id) => go({ view: viewFor(p, id, s.view), select: id }),
				onStep: (i) => store.set({ step: i }),
				copy: (t) => void navigator.clipboard?.writeText(t).catch(() => {}),
			}),
		)
	}

	const renderTip = (): void => {
		const s = store.get()
		const e = s.hoverEdge ? p.views[s.view]?.edges.find((x) => x.id === s.hoverEdge) : undefined
		if (!e) {
			c.tip.setAttribute("hidden", "")
			return
		}
		const rels = e.rels
			.map((r) => p.model.relations.find((x) => x.id === r))
			.filter((r) => r !== undefined)
		const text = rels
			.map((r) => [r.label, r.tech, r.async ? "async" : ""].filter(Boolean).join(" · "))
			.join(" | ")
		c.tip.textContent = `${e.from} → ${e.to}${rels.length > 1 ? ` ×${rels.length}` : ""}${text ? `  ${text}` : ""}`
		c.tip.removeAttribute("hidden")
	}

	const renderStatus = (): void => {
		const errors = p.model.diagnostics.filter((d) => d.severity === "error").length
		c.status.textContent = `status: ${Object.keys(p.model.elements).length} elements · ${errors} errors`
	}

	const renderResults = (): void => {
		const s = store.get()
		if (!s.searchOpen || hits.length === 0) {
			c.results.setAttribute("hidden", "")
			return
		}
		c.results.removeAttribute("hidden")
		c.results.replaceChildren(
			...search(p.model, c.search.value).map((hit, i) => {
				const li = h(
					"li",
					{ role: "option", "data-id": hit.id, "aria-selected": String(i === hitIdx) },
					`${hit.id}  ${hit.title}`,
				)
				li.addEventListener("mousedown", (ev) => {
					ev.preventDefault()
					jump(hit.id)
				})
				return li
			}),
		)
	}
	const jump = (id: string): void => {
		store.set({ searchOpen: false })
		c.search.value = ""
		hits = []
		go({ view: viewFor(p, id, store.get().view), select: id })
		pan.fit()
	}

	const render = (): void => {
		const s = store.get()
		if (!p.views[s.view]) store.set({ view: home() })
		if (shownView !== store.get().view) swapView()
		c.lens.value = s.lens && [...c.lens.options].some((o) => o.value === s.lens) ? s.lens : ""
		c.views.value = store.get().view
		renderCrumbs()
		paint()
		renderDetailsPanel()
		renderTip()
		renderResults()
	}
	renderSelects()
	renderStatus()
	store.subscribe(render)
	render()

	// --- events ---
	const nodeOf = (t: EventTarget | null): Element | null =>
		t instanceof Element ? t.closest(".lk-node") : null
	c.canvas.addEventListener("click", (e) => {
		const n = nodeOf(e.target)
		if (n) go({ select: n.getAttribute("data-id") ?? undefined })
		else go({ select: undefined })
	})
	c.canvas.addEventListener("dblclick", (e) => {
		const drill = nodeOf(e.target)?.getAttribute("data-drill")
		if (drill && p.views[drill]) go({ view: drill, select: undefined })
	})
	c.canvas.addEventListener("keydown", (e) => {
		if (e.key !== "Enter") return
		const n = nodeOf(e.target)
		if (!n) return
		e.stopPropagation()
		const drill = n.getAttribute("data-drill")
		if (drill && p.views[drill]) go({ view: drill, select: undefined })
		else go({ select: n.getAttribute("data-id") ?? undefined })
	})
	c.canvas.addEventListener("mouseover", (e) => {
		const edge = e.target instanceof Element ? e.target.closest(".lk-edge") : null
		const id = edge?.getAttribute("data-id") ?? undefined
		if (id !== store.get().hoverEdge) store.set({ hoverEdge: id })
	})
	c.canvas.addEventListener("mouseleave", () => store.set({ hoverEdge: undefined }))
	c.views.addEventListener("change", () => go({ view: c.views.value, select: undefined }))
	c.lens.addEventListener("change", () =>
		go({ lens: (c.lens.value || undefined) as Lens | undefined, step: 0 }),
	)
	c.theme.addEventListener("click", () => {
		const next = el.getAttribute("data-theme") === "dark" ? "light" : "dark"
		el.setAttribute("data-theme", next)
		try {
			localStorage.setItem("bpmnkit-theme", next)
		} catch {
			// storage unavailable
		}
	})
	c.search.addEventListener("input", () => {
		hits = search(p.model, c.search.value)
		hitIdx = 0
		store.set({ searchOpen: c.search.value.trim() !== "" })
		renderResults()
	})
	c.search.addEventListener("keydown", (e) => {
		if (e.key === "ArrowDown" || e.key === "ArrowUp") {
			e.preventDefault()
			hitIdx = Math.max(0, Math.min(hits.length - 1, hitIdx + (e.key === "ArrowDown" ? 1 : -1)))
			renderResults()
		} else if (e.key === "Enter") {
			const hit = hits[hitIdx]
			if (hit) jump(hit.id)
		}
	})

	let came: { at: string; from: string } | undefined
	const moveSelect = (dir: "out" | "in"): void => {
		const s = store.get()
		const back = came && came.at === s.select ? came.from : undefined
		const next = neighbour(p, s.view, s.select, dir, back)
		if (!next) return
		came = s.select ? { at: next, from: s.select } : undefined
		go({ select: next })
		c.canvas.querySelector<HTMLElement>(`.lk-node[data-id="${CSS.escape(next)}"]`)?.focus()
	}
	const unbindKeys = bindKeys(el, {
		searchOpen: () => store.get().searchOpen,
		openSearch: () => c.search.focus(),
		closeSearch: () => {
			store.set({ searchOpen: false })
			c.search.blur()
		},
		hasSelect: () => store.get().select !== undefined,
		clearSelect: () => go({ select: undefined }),
		up: () => {
			const up = parentView(p, store.get().view)
			if (up) go({ view: up, select: undefined })
		},
		fit: () => pan.fit(),
		arrow: (k) => {
			const s = store.get()
			if (s.lens?.startsWith("process:")) {
				const n = orderedSteps(p.model, s.lens.slice(8)).length
				const d = k === "ArrowRight" || k === "ArrowDown" ? 1 : -1
				store.set({ step: Math.max(0, Math.min(n - 1, s.step + d)) })
			} else moveSelect(k === "ArrowRight" || k === "ArrowDown" ? "out" : "in")
		},
	})

	const onPop = (): void => {
		const u = parseHash(location.hash)
		store.set({
			view: u.view && p.views[u.view] ? u.view : home(),
			select: u.select,
			lens: u.lens,
		})
	}
	window.addEventListener("popstate", onPop)
	window.addEventListener("hashchange", onPop)

	const update = (next: Payload): void => {
		p = sealed(next)
		shownView = ""
		// Hits point into the old model; re-run the query so Enter never jumps to a vanished id.
		hits = c.search.value.trim() === "" ? [] : search(p.model, c.search.value)
		hitIdx = Math.min(hitIdx, Math.max(0, hits.length - 1))
		renderResults()
		renderSelects()
		renderStatus()
		render()
	}
	const stopLive = p.live ? connectLive(update) : () => {}

	return {
		store,
		update,
		destroy() {
			stopLive()
			unbindKeys()
			pan.destroy()
			window.removeEventListener("popstate", onPop)
			window.removeEventListener("hashchange", onPop)
			el.replaceChildren()
		},
	}
}

export { ownerHue }

/** Auto-mount on `#lk-app` + `#lk-data` (exported HTML and `serve`). */
export function autoMount(): Viewer | undefined {
	const app = document.getElementById("lk-app")
	const data = document.getElementById("lk-data")
	if (!app || !data?.textContent) return undefined
	return mount(app, JSON.parse(data.textContent) as Payload)
}
