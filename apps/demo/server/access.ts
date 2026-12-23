/**
 * Who may call the demo server. It starts the `claude` CLI and writes files, so
 * it answers this machine only. Same checks as `apps/proxy/src/access.ts`,
 * without its allow lists: the UI reaches this server through Vite's proxy.
 */

import type { MiddlewareHandler } from "hono"

const LOOPBACK_HOSTNAMES = new Set(["localhost", "127.0.0.1", "[::1]"])

function isLoopbackUrl(url: string): boolean {
	try {
		return LOOPBACK_HOSTNAMES.has(new URL(url).hostname.replace(/\.$/, ""))
	} catch {
		return false
	}
}

export const localOnly: MiddlewareHandler = async (c, next) => {
	const origin = c.req.header("origin")
	const site = c.req.header("sec-fetch-site")
	const foreignSite =
		site === "cross-site" ||
		(origin === undefined && site !== undefined && site !== "same-origin" && site !== "none")
	if (
		!isLoopbackUrl(`http://${c.req.header("host") ?? ""}`) ||
		(origin !== undefined && !isLoopbackUrl(origin)) ||
		foreignSite
	) {
		return c.json({ error: "This server only answers requests from this machine." }, 403)
	}
	// A JSON body cannot be sent across origins without a preflight.
	const type = c.req.header("content-type")?.split(";")[0]?.trim().toLowerCase()
	if (c.req.method === "POST" && type !== "application/json") {
		return c.json({ error: "Content-Type must be application/json" }, 415)
	}
	await next()
}
