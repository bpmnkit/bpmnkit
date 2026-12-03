import { json } from "../http.js"
import type { Route } from "../router.js"

const ALL = ["admin", "build", "deploy", "c8:*"]

export const metaRoutes: Route[] = [
	{ method: "GET", path: "/health", access: "public", handler: () => json({ ok: true }) },
	{
		method: "GET",
		path: "/whoami",
		access: "authenticated",
		handler: (c) => {
			const p = c.principal
			if (p === null) throw new Error("principal missing")
			switch (p.kind) {
				case "access":
					return json({ kind: p.kind, email: p.email, scopes: ALL })
				case "bootstrap":
					return json({ kind: p.kind, scopes: ALL })
				case "token":
					return json({ kind: p.kind, tokenId: p.tokenId, name: p.name, scopes: p.scopes })
			}
		},
	},
]
