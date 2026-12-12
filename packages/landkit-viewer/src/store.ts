// One plain store for the whole viewer: no framework, so no Zustand.
import type { Lens } from "./contract.js"

export interface State {
	view: string
	select?: string
	lens?: Lens
	/** Edge under the pointer; drives the hover tooltip. */
	hoverEdge?: string
	searchOpen: boolean
	/** Index into the process lens' steps. */
	step: number
}

export interface Store {
	get(): State
	set(patch: Partial<State>): void
	subscribe(fn: () => void): () => void
}

export function createStore(init: State): Store {
	let state = init
	const subs = new Set<() => void>()
	return {
		get: () => state,
		set(patch) {
			const next = { ...state, ...patch }
			// `exactOptionalPropertyTypes`-safe clear: undefined deletes the key.
			for (const k of Object.keys(next) as (keyof State)[])
				if (next[k] === undefined) delete next[k]
			state = next
			for (const fn of [...subs]) fn()
		},
		subscribe(fn) {
			subs.add(fn)
			return () => subs.delete(fn)
		},
	}
}
