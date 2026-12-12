import type { Payload } from "./contract.js"

/** `serve` mode: reload over SSE, refetch the payload, keep URL state (the caller keeps the store). */
export function connectLive(onPayload: (p: Payload) => void): () => void {
	const Es = (globalThis as { EventSource?: typeof EventSource }).EventSource
	if (!Es) return () => {}
	const es = new Es("/events")
	es.addEventListener("reload", () => {
		fetch("/data.json")
			.then((r) => r.json() as Promise<Payload>)
			.then(onPayload)
			.catch(() => {})
	})
	return () => es.close()
}
