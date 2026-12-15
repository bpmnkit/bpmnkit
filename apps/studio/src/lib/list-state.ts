import { useCallback } from "preact/hooks"
import { useLocation, useSearch } from "wouter"

export const PAGE_SIZE = 50
const MAX_LIMIT = 1000

export interface ListState {
	q: string
	state: string
	limit: number
}

export function parseListState(search: string): ListState {
	const p = new URLSearchParams(search)
	const n = Number.parseInt(p.get("limit") ?? "", 10)
	const limit = Number.isFinite(n) && n >= PAGE_SIZE ? Math.min(n, MAX_LIMIT) : PAGE_SIZE
	return { q: p.get("q") ?? "", state: p.get("state") ?? "all", limit }
}

/** Defaults are omitted so the canonical URL stays clean. */
export function buildListSearch(s: ListState): string {
	const p = new URLSearchParams()
	if (s.q) p.set("q", s.q)
	if (s.state !== "all") p.set("state", s.state)
	if (s.limit > PAGE_SIZE) p.set("limit", String(s.limit))
	const out = p.toString()
	return out ? `?${out}` : ""
}

/** List filters + page size live in the URL query: shareable, survives reload. */
export function useListState() {
	const search = useSearch()
	const [path, navigate] = useLocation()
	const state = parseListState(search)
	const update = useCallback(
		(patch: Partial<ListState>) => {
			// Any filter change restarts paging.
			const next = {
				...state,
				...(patch.limit === undefined ? { limit: PAGE_SIZE } : {}),
				...patch,
			}
			navigate(`${path}${buildListSearch(next)}`, { replace: true })
		},
		[state, path, navigate],
	)
	return { state, update }
}
