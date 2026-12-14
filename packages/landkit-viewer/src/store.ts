// One Zustand vanilla store for the whole viewer (no framework, so no React binding).
import { createStore as createZustand } from "zustand/vanilla"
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
	const api = createZustand<State>(() => init)
	return {
		get: () => api.getState(),
		set(patch) {
			const next = { ...api.getState(), ...patch }
			// `exactOptionalPropertyTypes`-safe clear: undefined deletes the key.
			for (const k of Object.keys(next) as (keyof State)[])
				if (next[k] === undefined) delete next[k]
			api.setState(next, true)
		},
		subscribe: (fn) => api.subscribe(() => fn()),
	}
}
