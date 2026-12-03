import { beforeEach, describe, expect, it } from "vitest"
import { createToken } from "../src/auth/tokens.js"
import { createApp } from "../src/worker.js"
import { stubBuilder } from "./helpers/do.js"
import { ORIGIN, asBootstrap, testEnv } from "./helpers/env.js"

const BASE = "http://cloud.test"
const GW_TOKEN = "gw-secret"
const NOW = 1_800_000_000_000

type Handler = (request: Request) => Response | Promise<Response>

let upstream: Handler
let seen: Request[]
let env: ReturnType<typeof testEnv>
const app = createApp({ now: () => NOW, id: () => "ID", jwks: null })

beforeEach(() => {
	seen = []
	upstream = () => new Response("{}")
	env = testEnv({
		GATEWAY: stubBuilder((r) => {
			seen.push(r)
			return upstream(r)
		}),
		GATEWAY_TOKEN: GW_TOKEN,
	})
	env.DB.exec("UPDATE envs SET gateway_url = 'http://gw.test:8080/' WHERE name = 'default'")
})

const call = (path: string, init: RequestInit = {}, headers: HeadersInit = asBootstrap) => {
	const merged = new Headers(headers)
	for (const [k, v] of new Headers(init.headers)) merged.set(k, v)
	return app.fetch(new Request(BASE + path, { ...init, headers: merged }), env)
}

async function tokenFor(...scopes: ("c8:default" | "c8:other" | "build")[]): Promise<HeadersInit> {
	const { secret } = await createToken(env.DB, {
		name: "t",
		scopes,
		createdBy: "me",
		expiresAt: null,
		now: NOW,
		id: `T${scopes.join("")}`,
	})
	return { authorization: `Bearer ${secret}` }
}

describe("C8 gateway proxy", () => {
	it("forwards /c8/:env/v2/* with query and body", async () => {
		upstream = () => new Response('{"ok":1}', { status: 201, headers: { "x-up": "1" } })
		const res = await call("/c8/default/v2/jobs/search?a=1&b=x%20y", {
			method: "POST",
			body: '{"q":true}',
			headers: { ...asBootstrap, "content-type": "application/json" },
		})
		expect(res.status).toBe(201)
		expect(res.headers.get("x-up")).toBe("1")
		expect(await res.json()).toEqual({ ok: 1 })
		const req = seen[0] as Request
		expect(req.url).toBe("http://gw.test:8080/v2/jobs/search?a=1&b=x%20y")
		expect(req.method).toBe("POST")
		expect(await req.text()).toBe('{"q":true}')
		expect(req.headers.get("content-type")).toBe("application/json")
	})

	it("maps /api/* with x-profile to /v2/*", async () => {
		const res = await call("/api/process-instances/search", {
			method: "POST",
			body: "{}",
			headers: { ...asBootstrap, "x-profile": "cloud:default" },
		})
		expect(res.status).toBe(200)
		expect((seen[0] as Request).url).toBe("http://gw.test:8080/v2/process-instances/search")
	})

	it("rejects a missing or malformed x-profile with 400", async () => {
		expect((await call("/api/topology")).status).toBe(400)
		const bad = await call("/api/topology", { headers: { ...asBootstrap, "x-profile": "local" } })
		expect(bad.status).toBe(400)
		expect(bad.headers.get("content-type")).toContain("problem+json")
		expect(seen).toHaveLength(0)
	})

	it("enforces the c8:<env> scope on both forms", async () => {
		expect((await call("/c8/default/v2/topology", {}, {})).status).toBe(401)
		const other = await tokenFor("c8:other")
		expect((await call("/c8/default/v2/topology", {}, other)).status).toBe(403)
		const viaApi = await call("/api/topology", {}, { ...other, "x-profile": "cloud:default" })
		expect(viaApi.status).toBe(403)
		const ok = await tokenFor("c8:default")
		expect((await call("/c8/default/v2/topology", {}, ok)).status).toBe(200)
		expect((await call("/api/topology", {}, { ...ok, "x-profile": "cloud:default" })).status).toBe(
			200,
		)
		expect(seen).toHaveLength(2)
	})

	it("strips credentials and hop-by-hop headers, sets the service token", async () => {
		await call("/c8/default/v2/topology", {
			headers: {
				...asBootstrap,
				cookie: "s=1",
				"cf-access-jwt-assertion": "jwt",
				"x-profile": "cloud:default",
				connection: "keep-alive",
				accept: "application/json",
				"x-request-id": "r1",
			},
		})
		const h = (seen[0] as Request).headers
		expect(h.get("authorization")).toBe(`Bearer ${GW_TOKEN}`)
		for (const name of ["cookie", "cf-access-jwt-assertion", "x-profile"]) {
			expect(h.get(name)).toBeNull()
		}
		expect(h.get("accept")).toBe("application/json")
		expect(h.get("x-request-id")).toBe("r1")
	})

	it("sends no authorization when GATEWAY_TOKEN is unset", async () => {
		env.GATEWAY_TOKEN = undefined
		await call("/c8/default/v2/topology")
		expect((seen[0] as Request).headers.get("authorization")).toBeNull()
	})

	it("streams the response without buffering and applies CORS", async () => {
		let release!: () => void
		const gate = new Promise<void>((r) => {
			release = r
		})
		const enc = new TextEncoder()
		upstream = () =>
			new Response(
				new ReadableStream({
					async start(controller) {
						controller.enqueue(enc.encode("first"))
						await gate
						controller.enqueue(enc.encode("second"))
						controller.close()
					},
				}),
				{ headers: { "access-control-allow-origin": "*" } },
			)
		const res = await call("/c8/default/v2/jobs/activation", {
			method: "POST",
			body: "{}",
			headers: { ...asBootstrap, origin: ORIGIN },
		})
		expect(res.headers.get("access-control-allow-origin")).toBe(ORIGIN)
		const reader = (res.body as ReadableStream<Uint8Array>).getReader()
		const first = await reader.read()
		expect(new TextDecoder().decode(first.value)).toBe("first")
		release()
		const second = await reader.read()
		expect(new TextDecoder().decode(second.value)).toBe("second")
		expect((await reader.read()).done).toBe(true)
	})

	it("returns 404 for an unknown env", async () => {
		const res = await call("/c8/nope/v2/topology")
		expect(res.status).toBe(404)
	})

	it("returns 503 when the env has no gateway", async () => {
		env.DB.exec("INSERT INTO envs (name, created_at, updated_at) VALUES ('bare', 0, 0)")
		const res = await call("/c8/bare/v2/topology")
		expect(res.status).toBe(503)
		expect(res.headers.get("content-type")).toContain("problem+json")
	})

	it("returns 502 when the gateway is unreachable", async () => {
		upstream = () => {
			throw new TypeError("connect refused")
		}
		const res = await call("/c8/default/v2/topology")
		expect(res.status).toBe(502)
		expect(((await res.json()) as { title: string }).title).toBe("Bad Gateway")
	})
})

describe("GET /internal/backends", () => {
	const gw = { authorization: `Bearer ${GW_TOKEN}` }

	function seed(rows: [id: string, partition: number, status: string, url: string | null][]): void {
		env.DB.exec(
			"INSERT INTO builds (id, status, profile, source_hash, toolchain, created_at) VALUES ('b', 'succeeded', 'cloud', 'h', 't', 0)",
		)
		for (const [id, partition, status, url] of rows) {
			env.DB.exec(
				`INSERT INTO deployments (id, env, process_id, version, partition_id, build_id, artifact, definition_hash, status, url, created_at, updated_at)
				 VALUES ('${id}', 'default', 'p', 1, ${partition}, 'b', 'a', 'd', '${status}', ${url === null ? "NULL" : `'${url}'`}, 0, 0)`,
			)
		}
	}

	it("requires the service token; unset secret always denies", async () => {
		expect((await call("/internal/backends", {}, {})).status).toBe(401)
		expect((await call("/internal/backends", {}, { authorization: "Bearer nope" })).status).toBe(
			401,
		)
		// Bootstrap is not the gateway token.
		expect((await call("/internal/backends")).status).toBe(401)
		env.GATEWAY_TOKEN = undefined
		expect((await call("/internal/backends", {}, { authorization: "Bearer " })).status).toBe(401)
		expect((await call("/internal/backends", {}, gw)).status).toBe(401)
	})

	it("lists active and draining backends with url, ordered by partition", async () => {
		seed([
			["d3", 3, "active", "http://c.test"],
			["d1", 1, "draining", "http://a.test"],
			["d2", 2, "active", "http://b.test"],
			["d4", 4, "stopped", "http://x.test"],
			["d5", 5, "active", null],
			["d6", 6, "creating", "http://y.test"],
		])
		env.DB.exec("UPDATE envs SET backends_version = 7 WHERE name = 'default'")
		const res = await call("/internal/backends", {}, gw)
		expect(res.status).toBe(200)
		expect(res.headers.get("etag")).toBe('"default-7"')
		expect(await res.json()).toEqual({
			version: 7,
			backends: [
				{ url: "http://a.test", partitionId: 1, draining: true },
				{ url: "http://b.test", partitionId: 2, draining: false },
				{ url: "http://c.test", partitionId: 3, draining: false },
			],
		})
	})

	it("answers 304 on a matching If-None-Match and honours ?env=", async () => {
		const hit = await call("/internal/backends", {}, { ...gw, "if-none-match": '"default-0"' })
		expect(hit.status).toBe(304)
		const miss = await call("/internal/backends", {}, { ...gw, "if-none-match": '"default-1"' })
		expect(miss.status).toBe(200)
		env.DB.exec(
			"INSERT INTO envs (name, backends_version, created_at, updated_at) VALUES ('stage', 2, 0, 0)",
		)
		const stage = await call("/internal/backends?env=stage", {}, gw)
		expect(stage.headers.get("etag")).toBe('"stage-2"')
		expect(((await stage.json()) as { backends: unknown[] }).backends).toEqual([])
		expect((await call("/internal/backends?env=nope", {}, gw)).status).toBe(404)
	})
})
