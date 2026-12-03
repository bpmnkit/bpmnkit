import { CachedJwks } from "./auth/access.js"
import { authenticate, hasScope } from "./auth/index.js"
import { type Deps, defaultDeps } from "./deps.js"
import type { Env } from "./env.js"
import { HttpError, preflight, problem, withCors } from "./http.js"
import { type Ctx, type Route, match, routes } from "./router.js"

export { BuildSession } from "./do/build-session.js"
export { Waker } from "./do/waker.js"

/** The Worker as a function of its dependencies, so tests drive it without workerd. */
export function createApp(deps: Deps, table: readonly Route[] = routes) {
	return {
		async fetch(
			request: Request,
			env: Env,
			ctx?: Pick<ExecutionContext, "waitUntil">,
		): Promise<Response> {
			const origin = request.headers.get("origin")
			if (request.method === "OPTIONS") return preflight(origin, env.CORS_ORIGIN)
			let response: Response
			try {
				response = await dispatch(request, env, deps, table, ctx)
			} catch (err) {
				if (!(err instanceof HttpError)) console.error(err)
				response =
					err instanceof HttpError
						? problem(err.status, err.message, err.extra)
						: problem(500, "unexpected error")
			}
			return withCors(response, origin, env.CORS_ORIGIN)
		},
	}
}

async function dispatch(
	request: Request,
	env: Env,
	deps: Deps,
	table: readonly Route[],
	ctx: Pick<ExecutionContext, "waitUntil"> | undefined,
): Promise<Response> {
	const url = new URL(request.url)
	const found = match(table, request.method, url.pathname)
	if (found.kind === "not-found") return problem(404, `no route for ${url.pathname}`)
	if (found.kind === "method-not-allowed") return problem(405, `${request.method} not allowed`)
	const { route, params } = found
	const c: Ctx = {
		request,
		env,
		deps,
		url,
		params,
		principal: null,
		waitUntil: (p) => (ctx ? ctx.waitUntil(p) : void p.catch(() => {})),
	}
	if (route.access !== "public" && route.access !== "internal") {
		c.principal = await authenticate(request, env, deps)
		if (c.principal === null) return problem(401, "missing or invalid credentials")
		if (typeof route.access === "object") {
			const scope =
				typeof route.access.scope === "function" ? route.access.scope(c) : route.access.scope
			if (!hasScope(c.principal, scope)) return problem(403, `scope ${scope} required`)
		}
	}
	return route.handler(c)
}

let app: ReturnType<typeof createApp> | undefined

export default {
	fetch(request, env, ctx) {
		app ??= createApp(
			defaultDeps(
				env.ACCESS_TEAM_DOMAIN
					? new CachedJwks(`https://${env.ACCESS_TEAM_DOMAIN}/cdn-cgi/access/certs`)
					: null,
			),
		)
		return app.fetch(request, env, ctx)
	},
} satisfies ExportedHandler<Env>
