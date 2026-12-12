import { h } from "./dom.js"

export interface Chrome {
	crumbs: HTMLElement
	search: HTMLInputElement
	results: HTMLElement
	lens: HTMLSelectElement
	theme: HTMLButtonElement
	stage: HTMLElement
	canvas: HTMLElement
	tip: HTMLElement
	details: HTMLElement
	views: HTMLSelectElement
	status: HTMLElement
}

/** Static page skeleton; mount fills it. */
export function buildChrome(root: HTMLElement): Chrome {
	const crumbs = h("nav", { class: "lkv-crumbs", "aria-label": "Breadcrumb" })
	const search = h("input", {
		class: "lkv-search",
		type: "search",
		placeholder: "search  /",
		"aria-label": "Search elements",
		autocomplete: "off",
	})
	const results = h("ul", {
		class: "lkv-results",
		role: "listbox",
		"aria-label": "Search results",
		hidden: "",
	})
	const lens = h("select", { class: "lkv-select", "aria-label": "Lens" })
	const theme = h(
		"button",
		{ class: "lkv-btn", type: "button", "aria-label": "Toggle theme" },
		"theme",
	)
	const header = h(
		"header",
		{ class: "lkv-top" },
		crumbs,
		h("div", { class: "lkv-searchbox" }, search, results),
		lens,
		theme,
	)
	const canvas = h("div", { class: "lkv-canvas" })
	const tip = h("div", { class: "lkv-tip", role: "status", hidden: "" })
	const stage = h("div", { class: "lkv-stage" }, canvas, tip)
	const details = h("aside", { class: "lkv-details", "aria-label": "Details" })
	const views = h("select", { class: "lkv-select", "aria-label": "Views" })
	const status = h("span", { class: "lkv-status" })
	const foot = h("footer", { class: "lkv-foot" }, views, status)
	root.replaceChildren(header, h("main", { class: "lkv-main" }, stage, details), foot)
	return { crumbs, search, results, lens, theme, stage, canvas, tip, details, views, status }
}
