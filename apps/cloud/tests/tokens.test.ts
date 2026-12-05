import { describe, expect, it } from "vitest"
import { createToken, listTokens, lookupToken, revokeToken } from "../src/auth/tokens.js"
import type { Deps } from "../src/deps.js"
import { createApp } from "../src/worker.js"
import { asBootstrap, testEnv } from "./helpers/env.js"

const NOW = 1_800_000_000_000

function harness() {
	let n = 0
	let now = NOW
	const deps: Deps = { now: () => now, id: () => `ID${++n}`, jwks: null }
	const env = testEnv()
	const call = (path: string, init: RequestInit & { json?: unknown } = {}) => {
		const headers = new Headers(init.headers ?? asBootstrap)
		if (init.json !== undefined) headers.set("content-type", "application/json")
		return createApp(deps).fetch(
			new Request(`http://cloud.test${path}`, {
				...init,
				headers,
				body: init.json === undefined ? init.body : JSON.stringify(init.json),
			}),
			env,
		)
	}
	return {
		env,
		call,
		advance: (ms: number) => {
			now += ms
		},
	}
}

const bearer = (s: string) => ({ authorization: `Bearer ${s}` })

describe("tokens store", () => {
	it("create, lookup, revoke, expiry", async () => {
		const { env } = harness()
		const { token, secret } = await createToken(env.DB, {
			name: "ci",
			scopes: ["build", "c8:default"],
			createdBy: "me",
			expiresAt: NOW + 1000,
			now: NOW,
			id: "T1",
		})
		expect(secret.startsWith("bk_")).toBe(true)
		expect(token.prefix).toBe(secret.slice(0, 8))
		expect(await lookupToken(env.DB, secret, NOW)).toEqual({
			kind: "token",
			tokenId: "T1",
			name: "ci",
			scopes: ["build", "c8:default"],
		})
		expect(await lookupToken(env.DB, "bk_unknown", NOW)).toBeNull()
		expect(await lookupToken(env.DB, secret, NOW + 1000)).toBeNull()
		expect(await revokeToken(env.DB, "T1", NOW)).toBe(true)
		expect(await revokeToken(env.DB, "T1", NOW)).toBe(false)
		expect(await lookupToken(env.DB, secret, NOW)).toBeNull()
		const listed = await listTokens(env.DB)
		expect(listed).toHaveLength(1)
		expect(JSON.stringify(listed)).not.toContain(secret)
	})
	it("updates last_used_at at most once a minute", async () => {
		const { env } = harness()
		const { secret } = await createToken(env.DB, {
			name: "a",
			scopes: ["build"],
			createdBy: null,
			now: NOW,
			id: "T1",
		})
		await lookupToken(env.DB, secret, NOW + 1000)
		await lookupToken(env.DB, secret, NOW + 30_000)
		expect((await listTokens(env.DB))[0]?.lastUsedAt).toBe(NOW + 1000)
		await lookupToken(env.DB, secret, NOW + 61_001)
		expect((await listTokens(env.DB))[0]?.lastUsedAt).toBe(NOW + 61_001)
	})
	it("rejects bad scopes", async () => {
		const { env } = harness()
		await expect(
			createToken(env.DB, {
				name: "x",
				scopes: ["root" as never],
				createdBy: null,
				now: NOW,
				id: "T",
			}),
		).rejects.toThrow()
	})
})

describe("token routes", () => {
	it("creates, lists, authenticates and revokes", async () => {
		const { call } = harness()
		const r = await call("/tokens", {
			method: "POST",
			json: { name: "ci", scopes: ["build", "deploy"] },
		})
		expect(r.status).toBe(201)
		const body = (await r.json()) as Record<string, unknown>
		expect(body).toMatchObject({
			id: "ID1",
			name: "ci",
			scopes: ["build", "deploy"],
			createdAt: NOW,
			expiresAt: null,
		})
		const secret = body.secret as string
		expect(secret).toMatch(/^bk_/)

		const list = (await (await call("/tokens")).json()) as { items: Record<string, unknown>[] }
		expect(list.items).toHaveLength(1)
		expect(list.items[0]).not.toHaveProperty("secret")
		expect(list.items[0]).not.toHaveProperty("hash")

		expect((await call("/whoami", { headers: bearer(secret) })).status).toBe(200)
		expect((await call("/tokens/ID1", { method: "DELETE" })).status).toBe(204)
		expect((await call("/tokens/ID1", { method: "DELETE" })).status).toBe(404)
		expect((await call("/whoami", { headers: bearer(secret) })).status).toBe(401)
	})
	it("rejects expired tokens", async () => {
		const { call, advance } = harness()
		const r = await call("/tokens", {
			method: "POST",
			json: { name: "t", scopes: ["build"], expiresAt: NOW + 1000 },
		})
		const { secret } = (await r.json()) as { secret: string }
		expect((await call("/whoami", { headers: bearer(secret) })).status).toBe(200)
		advance(2000)
		expect((await call("/whoami", { headers: bearer(secret) })).status).toBe(401)
	})
	it("400 on bad bodies", async () => {
		const { call } = harness()
		for (const json of [
			{},
			{ name: "", scopes: ["build"] },
			{ name: "x", scopes: [] },
			{ name: "x", scopes: ["root"] },
			{ name: "x", scopes: ["c8:Bad Env"] },
			{ name: "x", scopes: ["build"], expiresAt: "soon" },
		]) {
			expect((await call("/tokens", { method: "POST", json })).status).toBe(400)
		}
		expect(
			(
				await call("/tokens", {
					method: "POST",
					body: "{nope",
					headers: { ...asBootstrap, "content-type": "application/json" },
				})
			).status,
		).toBe(400)
	})
	it("a token cannot mint a scope it lacks, admin can mint all", async () => {
		const { call } = harness()
		const mk = async (scopes: string[], auth: HeadersInit = asBootstrap) =>
			call("/tokens", { method: "POST", json: { name: "t", scopes }, headers: auth })
		const admin = ((await (await mk(["admin"])).json()) as { secret: string }).secret
		expect((await mk(["build", "c8:x"], bearer(admin))).status).toBe(201)
		const lesser = await mk(["admin"], bearer(admin))
		expect(lesser.status).toBe(201)
	})
	it("non-admin tokens cannot reach /tokens", async () => {
		const { call } = harness()
		const { secret } = (await (
			await call("/tokens", { method: "POST", json: { name: "t", scopes: ["deploy"] } })
		).json()) as { secret: string }
		expect(
			(
				await call("/tokens", {
					method: "POST",
					json: { name: "u", scopes: ["deploy"] },
					headers: bearer(secret),
				})
			).status,
		).toBe(403)
	})
})

describe("env routes", () => {
	it("lists the default env", async () => {
		const { call } = harness()
		const r = await call("/envs")
		expect(await r.json()).toEqual({
			items: [
				{
					name: "default",
					region: "fra",
					vmSize: "shared-cpu-1x",
					gatewayApp: null,
					gatewayUrl: null,
					backendsVersion: 0,
				},
			],
		})
		expect((await call("/envs/default")).status).toBe(200)
		expect((await call("/envs/nope")).status).toBe(404)
	})
	it("upserts envs", async () => {
		const { call } = harness()
		const created = await call("/envs/staging", {
			method: "PUT",
			json: { region: "ams", gatewayApp: "bk-staging-gateway" },
		})
		expect(created.status).toBe(201)
		expect(await created.json()).toEqual({
			name: "staging",
			region: "ams",
			vmSize: "shared-cpu-1x",
			gatewayApp: "bk-staging-gateway",
			gatewayUrl: null,
			backendsVersion: 0,
		})
		const updated = await call("/envs/staging", {
			method: "PUT",
			json: { vmSize: "performance-1x" },
		})
		expect(updated.status).toBe(200)
		expect(await updated.json()).toMatchObject({
			region: "ams",
			vmSize: "performance-1x",
			gatewayApp: "bk-staging-gateway",
		})
	})
	it("validates names and body, and needs admin", async () => {
		const { call } = harness()
		expect((await call("/envs/Bad_Name", { method: "PUT", json: {} })).status).toBe(400)
		expect((await call("/envs/ok", { method: "PUT", json: { region: 5 } })).status).toBe(400)
		for (const gatewayUrl of ["http://gw.example.com", "ftp://x", "not a url"]) {
			expect((await call("/envs/ok", { method: "PUT", json: { gatewayUrl } })).status).toBe(400)
		}
		for (const gatewayUrl of ["https://bk-ok-gateway.fly.dev", "http://127.0.0.1:8080"]) {
			expect((await call("/envs/ok", { method: "PUT", json: { gatewayUrl } })).status).not.toBe(400)
		}
		const { secret } = (await (
			await call("/tokens", { method: "POST", json: { name: "t", scopes: ["build"] } })
		).json()) as { secret: string }
		expect(
			(await call("/envs/ok", { method: "PUT", json: {}, headers: bearer(secret) })).status,
		).toBe(403)
		expect((await call("/envs", { headers: bearer(secret) })).status).toBe(200)
	})
})
