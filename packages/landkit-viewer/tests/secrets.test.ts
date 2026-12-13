import { afterEach, beforeEach, describe, expect, it } from "vitest"
import { KINDS, LENSES, type Payload, STATE_CLASSES } from "../src/contract.js"
import { renderDetails } from "../src/details.js"
import { applyLens } from "../src/lens.js"
import { mount } from "../src/mount.js"
import { parseHash } from "../src/url.js"
import { detailedPayload, fixture } from "./helpers.js"

const SECRET = "commerce.billing.stripe-key"
const SECRET2 = "commerce.shop.db-url"

/** Fixture secrets plus a BPMN-derived use, and the vault and secrets as view nodes. */
function withSecrets(): Payload {
	const p = detailedPayload()
	const m = p.model
	m.relations.push({
		id: `process:order-to-cash->${SECRET}`,
		from: "process:order-to-cash",
		to: SECRET,
		async: false,
		tags: [],
		derived: "order-to-cash",
		src: ["main.land", 2],
	})
	const proc = m.processes["order-to-cash"]
	if (!proc) throw new Error("fixture")
	proc.steps.push({ element: "Task_Charge", name: "Charge card", uses: [SECRET], origin: "bpmn" })
	const v = p.views.commerce
	if (!v) throw new Error("fixture")
	v.nodes.push("vault", SECRET, SECRET2)
	return p
}

describe("contract and url", () => {
	it("knows the secret kind, lens and state classes", () => {
		expect(KINDS).toContain("secret")
		expect(LENSES).toContain("secrets")
		for (const c of ["lk-lens-secret", "lk-lens-uses", "lk-lens-store"])
			expect(STATE_CLASSES).toContain(c)
	})
	it("parses lens=secrets", () => {
		expect(parseHash("#lens=secrets")).toEqual({ lens: "secrets" })
	})
})

describe("secrets lens", () => {
	const run = (select?: string) => applyLens(withSecrets(), "commerce", "secrets", select, 0)

	it("selected secret: secret, users and store; process users light nothing", () => {
		const r = run(SECRET)
		expect(r.classes.get(SECRET)).toEqual(["lk-lens-secret"])
		expect(r.classes.get("commerce.billing")).toEqual(["lk-lens-uses"])
		expect(r.classes.get("vault")).toEqual(["lk-lens-store"])
		expect([...(r.dim ?? [])].sort()).toEqual(["commerce.shop", SECRET2, "psp"])
	})

	it("selected user: the secrets it uses and declares, with their stores", () => {
		const r = run("commerce.billing")
		expect(r.classes.get(SECRET)).toEqual(["lk-lens-secret"])
		expect(r.classes.get("vault")).toEqual(["lk-lens-store"])
		expect(r.classes.get("commerce.billing")).toEqual(["lk-lens-uses"])
	})

	it("selected store: secrets stored in it", () => {
		const r = run("vault")
		expect(r.classes.get(SECRET)).toEqual(["lk-lens-secret"])
		expect(r.classes.get("vault")).toEqual(["lk-lens-store"])
	})

	it("no selection lights every secret node", () => {
		const r = run()
		expect(r.classes.get(SECRET)).toEqual(["lk-lens-secret"])
		expect(r.dim?.has("psp")).toBe(true)
		expect(r.dim?.has(SECRET)).toBe(false)
	})

	it("maps hidden secrets to the visible ancestor", () => {
		const r = applyLens(withSecrets(), "index", "secrets", SECRET, 0)
		expect(r.classes.get("commerce")?.sort()).toEqual(["lk-lens-secret", "lk-lens-uses"])
	})

	it("selection without secrets dims nothing", () => {
		const r = run("psp")
		expect(r.classes.size).toBe(0)
		expect(r.dim).toBeNull()
	})
})

describe("secrets details", () => {
	const ctx = (select: string) => ({
		p: withSecrets(),
		select,
		step: 0,
		onSelect: () => {},
		onStep: () => {},
		copy: () => {},
	})
	const text = (select: string): string => renderDetails(ctx(select)).textContent ?? ""

	it("secret: env, store, path, create, rotate, owner, users and steps", () => {
		const root = renderDetails(ctx(SECRET))
		const h3 = [...root.querySelectorAll("h3")].map((h) => h.textContent)
		expect(h3).toContain("Secrets")
		const t = root.textContent ?? ""
		for (const s of [
			"STRIPE_API_KEY",
			"kv/billing/stripe",
			"Stripe dashboard",
			"90d",
			"commerce.billing.charge",
			"Charge card",
		])
			expect(t).toContain(s)
		expect(root.querySelector('[data-go="vault"]')).not.toBeNull()
		expect(root.querySelector('[data-go="commerce.billing.charge"]')).not.toBeNull()
		expect(t).toContain("order-to-cash")
	})

	it("element: declared secrets and, for a store, stored ones", () => {
		expect(text("commerce")).toContain("Stripe API key")
		expect(text("commerce")).toContain("STRIPE_API_KEY")
		const vault = text("vault")
		expect(vault).toContain("Stripe API key")
		expect(vault).toContain("Orders DB URL")
		expect(text("commerce.shop")).not.toContain("Stripe API key")
	})

	it("omits the section when empty", () => {
		const h3 = [...renderDetails(ctx("psp")).querySelectorAll("h3")].map((h) => h.textContent)
		expect(h3).not.toContain("Secrets")
	})
})

describe("secrets lens in the page", () => {
	let host: HTMLElement
	let viewer: ReturnType<typeof mount> | undefined
	beforeEach(() => {
		location.hash = ""
		document.body.innerHTML = '<div id="lk-app"></div>'
		host = document.getElementById("lk-app") as HTMLElement
	})
	afterEach(() => viewer?.destroy())

	it("is in the picker and clears stale state classes", () => {
		viewer = mount(host, withSecrets())
		const opts = [...host.querySelectorAll(".lkv-select option")].map((o) =>
			o.getAttribute("value"),
		)
		expect(opts).toContain("secrets")
		viewer.store.set({ view: "commerce", lens: "secrets", select: SECRET })
		const n = (id: string) => host.querySelector(`.lk-node[data-id="${id}"]`)
		expect(n("commerce.billing")?.classList.contains("lk-lens-uses")).toBe(true)
		viewer.store.set({ lens: undefined })
		expect(n("commerce.billing")?.classList.contains("lk-lens-uses")).toBe(false)
	})
})

describe("credentials", () => {
	afterEach(() => {
		document.body.innerHTML = ""
	})

	// leak-payload.json is landkit's export of a landscape with a fake key in titles, labels and
	// values; the viewer renders the payload as is, so it must show only the mask.
	it("renders the masked payload of a leaky landscape, never the value", () => {
		location.hash = ""
		document.body.innerHTML = '<div id="lk-app"></div>'
		const host = document.getElementById("lk-app") as HTMLElement
		const p = fixture<Payload>("leak-payload.json")
		const viewer = mount(host, p)
		const seen: string[] = []
		for (const view of Object.keys(p.views)) {
			viewer.store.set({ view, select: undefined, lens: undefined })
			for (const id of [...Object.keys(p.model.elements), ...p.model.relations.map((r) => r.id)]) {
				viewer.store.set({ select: id })
				seen.push(host.innerHTML)
			}
			viewer.store.set({ lens: "secrets" })
			seen.push(host.innerHTML)
		}
		viewer.destroy()
		const all = seen.join("\n")
		expect(all).toContain("REDACTED")
		expect(all).not.toContain("sk_live_")
		expect(all).not.toContain("FAKEFAKE")
	})
})
