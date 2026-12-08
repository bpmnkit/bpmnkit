import { constantTimeEqual } from "../auth/index.js"
import { listBackends } from "../db/deployments.js"
import { getEnvRow } from "../db/envs.js"
import { HttpError, json } from "../http.js"
import type { Ctx, Route } from "../router.js"

/** The gateway polls this with `GATEWAY_TOKEN`; an unset secret locks the route rather than opening it. */
async function backends(c: Ctx): Promise<Response> {
	const secret = c.env.GATEWAY_TOKEN
	const token = /^Bearer\s+(\S+)$/i.exec(c.request.headers.get("authorization") ?? "")?.[1]
	if (!secret || token === undefined || !(await constantTimeEqual(token, secret))) {
		throw new HttpError(401, "invalid gateway token")
	}
	const name = c.url.searchParams.get("env") ?? "default"
	const env = await getEnvRow(c.env.DB, name)
	if (env === null) throw new HttpError(404, `environment ${name} not found`)
	const etag = `"${name}-${env.backends_version}"`
	const noneMatch = c.request.headers.get("if-none-match")
	if (noneMatch?.split(",").some((t) => t.trim().replace(/^W\//, "") === etag)) {
		return new Response(null, { status: 304, headers: { etag } })
	}
	return json(
		{ version: env.backends_version, backends: await listBackends(c.env.DB, name) },
		{ headers: { etag } },
	)
}

export const internalBackendRoutes: Route[] = [
	{ method: "GET", path: "/internal/backends", access: "internal", handler: backends },
]
