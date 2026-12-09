/** RFC 9457 problem details, JSON and CORS helpers. */

export interface ProblemDetail {
	type: string
	title: string
	status: number
	detail?: string
	instance?: string
	[extension: string]: unknown
}

const TITLES: Record<number, string> = {
	400: "Bad Request",
	401: "Unauthorized",
	403: "Forbidden",
	404: "Not Found",
	405: "Method Not Allowed",
	409: "Conflict",
	410: "Gone",
	413: "Content Too Large",
	415: "Unsupported Media Type",
	422: "Unprocessable Content",
	500: "Internal Server Error",
	502: "Bad Gateway",
	503: "Service Unavailable",
}

/** A `ProblemDetail` response; `extra` carries extension members (e.g. `diagnostics`). */
export function problem(
	status: number,
	detail?: string,
	extra: Record<string, unknown> = {},
): Response {
	const body: ProblemDetail = {
		type: "about:blank",
		title: TITLES[status] ?? "Error",
		status,
		...(detail === undefined ? {} : { detail }),
		...extra,
	}
	return new Response(JSON.stringify(body), {
		status,
		headers: { "content-type": "application/problem+json" },
	})
}

/** Thrown from handlers; the router turns it into a `problem()` response. */
export class HttpError extends Error {
	constructor(
		readonly status: number,
		detail: string,
		readonly extra: Record<string, unknown> = {},
	) {
		super(detail)
	}
}

export function json(body: unknown, init: ResponseInit = {}): Response {
	const headers = new Headers(init.headers)
	headers.set("content-type", "application/json")
	return new Response(JSON.stringify(body), { ...init, headers })
}

/** Adds CORS headers for the configured studio origin only. */
export function withCors(response: Response, origin: string | null, allowed: string): Response {
	if (origin === null || origin !== allowed) return response
	const out = new Response(response.body, response)
	out.headers.set("access-control-allow-origin", allowed)
	out.headers.set("access-control-allow-credentials", "true")
	out.headers.set("access-control-expose-headers", "etag, location")
	out.headers.append("vary", "origin")
	return out
}

export function preflight(origin: string | null, allowed: string): Response {
	if (origin !== allowed) return new Response(null, { status: 403 })
	return new Response(null, {
		status: 204,
		headers: {
			"access-control-allow-origin": allowed,
			"access-control-allow-credentials": "true",
			"access-control-allow-methods": "GET, POST, PUT, PATCH, DELETE, OPTIONS",
			"access-control-allow-headers":
				"authorization, content-type, last-event-id, x-profile, cf-access-jwt-assertion",
			"access-control-max-age": "600",
			vary: "origin",
		},
	})
}
