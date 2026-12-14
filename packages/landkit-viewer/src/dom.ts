/** Tiny element builder; text goes through `textContent`, never `innerHTML`. */
export function h<K extends keyof HTMLElementTagNameMap>(
	tag: K,
	attrs: Record<string, string> = {},
	...kids: (Node | string | undefined | false)[]
): HTMLElementTagNameMap[K] {
	const el = document.createElement(tag)
	for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v)
	for (const k of kids) if (k) el.append(k)
	return el
}
