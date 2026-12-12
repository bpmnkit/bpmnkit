import { readFileSync } from "node:fs"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import type { Model, Payload, PayloadEdge, PayloadView } from "../src/contract.js"

// happy-dom replaces the global URL, so resolve with node:path.
const here = dirname(fileURLToPath(import.meta.url))
const fixtures = `${resolve(here, "../../../crates/landkit-core/tests/fixtures")}/`
export const fixture = <T>(name: string): T =>
	JSON.parse(readFileSync(fixtures + name, "utf8")) as T

/** Minimal SVG following the §2.7 DOM contract; geometry is irrelevant to the viewer. */
function view(
	model: Model,
	id: string,
	nodes: string[],
	edges: [string, string][],
	drill: Record<string, string> = {},
): PayloadView {
	const ns = nodes
		.map((n, i) => {
			const el = model.elements[n]
			const kind = el?.kind ?? "system"
			const d = drill[n] ? ` data-drill="${drill[n]}"` : ""
			return `<g class="lk-node lk-kind-${kind} lk-status-${el?.status ?? "live"}" data-id="${n}" data-kind="${kind}" data-owner="${el?.owner ?? ""}"${d} tabindex="0" role="button" aria-label="${kind} ${el?.title ?? n}"><rect class="lk-shape" x="${i * 300}" y="0" width="240" height="120" rx="6"/><text class="lk-title">${el?.title ?? n}</text></g>`
		})
		.join("")
	const pe: PayloadEdge[] = edges.map(([from, to]) => ({
		id: `${from}=>${to}`,
		from,
		to,
		rels: [],
	}))
	const es = pe
		.map(
			(e) =>
				`<g class="lk-edge" data-id="${e.id}" data-from="${e.from}" data-to="${e.to}" data-count="1"><path class="lk-edge-line" d="M0 0 L1 1"/></g>`,
		)
		.join("")
	const svg = `<svg class="lk-view" data-view="${id}" viewBox="0 0 900 200" width="900" height="200" role="img" aria-label="${id}"><g class="lk-compounds"></g><g class="lk-edges">${es}</g><g class="lk-nodes">${ns}</g></svg>`
	return { title: id, svg, nodes, edges: pe }
}

/** `detailed` model with hand-built views (the real SVGs come from Rust). */
export function detailedPayload(live = false): Payload {
	const model = fixture<Model>("detailed.model.json")
	return {
		landkit: 1,
		live,
		model,
		views: {
			index: view(
				model,
				"index",
				["commerce", "wms", "psp", "backoffice"],
				[
					["commerce", "psp"],
					["wms", "commerce"],
				],
				{ commerce: "commerce" },
			),
			commerce: view(
				model,
				"commerce",
				["commerce.shop", "commerce.billing", "psp"],
				[["commerce.billing", "psp"]],
				{ "commerce.shop": "commerce.shop" },
			),
			"commerce.shop": view(
				model,
				"commerce.shop",
				["commerce.shop.api", "commerce.shop.db", "commerce.shop.events"],
				[
					["commerce.shop.api", "commerce.shop.db"],
					["commerce.shop.api", "commerce.shop.events"],
				],
			),
		},
	}
}

export const tick = (): Promise<void> => new Promise((r) => setTimeout(r, 0))
