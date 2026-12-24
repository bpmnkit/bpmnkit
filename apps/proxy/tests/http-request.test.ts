import http from "node:http"
import type { AddressInfo } from "node:net"
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest"
import { createProxyServer } from "../src/index.js"
import { close, listening, send } from "./helpers/http.js"

const HEADERS = { "X-Api-Key": "k", authorization: "Bearer t", accept: "text/plain" }

interface Seen {
	method: string | undefined
	key: unknown
	auth: unknown
	accept: unknown
	body: string
}

let proxy: http.Server
let api: http.Server
let other: http.Server
let seen: Seen[] = []
let logged: string[] = []

const base = (s: http.Server) => `http://127.0.0.1:${(s.address() as AddressInfo).port}`

/** `/<status>/same` and `/<status>/other` redirect; anything else answers 200. */
function upstream(): http.Server {
	return http.createServer((req, res) => {
		const [, status, where] = (req.url ?? "").split("/")
		let body = ""
		req.on("data", (c: Buffer) => {
			body += c.toString()
		})
		req.on("end", () => {
			if (where) {
				const location = where === "other" ? `${base(other)}/end` : "/end"
				res.writeHead(Number(status), { location }).end()
				return
			}
			const { "x-api-key": key, authorization: auth, accept } = req.headers
			seen.push({ method: req.method, key, auth, accept, body })
			res.end("done")
		})
	})
}

async function relay(url: string): Promise<{ status: number; body: string }> {
	const request = JSON.stringify({ url, method: "POST", headers: HEADERS, body: "payload" })
	return send(proxy, "POST", "/http-request", {}, request)
}

beforeAll(async () => {
	vi.spyOn(console, "log").mockImplementation((...a: unknown[]) => {
		logged.push(a.join(" "))
	})
	proxy = await listening(createProxyServer())
	api = await listening(upstream())
	other = await listening(upstream())
})
beforeEach(() => {
	seen = []
	logged = []
})
afterAll(async () => {
	vi.restoreAllMocks()
	await Promise.all([proxy, api, other].map(close))
})

describe("POST /http-request", () => {
	it("keeps the headers on a redirect within the origin", async () => {
		expect(await relay(`${base(api)}/307/same`)).toMatchObject({ status: 200, body: "done" })
		expect(seen).toEqual([
			{ method: "POST", key: "k", auth: "Bearer t", accept: "text/plain", body: "payload" },
		])
	})

	it("leaves credentials behind when a redirect goes to another origin", async () => {
		for (const status of [301, 302, 303, 307, 308]) await relay(`${base(api)}/${status}/other`)
		expect(seen.map((s) => s.method)).toEqual(["GET", "GET", "GET", "POST", "POST"])
		for (const s of seen) {
			expect(s).toMatchObject({ key: undefined, auth: undefined, accept: "text/plain" })
		}
	})

	it("logs neither the path nor the query, which can hold a secret", async () => {
		await relay(`${base(api)}/hook-secret?key=query-secret`)
		expect(logged.join("\n")).toContain(`[http-request] POST ${base(api)}`)
		expect(logged.join("\n")).not.toMatch(/hook-secret|query-secret/)
	})
})
