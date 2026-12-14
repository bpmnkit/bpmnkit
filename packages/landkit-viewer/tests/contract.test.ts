// @vitest-environment node
import { readFileSync } from "node:fs"
import { fileURLToPath } from "node:url"
import { describe, expect, it } from "vitest"
import {
	DIRECTIONS,
	type Element,
	type ImpactCase,
	KINDS,
	ORIGINS,
	type Payload,
	SEVERITIES,
	STATUSES,
} from "../src/contract.js"

const fixtures = fileURLToPath(
	new URL("../../../crates/landkit-core/tests/fixtures/", import.meta.url),
)
const load = (name: string): unknown => JSON.parse(readFileSync(fixtures + name, "utf8"))

// The Rust side owns the bytes; these checks keep the TypeScript mirror from drifting.
const ELEMENT_KEYS: (keyof Element)[] = [
	"kind",
	"title",
	"children",
	"tags",
	"status",
	"external",
	"implicit",
	"job",
	"links",
	"meta",
	"src",
]

describe("contract", () => {
	const payload = load("sample-payload.json") as Payload

	it("sample payload has the Payload shape", () => {
		expect(payload.landkit).toBe(1)
		expect(typeof payload.live).toBe("boolean")
		const { model } = payload
		for (const el of Object.values(model.elements)) {
			for (const key of ELEMENT_KEYS) expect(el).toHaveProperty(key)
			expect(KINDS).toContain(el.kind)
			expect(STATUSES).toContain(el.status)
		}
		for (const view of Object.values(model.views)) expect(DIRECTIONS).toContain(view.direction)
		for (const [id, view] of Object.entries(payload.views)) {
			expect(view.svg).toContain(`data-view="${id}"`)
			for (const node of view.nodes) expect(model.elements[node]).toBeDefined()
			for (const edge of view.edges) expect(edge.rels.length).toBeGreaterThan(0)
		}
	})

	it("model fixtures use only known enum values", () => {
		for (const name of ["tiny.model.json", "mid.model.json", "detailed.model.json"]) {
			const model = load(name) as Payload["model"]
			for (const d of model.diagnostics) expect(SEVERITIES).toContain(d.severity)
			for (const p of Object.values(model.processes))
				for (const s of p.steps) expect(ORIGINS).toContain(s.origin)
		}
	})

	it("lens cases have the ImpactCase shape", () => {
		const cases = load("lens-cases.json") as ImpactCase[]
		expect(cases).toHaveLength(5)
		for (const c of cases)
			expect(Object.keys(c).sort()).toEqual(["hard", "impact", "processes", "soft", "teams"])
	})
})
