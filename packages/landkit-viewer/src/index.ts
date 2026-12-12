import { autoMount } from "./mount.js"

export * from "./contract.js"
export { mount, autoMount, type Viewer } from "./mount.js"
export { impactSet, applyLens } from "./lens.js"
export { search } from "./search.js"
export { parseHash, formatHash } from "./url.js"
export { CHROME_CSS } from "./style.js"

if (typeof document !== "undefined") {
	if (document.readyState === "loading")
		document.addEventListener("DOMContentLoaded", () => autoMount())
	else autoMount()
}
