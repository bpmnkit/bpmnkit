import { isWebUrl, parseUrl } from "./url.js"

/** Elements that are rebuilt; any other element is replaced by its children. */
const ALLOWED = new Set(
	"a abbr b blockquote br caption code col colgroup dd details div dl dt em figcaption figure h1 h2 h3 h4 h5 h6 hr i img kbd label li mark ol p pre s small span strong sub summary sup table tbody td tfoot th thead tr u ul".split(
		" ",
	),
)

/** Elements removed together with everything inside them. */
const DROPPED = new Set(
	"applet base button embed form frame frameset iframe input link math meta noembed noframes noscript object script style svg template title xmp".split(
		" ",
	),
)

// No `class`: the host's stylesheets include overlays, which a class name alone would apply.
const ATTRIBUTES = new Set(["alt", "colspan", "dir", "height", "lang", "role", "rowspan"])
ATTRIBUTES.add("title").add("width")

// No positioning, stacking or transforms: content must not cover the host's UI.
const STYLE_PROPERTY =
	/^(color|background-color|display|width|height|max-width|max-height|line-height|vertical-align|list-style-type|font(-[a-z]+)*|text(-[a-z]+)+|margin(-[a-z]+)*|padding(-[a-z]+)*|border(-[a-z]+)*)$/
const STYLE_VALUE_BLOCKED = /url\(|image-set\(|expression|\\/i
/** Negative offsets move content over its surroundings; any function can compute one. */
const OFFSET_BLOCKED = /-\.?\d|\(/
const DISPLAY_VALUE = /^(block|inline|inline-block|flex|inline-flex|grid|table|list-item|none)$/i

function sanitizeStyle(style: string): string {
	const kept: string[] = []
	for (const declaration of style.split(";")) {
		const colon = declaration.indexOf(":")
		if (colon < 0) continue
		const property = declaration.slice(0, colon).trim().toLowerCase()
		const value = declaration.slice(colon + 1).trim()
		if (!value || !STYLE_PROPERTY.test(property) || STYLE_VALUE_BLOCKED.test(value)) continue
		if (property === "display" && !DISPLAY_VALUE.test(value)) continue
		if (/^(margin|text-indent)/.test(property) && OFFSET_BLOCKED.test(value)) continue
		kept.push(`${property}: ${value}`)
	}
	return kept.join("; ")
}

function isLinkUrl(value: string): boolean {
	const protocol = parseUrl(value)?.protocol
	return isWebUrl(value) || protocol === "mailto:" || protocol === "tel:"
}

function isImageUrl(value: string): boolean {
	const url = parseUrl(value)
	return isWebUrl(value) || (url?.protocol === "data:" && url.pathname.startsWith("image/"))
}

function rebuild(source: Element, tag: string): HTMLElement {
	const el = document.createElement(tag)
	for (const { name, value } of Array.from(source.attributes)) {
		if (
			ATTRIBUTES.has(name) ||
			name.startsWith("aria-") ||
			(name === "open" && tag === "details") ||
			(name === "target" && tag === "a") ||
			(name === "href" && tag === "a" && isLinkUrl(value)) ||
			(name === "src" && tag === "img" && isImageUrl(value))
		) {
			el.setAttribute(name, value)
		} else if (name === "style") {
			const style = sanitizeStyle(value)
			if (style) el.setAttribute("style", style)
		}
	}
	if (el.hasAttribute("target")) el.setAttribute("rel", "noopener noreferrer")
	return el
}

/**
 * Turns untrusted HTML into fresh DOM nodes that hold only formatting and
 * structure. The markup is parsed inside a `<template>`, whose document neither
 * runs scripts nor loads resources.
 */
export function sanitizeHtml(html: string): DocumentFragment {
	const template = document.createElement("template")
	template.innerHTML = html
	const result = document.createDocumentFragment()

	// An explicit stack, so that deeply nested markup cannot overflow the call stack.
	const stack: Array<[Node, Node]> = []
	const push = (from: Node, into: Node): void => {
		for (let i = from.childNodes.length - 1; i >= 0; i--) {
			const child = from.childNodes[i]
			if (child) stack.push([child, into])
		}
	}
	push(template.content, result)

	for (let next = stack.pop(); next; next = stack.pop()) {
		const [node, parent] = next
		if (node.nodeType === Node.TEXT_NODE) {
			parent.appendChild(document.createTextNode(node.textContent ?? ""))
		} else if (node.nodeType === Node.ELEMENT_NODE) {
			const element = node as Element
			const tag = element.localName.toLowerCase()
			if (DROPPED.has(tag)) continue
			if (ALLOWED.has(tag)) push(element, parent.appendChild(rebuild(element, tag)))
			else push(element, parent)
		}
	}
	return result
}
