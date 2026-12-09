import type { Deps } from "../deps.js"
import type { Env } from "../env.js"
import { verifyAccessJwt } from "./access.js"
import { lookupToken } from "./tokens.js"
import type { Principal, Scope } from "./types.js"

/** Bearer (`bk_…` or the bootstrap secret) first, then the Access JWT header. Null = unauthenticated. */
export async function authenticate(
	request: Request,
	env: Env,
	deps: Deps,
): Promise<Principal | null> {
	const header = request.headers.get("authorization")
	if (header !== null) {
		const bearer = /^Bearer\s+(\S+)$/i.exec(header)?.[1]
		if (bearer === undefined) return null
		if (env.BOOTSTRAP_TOKEN && (await constantTimeEqual(bearer, env.BOOTSTRAP_TOKEN)))
			return { kind: "bootstrap" }
		return bearer.startsWith("bk_") ? lookupToken(env.DB, bearer, deps.now()) : null
	}
	const jwt = request.headers.get("cf-access-jwt-assertion")
	// Access derives this header from a browser cookie, so another site could send it along (CSRF).
	// Browsers set Origin on cross-site and on non-GET requests; only studio's origin may use it.
	const origin = request.headers.get("origin")
	if (origin !== null && origin !== env.CORS_ORIGIN) return null
	if (jwt !== null && deps.jwks !== null && env.ACCESS_TEAM_DOMAIN && env.ACCESS_AUD) {
		return verifyAccessJwt(jwt, {
			jwks: deps.jwks,
			audience: env.ACCESS_AUD,
			issuer: `https://${env.ACCESS_TEAM_DOMAIN}`,
			now: deps.now(),
		})
	}
	return null
}

export function hasScope(principal: Principal, scope: Scope): boolean {
	if (principal.kind !== "token") return true
	return principal.scopes.includes("admin") || principal.scopes.includes(scope)
}

/** Compares digests so the time taken does not depend on where the inputs differ. */
export async function constantTimeEqual(a: string, b: string): Promise<boolean> {
	const enc = new TextEncoder()
	const [x, y] = await Promise.all([
		crypto.subtle.digest("SHA-256", enc.encode(a)),
		crypto.subtle.digest("SHA-256", enc.encode(b)),
	])
	const u = new Uint8Array(x)
	const v = new Uint8Array(y)
	let diff = 0
	for (let i = 0; i < u.length; i++) diff |= (u[i] as number) ^ (v[i] as number)
	return diff === 0
}
