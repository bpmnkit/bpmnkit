import type { Lens, UrlState } from "./contract.js"

export function parseHash(hash: string): UrlState {
	const out: UrlState = {}
	const p = new URLSearchParams(hash.replace(/^#/, ""))
	const view = p.get("view")
	const select = p.get("select")
	const lens = p.get("lens")
	if (view) out.view = view
	if (select) out.select = select
	if (lens && /^(owner|status|impact|secrets|tag:.+|process:.+)$/.test(lens))
		out.lens = lens as Lens
	return out
}

export function formatHash(s: UrlState): string {
	const parts: string[] = []
	if (s.view) parts.push(`view=${encodeURIComponent(s.view)}`)
	if (s.select) parts.push(`select=${encodeURIComponent(s.select)}`)
	if (s.lens) parts.push(`lens=${encodeURIComponent(s.lens)}`)
	return parts.length ? `#${parts.join("&")}` : ""
}
