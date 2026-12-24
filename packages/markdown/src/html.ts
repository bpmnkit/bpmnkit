import { decodeEntities } from "./hast.js"
import { type RenderOptions, isBpmnLang, renderBpmnBlock } from "./render.js"

interface CodeBlock {
	start: number
	end: number
	lang: string
	content: string
}

/**
 * The `<pre><code class="language-bpmn">…</code></pre>` blocks — the CommonMark
 * rendering of a fenced block, which most Markdown-to-HTML tools emit.
 *
 * Matches what this pattern would, scanning forward once so that unfinished
 * markup costs no more than finished markup:
 * `<pre[^>]*>\s*<code[^>]*\bclass="[^"]*\blanguage-([\w-]+)[^"]*"[^>]*>([\s\S]*?)</code>\s*</pre>`
 */
function* codeBlocks(html: string): Generator<CodeBlock> {
	const codeOpen = /\s*<code/y
	const closes = [...html.matchAll(/<\/code>\s*<\/pre>/g)]
	let from = 0
	for (;;) {
		const start = html.indexOf("<pre", from)
		if (start === -1) return
		const preEnd = html.indexOf(">", start + 4)
		if (preEnd === -1) return
		from = preEnd + 1
		codeOpen.lastIndex = from
		if (!codeOpen.test(html)) continue
		const block = codeBlockAt(html, start, codeOpen.lastIndex, closes)
		if (!block) continue
		yield block
		from = block.end
	}
}

function codeBlockAt(
	html: string,
	start: number,
	attrsStart: number,
	closes: RegExpExecArray[],
): CodeBlock | undefined {
	const bracket = html.indexOf(">", attrsStart)
	if (bracket === -1) return
	const attrs = html.slice(attrsStart, bracket)
	// The last `class` that names a language wins, as greedy matching would have it.
	for (const attr of [...attrs.matchAll(/\bclass="/g)].reverse()) {
		// `<codeclass=` has no word boundary before `class`.
		if (attr.index === 0) continue
		const valueStart = attrsStart + attr.index + attr[0].length
		const valueEnd = html.indexOf('"', valueStart)
		if (valueEnd === -1) continue
		const value = html.slice(valueStart, valueEnd)
		const name = [...value.matchAll(/\blanguage-(?=[\w-])/g)].pop()
		const lang = name && /^[\w-]+/.exec(value.slice(name.index + name[0].length))?.[0]
		if (!lang) continue
		const tagEnd = html.indexOf(">", valueEnd)
		if (tagEnd === -1) continue
		const close = firstFrom(closes, tagEnd + 1)
		if (!close) continue
		return {
			start,
			end: close.index + close[0].length,
			lang,
			content: html.slice(tagEnd + 1, close.index),
		}
	}
}

/** The first match at or after `index`; `matches` is in document order. */
function firstFrom(matches: RegExpExecArray[], index: number): RegExpExecArray | undefined {
	let low = 0
	let high = matches.length
	while (low < high) {
		const mid = (low + high) >> 1
		if ((matches[mid]?.index ?? 0) < index) low = mid + 1
		else high = mid
	}
	return matches[low]
}

/**
 * Replaces BPMN code blocks in an HTML string with inline SVG diagrams, for
 * pipelines that produce HTML without a remark or markdown-it stage to plug into.
 *
 * @example
 * ```ts
 * import { renderBpmnInHtml } from "@bpmnkit/markdown"
 * const page = renderBpmnInHtml(markdownToHtml(source), { theme: "auto" })
 * ```
 */
export function renderBpmnInHtml(html: string, options: RenderOptions = {}): string {
	let out = ""
	let last = 0
	for (const { start, end, lang, content } of codeBlocks(html)) {
		if (!isBpmnLang(lang)) continue
		out += html.slice(last, start) + renderBpmnBlock(decodeEntities(content), lang, options).html
		last = end
	}
	return out + html.slice(last)
}
