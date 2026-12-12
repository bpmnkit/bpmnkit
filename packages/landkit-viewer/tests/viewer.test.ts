import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { ImpactCase, Payload } from "../src/contract.js"
import { applyLens, impactSet } from "../src/lens.js"
import { mount } from "../src/mount.js"
import { search } from "../src/search.js"
import { formatHash, parseHash } from "../src/url.js"
import { crumbs, parentView, viewFor } from "../src/views.js"
import { detailedPayload, fixture, tick } from "./helpers.js"

let host: HTMLElement
let viewer: ReturnType<typeof mount> | undefined
beforeEach(() => {
	location.hash = ""
	document.body.innerHTML = '<div id="lk-app"></div>'
	host = document.getElementById("lk-app") as HTMLElement
})
afterEach(() => {
	viewer?.destroy()
	viewer = undefined
	vi.unstubAllGlobals()
})

const node = (id: string): Element => host.querySelector(`.lk-node[data-id="${id}"]`) as Element
const click = (el: Element): void =>
	void el.dispatchEvent(new MouseEvent("click", { bubbles: true }))
const key = (el: Element | Window, k: string, init: KeyboardEventInit = {}): void =>
	void el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, ...init }))
const up = (): void => key(host.querySelector(".lk-node") as Element, "Escape")
const open = (p: Payload = detailedPayload()): void => {
	viewer = mount(host, p)
}

describe("mount and select", () => {
	it("renders the index view from the sample payload", () => {
		open(fixture<Payload>("sample-payload.json"))
		expect(host.querySelector("svg.lk-view")?.getAttribute("data-view")).toBe("index")
		expect(host.querySelectorAll(".lk-node").length).toBe(3)
	})

	it("click selects and dims unrelated nodes and edges", () => {
		open()
		click(node("psp"))
		expect(node("psp").classList.contains("lk-selected")).toBe(true)
		expect(node("commerce").classList.contains("lk-dim")).toBe(false)
		expect(node("wms").classList.contains("lk-dim")).toBe(true)
		expect(
			host.querySelector('.lk-edge[data-id="wms=>commerce"]')?.classList.contains("lk-dim"),
		).toBe(true)
		expect(
			host.querySelector('.lk-edge[data-id="commerce=>psp"]')?.classList.contains("lk-dim"),
		).toBe(false)
		click(host.querySelector(".lkv-canvas") as Element)
		expect(host.querySelectorAll(".lk-dim").length).toBe(0)
	})

	it("hovering an edge highlights it and both ends", () => {
		open()
		host
			.querySelector(".lk-edge-line")
			?.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }))
		expect(host.querySelectorAll(".lk-hover").length).toBe(3)
	})
})

describe("navigation", () => {
	it("double-click and Enter drill, push history, breadcrumb, Esc goes up", () => {
		open()
		const before = history.length
		node("commerce").dispatchEvent(new MouseEvent("dblclick", { bubbles: true }))
		expect(host.querySelector("svg")?.getAttribute("data-view")).toBe("commerce")
		expect(location.hash).toBe("#view=commerce")
		expect(history.length).toBe(before + 1)
		key(node("commerce.shop"), "Enter")
		expect(host.querySelector("svg")?.getAttribute("data-view")).toBe("commerce.shop")
		const labels = [...host.querySelectorAll(".lkv-crumbs button")].map((b) =>
			b.getAttribute("data-view"),
		)
		expect(labels).toEqual(["index", "commerce", "commerce.shop"])
		up()
		expect(host.querySelector("svg")?.getAttribute("data-view")).toBe("commerce")
		up()
		expect(host.querySelector("svg")?.getAttribute("data-view")).toBe("index")
	})

	it("Enter on a node without drill selects it", () => {
		open()
		key(node("psp"), "Enter")
		expect(viewer?.store.get().select).toBe("psp")
	})

	it("breadcrumb click navigates", () => {
		open()
		node("commerce").dispatchEvent(new MouseEvent("dblclick", { bubbles: true }))
		;(host.querySelector('.lkv-crumbs [data-view="index"]') as HTMLElement).click()
		expect(host.querySelector("svg")?.getAttribute("data-view")).toBe("index")
	})

	it("crumbs chain follows element ancestry", () => {
		expect(crumbs(detailedPayload(), "commerce.shop").map((c) => c.id)).toEqual([
			"index",
			"commerce",
			"commerce.shop",
		])
	})

	it("URL round-trip: view, select, lens", () => {
		const s = { view: "commerce.shop", select: "commerce.shop.db", lens: "tag:pci" } as const
		expect(parseHash(formatHash(s))).toEqual(s)
		expect(parseHash("#lens=bogus&view=x")).toEqual({ view: "x" })
		location.hash = formatHash({ view: "commerce", select: "psp", lens: "owner" })
		open()
		expect(viewer?.store.get()).toMatchObject({ view: "commerce", select: "psp", lens: "owner" })
		click(node("commerce.billing"))
		expect(location.hash).toBe("#view=commerce&select=commerce.billing&lens=owner")
	})
})

describe("search", () => {
	it("ranks id > title > tag > tech", () => {
		const m = detailedPayload().model
		const r = search(m, "shop")
		expect(r[0]?.id).toBe("commerce.shop")
		expect(r.map((x) => x.rank)).toEqual([...r.map((x) => x.rank)].sort())
		expect(search(m, "rust")[0]?.id).toBe("commerce.shop.api") // tech
		expect(search(m, "pci")[0]?.id).toBe("commerce.shop") // tag
		const byTitle = search(m, "warehouse")
		expect(byTitle[0]).toMatchObject({ id: "wms", rank: 1 })
		expect(search(m, "")).toEqual([])
	})

	it("jumps to the best view and selects", () => {
		open()
		const input = host.querySelector(".lkv-search") as HTMLInputElement
		// The listener is on the viewer root: a window-level event never reaches it.
		key(node("commerce"), "/")
		expect(document.activeElement).toBe(input)
		input.value = "orders db"
		input.dispatchEvent(new Event("input", { bubbles: true }))
		expect(host.querySelectorAll(".lkv-results li").length).toBeGreaterThan(0)
		key(input, "Enter")
		expect(host.querySelector("svg")?.getAttribute("data-view")).toBe("commerce.shop")
		expect(viewer?.store.get().select).toBe("commerce.shop.db")
	})
})

describe("search shortcut", () => {
	it("'/' focuses the search input, is prevented, and typing then filters", () => {
		open()
		document.body.focus()
		const input = host.querySelector(".lkv-search") as HTMLInputElement
		expect(document.activeElement).not.toBe(input)
		const e = new KeyboardEvent("keydown", { key: "/", bubbles: true, cancelable: true })
		node("commerce").dispatchEvent(e)
		expect(e.defaultPrevented).toBe(true)
		expect(document.activeElement).toBe(input)
		expect(host.querySelectorAll(".lkv-results li").length).toBe(0)
		input.value = "warehouse"
		input.dispatchEvent(new Event("input", { bubbles: true }))
		const items = [...host.querySelectorAll(".lkv-results li")]
		expect(items.length).toBeGreaterThan(0)
		expect(items.length).toBeLessThan(Object.keys(detailedPayload().model.elements).length)
		expect(items[0]?.textContent).toContain("Warehouse")
	})

	it("'/' typed inside the search field is left alone", () => {
		open()
		const input = host.querySelector(".lkv-search") as HTMLInputElement
		input.focus()
		const e = new KeyboardEvent("keydown", { key: "/", bubbles: true, cancelable: true })
		input.dispatchEvent(e)
		expect(e.defaultPrevented).toBe(false)
	})
})

describe("lenses", () => {
	const classesOf = (lens: string, select?: string, step = 0): Map<string, string[]> =>
		applyLens(detailedPayload(), "index", lens as never, select, step).classes

	it("owner lens: one hue per team", () => {
		const c = classesOf("owner")
		expect(c.get("wms")).toEqual(["lk-lens-hue-0"]) // logistics sorts first
		expect(c.get("psp")).toEqual(["lk-lens-hue-1"])
		expect(c.has("backoffice")).toBe(false)
	})

	it("status lens dims live nodes", () => {
		const r = applyLens(detailedPayload(), "index", "status", undefined, 0)
		expect([...(r.dim ?? [])].sort()).toEqual(["backoffice", "commerce", "psp"])
	})

	it("a lens that lights nothing dims nothing", () => {
		const p = detailedPayload()
		for (const e of Object.values(p.model.elements)) e.status = "live"
		expect(applyLens(p, "index", "status", undefined, 0).dim).toBeNull()
		expect(applyLens(p, "index", "tag:nope", undefined, 0).dim).toBeNull()
		expect(applyLens(p, "index", "process:ghost", undefined, 0).dim).toBeNull()
	})

	it("tag lens lights the tag's nodes through collapsed ancestors", () => {
		const r = applyLens(detailedPayload(), "index", "tag:pci", undefined, 0)
		expect(r.classes.get("commerce")).toEqual(["lk-lens-hard"])
		expect(r.dim && [...r.dim].sort()).toEqual(["backoffice", "psp", "wms"])
	})

	it("impact lens marks hard and soft", () => {
		const r = applyLens(detailedPayload(), "index", "impact", "psp", 0)
		expect(r.classes.get("psp")).toEqual(["lk-selected"])
		expect(r.classes.get("commerce")).toEqual(["lk-lens-hard"])
		const events = applyLens(
			detailedPayload(),
			"commerce.shop",
			"impact",
			"commerce.shop.events",
			0,
		)
		expect(events.classes.get("commerce.shop.events")).toEqual(["lk-selected"])
	})

	it("impact lens equals every lens-cases.json case", () => {
		const model = detailedPayload().model
		for (const c of fixture<ImpactCase[]>("lens-cases.json")) {
			expect(impactSet(model, c.impact), c.impact).toEqual(c)
		}
	})

	it("process lens: touched nodes lit, arrow keys walk the steps", () => {
		open()
		viewer?.store.set({ lens: "process:order-to-cash" })
		expect(node("commerce").classList.contains("lk-lens-step")).toBe(true)
		expect(node("wms").classList.contains("lk-lens-step")).toBe(true)
		expect(node("psp").classList.contains("lk-dim")).toBe(true)
		key(node("commerce"), "ArrowRight")
		expect(viewer?.store.get().step).toBe(1)
		expect(node("backoffice").classList.contains("lk-selected")).toBe(true)
		key(node("commerce"), "ArrowLeft")
		key(node("commerce"), "ArrowLeft")
		expect(viewer?.store.get().step).toBe(0)
		const cur = host.querySelector('.lkv-steps [aria-current="step"]')
		expect(cur?.textContent).toBe("Task_PlaceOrder")
	})
})

describe("details and keys", () => {
	it("panel has headings, relations and the copyable command", () => {
		open()
		document.body.focus()
		click(node("commerce"))
		const panel = host.querySelector(".lkv-details") as HTMLElement
		expect(panel.querySelector("h2")?.textContent).toBe("Commerce")
		expect(panel.querySelectorAll("h3").length).toBeGreaterThan(0)
		expect(panel.textContent).toContain("landkit describe commerce")
		const writeText = vi.fn(() => Promise.resolve())
		vi.stubGlobal("navigator", { clipboard: { writeText } })
		;(panel.querySelector("[data-copy]") as HTMLElement).click()
		expect(writeText).toHaveBeenCalledWith("landkit describe commerce")
	})

	it("landscape summary counts with singular and plural nouns", () => {
		open()
		const stats = [...host.querySelectorAll(".lkv-stats span")].map((s) => s.textContent)
		expect(stats).toEqual(["14 elements", "1 process", "2 teams", "0 errors"])
	})

	it("shop details list features, processes and source", () => {
		open()
		viewer?.store.set({ select: "commerce.shop.api" })
		const t = host.querySelector(".lkv-details")?.textContent ?? ""
		expect(t).toContain("Place order")
		expect(t).toContain("Order to cash: Task_PlaceOrder")
		expect(t).toMatch(/main\.land:\d+/)
		expect(t).toContain("Relations out")
	})

	it("arrow keys move along edges and back", () => {
		open()
		click(node("wms"))
		key(node("wms"), "ArrowRight")
		expect(viewer?.store.get().select).toBe("commerce")
		key(node("commerce"), "ArrowRight")
		expect(viewer?.store.get().select).toBe("psp")
		key(node("psp"), "ArrowLeft")
		expect(viewer?.store.get().select).toBe("commerce")
	})

	it("the opposite arrow returns to where the last one came from", () => {
		const p = detailedPayload()
		// A second dependent of psp, listed first: plain "first neighbour" would pick it.
		p.views.index?.edges.unshift({ id: "backoffice=>psp", from: "backoffice", to: "psp", rels: [] })
		open(p)
		click(node("commerce"))
		key(node("commerce"), "ArrowRight")
		expect(viewer?.store.get().select).toBe("psp")
		key(node("psp"), "ArrowLeft")
		expect(viewer?.store.get().select).toBe("commerce")
	})

	it("Esc in a field other than search leaves selection and view alone", () => {
		open()
		click(node("commerce"))
		const f = document.createElement("input")
		host.append(f)
		key(f, "Escape")
		expect(viewer?.store.get().select).toBe("commerce")
	})

	it("Esc clears the selection before going up", () => {
		open()
		click(node("commerce"))
		up()
		expect(viewer?.store.get().select).toBeUndefined()
	})

	it("a11y: nodes focusable, aside labelled", () => {
		open()
		for (const n of host.querySelectorAll(".lk-node")) expect(n.getAttribute("tabindex")).toBe("0")
		expect(host.querySelector("aside")?.getAttribute("aria-label")).toBe("Details")
		expect(host.querySelector("nav")?.getAttribute("aria-label")).toBe("Breadcrumb")
	})
})

describe("live", () => {
	it("refetches on reload and keeps state", async () => {
		const listeners: Record<string, () => void> = {}
		class FakeEs {
			constructor(public url: string) {}
			addEventListener(t: string, f: () => void): void {
				listeners[t] = f
			}
			close(): void {}
		}
		vi.stubGlobal("EventSource", FakeEs)
		const next = detailedPayload(true)
		const psp = next.model.elements.psp
		if (psp) psp.title = "PSP renamed"
		vi.stubGlobal(
			"fetch",
			vi.fn(() => Promise.resolve({ json: () => Promise.resolve(next) })),
		)
		open(detailedPayload(true))
		click(node("psp"))
		listeners.reload?.()
		await tick()
		await tick()
		expect(fetch).toHaveBeenCalledWith("/data.json", expect.anything())
		expect(viewer?.store.get().select).toBe("psp")
		expect(host.querySelector(".lkv-details h2")?.textContent).toBe("PSP renamed")
	})

	it("ignores a stale response that arrives after a newer one", async () => {
		const listeners: Record<string, () => void> = {}
		class FakeEs {
			constructor(public url: string) {}
			addEventListener(t: string, f: () => void): void {
				listeners[t] = f
			}
			close(): void {}
		}
		vi.stubGlobal("EventSource", FakeEs)
		const stale = detailedPayload(true)
		const fresh = detailedPayload(true)
		const sp = stale.model.elements.psp
		const fp = fresh.model.elements.psp
		if (sp) sp.title = "STALE"
		if (fp) fp.title = "FRESH"
		const resolvers: Array<(v: unknown) => void> = []
		vi.stubGlobal(
			"fetch",
			vi.fn(
				() =>
					new Promise((res) => {
						resolvers.push(res)
					}),
			),
		)
		open(detailedPayload(true))
		click(node("psp"))
		listeners.reload?.()
		listeners.reload?.()
		resolvers[1]?.({ json: () => Promise.resolve(fresh) })
		await tick()
		await tick()
		resolvers[0]?.({ json: () => Promise.resolve(stale) })
		await tick()
		await tick()
		expect(host.querySelector(".lkv-details h2")?.textContent).toBe("FRESH")
	})

	it("ids that name Object.prototype members do not crash the viewer", () => {
		for (const bad of ["constructor", "__proto__", "toString"]) {
			location.hash = `#view=${bad}&select=${bad}`
			open()
			expect(host.querySelector(".lk-node")).not.toBeNull()
			viewer?.destroy()
			viewer = undefined
			document.body.innerHTML = '<div id="lk-app"></div>'
			host = document.getElementById("lk-app") as HTMLElement
		}
	})

	it("process lens ids that name Object.prototype members show no process panel", () => {
		location.hash = "#lens=process:constructor"
		open()
		expect(host.querySelector(".lkv-steps")).toBeNull()
	})

	it("live updates refresh search hits so Enter cannot jump to a removed element", () => {
		open()
		const input = host.querySelector(".lkv-search") as HTMLInputElement
		input.value = "orders db"
		input.dispatchEvent(new Event("input", { bubbles: true }))
		const next = detailedPayload()
		next.model.elements = Object.fromEntries(
			Object.entries(next.model.elements).filter(([k]) => k !== "commerce.shop.db"),
		)
		viewer?.update(next)
		key(input, "Enter")
		expect(viewer?.store.get().select).not.toBe("commerce.shop.db")
	})
})

describe("cyclic parent chains", () => {
	// A hostile or corrupt payload must not hang the tab.
	const cyclic = (): Payload => {
		const p = detailedPayload()
		const base = p.model.elements.commerce
		if (!base) throw new Error("fixture")
		p.model.elements.cyc_a = { ...base, parent: "cyc_b" }
		p.model.elements.cyc_b = { ...base, parent: "cyc_a" }
		return p
	}

	it("parentView terminates on a 2-cycle", () => {
		expect(parentView(cyclic(), "cyc_a")).toBe("index")
	})

	it("viewFor terminates on a 2-cycle", () => {
		expect(viewFor(cyclic(), "cyc_a", "index")).toBe("index")
	})

	it("crumbs terminates on a 2-cycle", () => {
		expect(crumbs(cyclic(), "cyc_a").length).toBeLessThanOrEqual(33)
	})
})
