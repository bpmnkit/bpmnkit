/**
 * Route table. Each `routes/*.ts` exports a `Route[]`; add a module by spreading it into
 * `routes` below. Patterns: literal segments, `:param`, and a trailing `*` (rest, in `params["*"]`).
 */
import type { Principal, Scope } from "./auth/types.js"
import type { Deps } from "./deps.js"
import type { Env } from "./env.js"
import { buildRoutes } from "./routes/builds.js"
import { c8Routes } from "./routes/c8.js"
import { deploymentRoutes } from "./routes/deployments.js"
import { envRoutes } from "./routes/envs.js"
import { internalArtifactRoutes } from "./routes/internal-artifacts.js"
import { internalBackendRoutes } from "./routes/internal-backends.js"
import { metaRoutes } from "./routes/meta.js"
import { tokenRoutes } from "./routes/tokens.js"

export interface Ctx {
	request: Request
	env: Env
	deps: Deps
	url: URL
	params: Record<string, string>
	/** Set for every route whose access is not `public` or `internal`. */
	principal: Principal | null
	waitUntil(promise: Promise<unknown>): void
}

/**
 * - `public`: no credentials.
 * - `internal`: the handler checks its own token (build, deployment, service token).
 * - `authenticated`: any principal.
 * - `{ scope }`: a principal holding that scope (Access and bootstrap hold all).
 */
export type Access =
	| "public"
	| "internal"
	| "authenticated"
	| { scope: Scope | ((c: Ctx) => Scope) }

export type Method = "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "ANY"

export interface Route {
	method: Method
	path: string
	access: Access
	handler(c: Ctx): Response | Promise<Response>
}

export const routes: readonly Route[] = [
	...metaRoutes,
	...buildRoutes,
	...tokenRoutes,
	...envRoutes,
	...internalArtifactRoutes,
	...c8Routes,
	...internalBackendRoutes,
	...deploymentRoutes,
]

export type Match =
	| { kind: "found"; route: Route; params: Record<string, string> }
	| { kind: "method-not-allowed" }
	| { kind: "not-found" }

export function match(table: readonly Route[], method: string, pathname: string): Match {
	const segments = pathname.split("/").filter((s) => s !== "")
	let pathMatched = false
	for (const route of table) {
		const params = matchPath(route.path, segments)
		if (params === null) continue
		pathMatched = true
		if (
			route.method === "ANY" ||
			route.method === method ||
			(method === "HEAD" && route.method === "GET")
		) {
			return { kind: "found", route, params }
		}
	}
	return pathMatched ? { kind: "method-not-allowed" } : { kind: "not-found" }
}

function matchPath(pattern: string, segments: string[]): Record<string, string> | null {
	const parts = pattern.split("/").filter((s) => s !== "")
	const params: Record<string, string> = {}
	for (let i = 0; i < parts.length; i++) {
		const part = parts[i] as string
		if (part === "*" && i === parts.length - 1) {
			params["*"] = segments.slice(i).join("/")
			return params
		}
		const seg = segments[i]
		if (seg === undefined) return null
		if (part.startsWith(":")) {
			try {
				params[part.slice(1)] = decodeURIComponent(seg)
			} catch {
				// A malformed `%` escape cannot name anything: a missing resource, not a server error.
				return null
			}
		} else if (part !== seg) return null
	}
	return segments.length === parts.length ? params : null
}
