import { activeIdsForEnv } from "../db/deployments.js"
import { getEnvRow } from "../db/envs.js"
import { pokeWakers } from "../deploy/ops.js"
import { HttpError, problem } from "../http.js"
import type { Ctx, Route } from "../router.js"

/** Hop-by-hop headers (RFC 9110 §7.6.1) plus the ones that must not cross the trust boundary. */
const DROP_REQUEST = new Set([
	"connection",
	"keep-alive",
	"proxy-authenticate",
	"proxy-authorization",
	"te",
	"trailer",
	"transfer-encoding",
	"upgrade",
	"host",
	"content-length",
	"cookie",
	"authorization",
	"cf-access-jwt-assertion",
	"x-profile",
])

/** CORS is the Worker's to decide; the gateway's own headers must not widen it. */
const DROP_RESPONSE = new Set([
	"connection",
	"keep-alive",
	"proxy-authenticate",
	"proxy-authorization",
	"te",
	"trailer",
	"transfer-encoding",
	"upgrade",
	"access-control-allow-origin",
	"access-control-allow-credentials",
	"access-control-expose-headers",
])

const PROFILE = /^cloud:([a-z0-9-]{1,32})$/

/** Studio calls `${proxyUrl}/api/<c8 path>` with `x-profile: cloud:<env>`; the local proxy maps it to `<base>/<c8 path>`. */
function profileEnv(request: Request): string {
	const m = PROFILE.exec(request.headers.get("x-profile") ?? "")
	if (m === null) throw new HttpError(400, "x-profile must be cloud:<env>")
	return m[1] as string
}

/** Per namespace and env: at most one fan-out per window, so a busy job worker costs no D1 reads. */
const lastPoke = new WeakMap<object, Map<string, number>>()
const POKE_WINDOW_MS = 2_000

/** Tells the env's deployments' Wakers that traffic happened, so their instance counts refresh. */
async function pokeActive(c: Ctx, envName: string): Promise<void> {
	const seen = lastPoke.get(c.env.WAKER) ?? new Map<string, number>()
	lastPoke.set(c.env.WAKER, seen)
	const now = c.deps.now()
	if (now - (seen.get(envName) ?? Number.NEGATIVE_INFINITY) < POKE_WINDOW_MS) return
	seen.set(envName, now)
	try {
		await pokeWakers(c.env, await activeIdsForEnv(c.env.DB, envName))
	} catch (err) {
		console.error("waker poke failed", err)
	}
}

async function forward(c: Ctx, envName: string, rest: string): Promise<Response> {
	const env = await getEnvRow(c.env.DB, envName)
	if (env === null) return problem(404, `environment ${envName} not found`)
	if (!env.gateway_url) return problem(503, `environment ${envName} has no gateway yet`)

	const headers = new Headers()
	for (const [k, v] of c.request.headers) if (!DROP_REQUEST.has(k)) headers.set(k, v)
	if (c.env.GATEWAY_TOKEN) headers.set("authorization", `Bearer ${c.env.GATEWAY_TOKEN}`)

	const target = `${env.gateway_url.replace(/\/+$/, "")}/v2/${rest}${c.url.search}`
	const hasBody = c.request.method !== "GET" && c.request.method !== "HEAD"
	// A stream body keeps long polls and large uploads unbuffered; workerd requires no `duplex`, Node does.
	const init: RequestInit & { duplex?: "half" } = {
		method: c.request.method,
		headers,
		redirect: "manual",
		...(hasBody && c.request.body !== null ? { body: c.request.body, duplex: "half" } : {}),
	}
	let upstream: Response
	try {
		const req = new Request(target, init)
		upstream = await (c.env.GATEWAY ? c.env.GATEWAY.fetch(req) : fetch(req))
	} catch (err) {
		console.error("gateway unreachable", err)
		return problem(502, "gateway unreachable")
	}
	if (c.env.WAKER) c.waitUntil(pokeActive(c, envName))
	const out = new Headers()
	for (const [k, v] of upstream.headers) if (!DROP_RESPONSE.has(k)) out.append(k, v)
	return new Response(upstream.body, {
		status: upstream.status,
		statusText: upstream.statusText,
		headers: out,
	})
}

export const c8Routes: Route[] = [
	{
		method: "ANY",
		path: "/c8/:env/v2/*",
		access: { scope: (c) => `c8:${c.params.env as string}` },
		handler: (c) => forward(c, c.params.env as string, c.params["*"] as string),
	},
	{
		method: "ANY",
		path: "/api/*",
		// Throws 400 for a bad profile after authentication, before any scope decision.
		access: { scope: (c) => `c8:${profileEnv(c.request)}` },
		handler: (c) => forward(c, profileEnv(c.request), c.params["*"] as string),
	},
]
