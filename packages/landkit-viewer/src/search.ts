import type { Model } from "./contract.js"

export interface Hit {
	id: string
	title: string
	/** 0 id, 1 title, 2 tag, 3 tech. */
	rank: number
	kind: string
}

function score(hay: string, q: string): number {
	if (hay === q) return 0
	if (hay.startsWith(q)) return 1
	if (hay.includes(q)) return 2
	// Subsequence fuzzy match, worse than any substring.
	let i = 0
	for (const c of hay) if (c === q[i]) i++
	return i === q.length ? 3 : -1
}

/** Fuzzy search over id, title, tag, tech; ranked id > title > tag > tech, then match quality. */
export function search(model: Model, query: string, limit = 12): Hit[] {
	const q = query.trim().toLowerCase()
	if (!q) return []
	const hits: (Hit & { s: number })[] = []
	for (const [id, el] of Object.entries(model.elements)) {
		const fields: [number, string[]][] = [
			[0, [id.toLowerCase()]],
			[1, [el.title.toLowerCase()]],
			[2, el.tags.map((t) => t.toLowerCase())],
			[3, el.tech ? [el.tech.toLowerCase()] : []],
		]
		let best: { rank: number; s: number } | undefined
		for (const [rank, hs] of fields) {
			for (const h of hs) {
				const s = score(h, q)
				if (s < 0) continue
				if (!best || rank < best.rank || (rank === best.rank && s < best.s)) best = { rank, s }
			}
			if (best && best.rank === rank) break
		}
		if (best) hits.push({ id, title: el.title, kind: el.kind, rank: best.rank, s: best.s })
	}
	hits.sort(
		(a, b) => a.rank - b.rank || a.s - b.s || a.id.length - b.id.length || a.id.localeCompare(b.id),
	)
	return hits.slice(0, limit).map(({ s: _s, ...h }) => h)
}
