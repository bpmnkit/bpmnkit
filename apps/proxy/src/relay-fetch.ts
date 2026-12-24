const MAX_REDIRECTS = 5

/** Relayed calls run as long as the client asks (long polling), but not without end. */
export const RELAY_TIMEOUT_MS = 300_000

/** Request headers that never carry a credential. */
const PLAIN_HEADERS: ReadonlySet<string> = new Set([
	"accept",
	"accept-language",
	"content-type",
	"user-agent",
])

/**
 * `fetch` for a request whose headers a client chose. An API key can be in any header, and
 * `fetch` drops only the well-known ones when a redirect leaves the origin, so redirects are
 * followed here and every other header stays behind with the origin it was meant for.
 */
export async function relayFetch(
	url: string,
	init: { method: string; headers: Record<string, string>; body?: string },
): Promise<Response> {
	let target = new URL(url)
	let method = init.method
	let body = init.body
	const headers = new Headers(init.headers)
	const signal = AbortSignal.timeout(RELAY_TIMEOUT_MS)
	for (let hop = 0; ; hop++) {
		const res = await fetch(target, { method, headers, body, redirect: "manual", signal })
		const location = res.headers.get("location")
		if (location === null || ![301, 302, 303, 307, 308].includes(res.status)) return res
		await res.body?.cancel()
		if (hop === MAX_REDIRECTS) throw new Error("Too many redirects")
		const next = new URL(location, target)
		// As browsers do: these answers turn the follow-up into a GET without a body.
		const toGet =
			(res.status === 303 && method !== "GET" && method !== "HEAD") ||
			((res.status === 301 || res.status === 302) && method === "POST")
		if (toGet) {
			method = "GET"
			body = undefined
			headers.delete("content-type")
		}
		if (next.origin !== target.origin) {
			for (const name of [...headers.keys()]) if (!PLAIN_HEADERS.has(name)) headers.delete(name)
		}
		target = next
	}
}
