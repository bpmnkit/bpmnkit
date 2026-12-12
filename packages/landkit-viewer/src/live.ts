import type { Payload } from "./contract.js"

/** `serve` mode: reload over SSE, refetch the payload, keep URL state (the caller keeps the store). */
export function connectLive(onPayload: (p: Payload) => void): () => void {
	const Es = (globalThis as { EventSource?: typeof EventSource }).EventSource
	if (!Es) return () => {}
	const es = new Es("/events")
	// Reloads can overlap; only the newest request may update the view, or a slow older
	// response would put a stale payload on screen.
	let seq = 0
	let pending: AbortController | undefined
	es.addEventListener("reload", () => {
		const mine = ++seq
		pending?.abort()
		const ctl = typeof AbortController === "undefined" ? undefined : new AbortController()
		pending = ctl
		fetch("/data.json", ctl ? { signal: ctl.signal } : undefined)
			.then((r) => r.json() as Promise<Payload>)
			.then((p) => {
				if (mine === seq) onPayload(p)
			})
			.catch(() => {})
	})
	return () => {
		seq++
		pending?.abort()
		es.close()
	}
}
