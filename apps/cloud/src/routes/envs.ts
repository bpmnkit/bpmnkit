import { type EnvRow, getEnvRow, insertEnv, listEnvRows, toEnvView, updateEnv } from "../db/envs.js"
import { HttpError, json } from "../http.js"
import type { Route } from "../router.js"

const NAME = /^[a-z0-9-]{1,32}$/

export const envRoutes: Route[] = [
	{
		method: "GET",
		path: "/envs",
		access: "authenticated",
		async handler(c) {
			return json({ items: (await listEnvRows(c.env.DB)).map(toEnvView) })
		},
	},
	{
		method: "GET",
		path: "/envs/:env",
		access: "authenticated",
		async handler(c) {
			const row = await getEnvRow(c.env.DB, c.params.env as string)
			if (!row) throw new HttpError(404, "no such environment")
			return json(toEnvView(row))
		},
	},
	{
		method: "PUT",
		path: "/envs/:env",
		access: { scope: "admin" },
		async handler(c) {
			const name = c.params.env as string
			if (!NAME.test(name)) throw new HttpError(400, "environment name must match [a-z0-9-]{1,32}")
			const body = await c.request.json().catch(() => null)
			if (typeof body !== "object" || body === null || Array.isArray(body))
				throw new HttpError(400, "JSON body required")
			const b = body as Record<string, unknown>
			for (const k of ["region", "vmSize", "gatewayApp", "gatewayUrl"]) {
				if (b[k] !== undefined && (typeof b[k] !== "string" || b[k] === ""))
					throw new HttpError(400, `${k} must be a non-empty string`)
			}
			// The Worker sends GATEWAY_TOKEN to this URL: plain http only to this machine (local e2e).
			if (typeof b.gatewayUrl === "string" && !safeGatewayUrl(b.gatewayUrl))
				throw new HttpError(400, "gatewayUrl must be an https:// URL (http:// only for localhost)")
			const existing = await getEnvRow(c.env.DB, name)
			const next: EnvRow = {
				name,
				region: (b.region as string | undefined) ?? existing?.region ?? "fra",
				vm_size: (b.vmSize as string | undefined) ?? existing?.vm_size ?? "shared-cpu-1x",
				gateway_app: (b.gatewayApp as string | undefined) ?? existing?.gateway_app ?? null,
				gateway_url: (b.gatewayUrl as string | undefined) ?? existing?.gateway_url ?? null,
				backends_version: existing?.backends_version ?? 0,
			}
			if (existing) await updateEnv(c.env.DB, next, c.deps.now())
			else await insertEnv(c.env.DB, next, c.deps.now())
			return json(toEnvView(next), { status: existing ? 200 : 201 })
		},
	},
]

function safeGatewayUrl(raw: string): boolean {
	let u: URL
	try {
		u = new URL(raw)
	} catch {
		return false
	}
	if (u.protocol === "https:") return true
	return u.protocol === "http:" && ["localhost", "127.0.0.1", "[::1]"].includes(u.hostname)
}
