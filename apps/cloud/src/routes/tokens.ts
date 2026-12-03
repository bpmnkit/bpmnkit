import { createToken, isScope, listTokens, revokeToken } from "../auth/tokens.js"
import type { Principal, Scope } from "../auth/types.js"
import { HttpError, json } from "../http.js"
import type { Route } from "../router.js"

function actor(p: Principal): string {
	return p.kind === "access" ? p.email : p.kind === "token" ? `token:${p.tokenId}` : "bootstrap"
}

function holds(p: Principal, scope: Scope): boolean {
	return p.kind !== "token" || p.scopes.includes("admin") || p.scopes.includes(scope)
}

export const tokenRoutes: Route[] = [
	{
		method: "POST",
		path: "/tokens",
		access: { scope: "admin" },
		async handler(c) {
			const principal = c.principal as Principal
			const body = await c.request.json().catch(() => null)
			if (typeof body !== "object" || body === null) throw new HttpError(400, "JSON body required")
			const { name, scopes, expiresAt } = body as Record<string, unknown>
			if (typeof name !== "string" || name.trim() === "" || name.length > 100)
				throw new HttpError(400, "name must be a non-empty string")
			if (!Array.isArray(scopes) || scopes.length === 0 || !scopes.every(isScope))
				throw new HttpError(
					400,
					"scopes must be a non-empty list of admin, build, deploy, c8:<env>",
				)
			if (expiresAt !== undefined && expiresAt !== null && !Number.isFinite(expiresAt))
				throw new HttpError(400, "expiresAt must be epoch milliseconds")
			const missing = scopes.find((s) => !holds(principal, s))
			if (missing !== undefined) throw new HttpError(403, `cannot grant scope ${missing}`)
			const { token, secret } = await createToken(c.env.DB, {
				name: name.trim(),
				scopes,
				createdBy: actor(principal),
				expiresAt: typeof expiresAt === "number" ? expiresAt : null,
				now: c.deps.now(),
				id: c.deps.id(),
			})
			return json(
				{
					id: token.id,
					name: token.name,
					scopes: token.scopes,
					prefix: token.prefix,
					createdAt: token.createdAt,
					expiresAt: token.expiresAt,
					secret,
				},
				{ status: 201 },
			)
		},
	},
	{
		method: "GET",
		path: "/tokens",
		access: { scope: "admin" },
		async handler(c) {
			return json({ items: await listTokens(c.env.DB) })
		},
	},
	{
		method: "DELETE",
		path: "/tokens/:id",
		access: { scope: "admin" },
		async handler(c) {
			const ok = await revokeToken(c.env.DB, c.params.id as string, c.deps.now())
			if (!ok) throw new HttpError(404, "no such token")
			return new Response(null, { status: 204 })
		},
	},
]
