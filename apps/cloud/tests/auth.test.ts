type Jwk = JsonWebKey & { kid?: string }
import { describe, expect, it } from "vitest"
import { CachedJwks, verifyAccessJwt } from "../src/auth/access.js"
import type { JwksSource } from "../src/auth/types.js"
import type { Deps } from "../src/deps.js"
import { createApp } from "../src/worker.js"
import { BOOTSTRAP, ORIGIN, testEnv } from "./helpers/env.js"

const NOW = 1_800_000_000_000
const AUD = "aud-1"
const TEAM = "team.cloudflareaccess.com"
const ISS = `https://${TEAM}`

const b64u = (b: ArrayBuffer | Uint8Array | string) => {
	const bytes = typeof b === "string" ? new TextEncoder().encode(b) : new Uint8Array(b)
	return btoa(String.fromCharCode(...bytes))
		.replace(/\+/g, "-")
		.replace(/\//g, "_")
		.replace(/=+$/, "")
}

async function keypair() {
	const pair = (await crypto.subtle.generateKey(
		{
			name: "RSASSA-PKCS1-v1_5",
			modulusLength: 2048,
			publicExponent: new Uint8Array([1, 0, 1]),
			hash: "SHA-256",
		},
		true,
		["sign", "verify"],
	)) as CryptoKeyPair
	const jwk = (await crypto.subtle.exportKey("jwk", pair.publicKey)) as JsonWebKey
	return { priv: pair.privateKey, jwk }
}

async function sign(
	priv: CryptoKey,
	claims: Record<string, unknown>,
	header: Record<string, unknown> = { alg: "RS256", kid: "k1" },
) {
	const data = `${b64u(JSON.stringify(header))}.${b64u(JSON.stringify(claims))}`
	const sig = await crypto.subtle.sign("RSASSA-PKCS1-v1_5", priv, new TextEncoder().encode(data))
	return `${data}.${b64u(sig)}`
}

const good = {
	aud: [AUD],
	iss: ISS,
	exp: NOW / 1000 + 600,
	email: "a@b.test",
	sub: "user-1",
}

async function setup() {
	const { priv, jwk } = await keypair()
	const jwks: JwksSource = { keys: async () => [{ ...jwk, kid: "k1", alg: "RS256", use: "sig" }] }
	const opts = { jwks, audience: AUD, issuer: ISS, now: NOW }
	return { priv, jwks, opts }
}

describe("verifyAccessJwt", () => {
	it("accepts a valid token", async () => {
		const { priv, opts } = await setup()
		expect(await verifyAccessJwt(await sign(priv, good), opts)).toEqual({
			kind: "access",
			email: "a@b.test",
			sub: "user-1",
		})
	})
	it("accepts a string aud", async () => {
		const { priv, opts } = await setup()
		expect(await verifyAccessJwt(await sign(priv, { ...good, aud: AUD }), opts)).not.toBeNull()
	})
	it("rejects wrong aud, iss, expiry, nbf and missing email", async () => {
		const { priv, opts } = await setup()
		for (const claims of [
			{ ...good, aud: ["other"] },
			{ ...good, iss: "https://evil.test" },
			{ ...good, exp: NOW / 1000 - 1 },
			{ ...good, nbf: NOW / 1000 + 3600 },
			{ ...good, email: undefined },
		]) {
			expect(await verifyAccessJwt(await sign(priv, claims), opts)).toBeNull()
		}
	})
	it("tolerates 60 s of nbf skew", async () => {
		const { priv, opts } = await setup()
		expect(
			await verifyAccessJwt(await sign(priv, { ...good, nbf: NOW / 1000 + 30 }), opts),
		).not.toBeNull()
	})
	it("rejects a bad signature", async () => {
		const { priv, opts } = await setup()
		const jwt = await sign(priv, good)
		const [h, p, s] = jwt.split(".")
		const tampered = `${h}.${b64u(JSON.stringify({ ...good, email: "x@y.test" }))}.${s}`
		expect(await verifyAccessJwt(tampered, opts)).toBeNull()
		const other = await keypair()
		expect(await verifyAccessJwt(await sign(other.priv, good), opts)).toBeNull()
		expect(p).toBeTruthy()
	})
	it("rejects unknown kid, alg none, other algs and garbage", async () => {
		const { priv, opts } = await setup()
		expect(
			await verifyAccessJwt(await sign(priv, good, { alg: "RS256", kid: "zzz" }), opts),
		).toBeNull()
		expect(
			await verifyAccessJwt(await sign(priv, good, { alg: "none", kid: "k1" }), opts),
		).toBeNull()
		expect(
			await verifyAccessJwt(await sign(priv, good, { alg: "HS256", kid: "k1" }), opts),
		).toBeNull()
		for (const junk of [
			"",
			"a.b",
			"a.b.c",
			"....",
			"%%%.%%%.%%%",
			`${b64u("{}")}.${b64u("[]")}.x`,
		]) {
			expect(await verifyAccessJwt(junk, opts)).toBeNull()
		}
	})
	it("returns null when the key source throws", async () => {
		const { priv, opts } = await setup()
		const jwks: JwksSource = {
			keys: async () => {
				throw new Error("down")
			},
		}
		expect(await verifyAccessJwt(await sign(priv, good), { ...opts, jwks })).toBeNull()
	})
})

describe("CachedJwks", () => {
	function fake(keysets: Jwk[][]) {
		let calls = 0
		const fn = (async () => {
			const set = keysets[Math.min(calls, keysets.length - 1)]
			calls++
			return new Response(JSON.stringify({ keys: set }))
		}) as unknown as typeof fetch
		return { fn, calls: () => calls }
	}
	it("caches within the ttl and refetches after", async () => {
		const f = fake([[{ kid: "a", kty: "RSA" }]])
		let t = 0
		const jwks = new CachedJwks("http://x.test/certs", f.fn, 1000, () => t)
		await jwks.keys()
		await jwks.keys()
		expect(f.calls()).toBe(1)
		t = 1001
		await jwks.keys()
		expect(f.calls()).toBe(2)
	})
	it("refresh refetches regardless of the ttl", async () => {
		const f = fake([[{ kid: "a", kty: "RSA" }], [{ kid: "b", kty: "RSA" }]])
		const jwks = new CachedJwks("http://x.test/certs", f.fn)
		await jwks.keys()
		expect((await jwks.refresh()).map((k) => (k as Jwk).kid)).toEqual(["b"])
		expect((await jwks.keys()).map((k) => (k as Jwk).kid)).toEqual(["b"])
		expect(f.calls()).toBe(2)
	})
	it("verifier refetches once on an unknown kid", async () => {
		const { priv, jwk } = await keypair()
		const f = fake([[], [{ ...jwk, kid: "k1" }]])
		const jwks = new CachedJwks("http://x.test/certs", f.fn)
		const opts = { jwks, audience: AUD, issuer: ISS, now: NOW }
		expect(await verifyAccessJwt(await sign(priv, good), opts)).not.toBeNull()
		expect(f.calls()).toBe(2)
		expect(
			await verifyAccessJwt(await sign(priv, good, { alg: "RS256", kid: "zz" }), opts),
		).toBeNull()
		// Within the miss cooldown an unknown kid does not refetch again.
		expect(f.calls()).toBe(2)
	})
	it("refetches for an unknown kid at most once per cooldown", async () => {
		const f = fake([[{ kid: "a", kty: "RSA" }]])
		let t = 0
		const jwks = new CachedJwks("http://x.test/certs", f.fn, 10 * 60_000, () => t)
		await jwks.keys()
		await jwks.refreshOnMiss()
		await jwks.refreshOnMiss()
		expect(f.calls()).toBe(2)
		t = 30_000
		await jwks.refreshOnMiss()
		expect(f.calls()).toBe(3)
	})
	it("throws on a failed fetch", async () => {
		const jwks = new CachedJwks(
			"http://x.test/certs",
			(async () => new Response("no", { status: 500 })) as unknown as typeof fetch,
		)
		await expect(jwks.keys()).rejects.toThrow()
	})
})

describe("worker auth, CORS and routing", () => {
	async function app() {
		const { priv, jwks } = await setup()
		const deps: Deps = { now: () => NOW, id: () => "01TEST", jwks }
		const env = testEnv({ ACCESS_TEAM_DOMAIN: TEAM, ACCESS_AUD: AUD })
		const call = (path: string, init: RequestInit = {}) =>
			createApp(deps).fetch(new Request(`http://cloud.test${path}`, init), env)
		return { priv, call }
	}

	it("health is public", async () => {
		const { call } = await app()
		const r = await call("/health")
		expect(r.status).toBe(200)
		expect(await r.json()).toEqual({ ok: true })
	})
	it("whoami with an Access header", async () => {
		const { priv, call } = await app()
		const r = await call("/whoami", {
			headers: { "cf-access-jwt-assertion": await sign(priv, good) },
		})
		expect(r.status).toBe(200)
		expect(await r.json()).toEqual({
			kind: "access",
			email: "a@b.test",
			scopes: ["admin", "build", "deploy", "c8:*"],
		})
	})
	it("refuses an Access cookie sent from another site (CSRF)", async () => {
		const { priv, call } = await app()
		const jwt = await sign(priv, good)
		const from = async (origin: string) =>
			(
				await call("/whoami", {
					headers: { "cf-access-jwt-assertion": jwt, origin },
				})
			).status
		expect(await from("https://evil.test")).toBe(401)
		expect(await from(ORIGIN)).toBe(200)
	})
	it("a malformed escape in a path parameter is not a 500", async () => {
		const { call } = await app()
		const r = await call("/builds/%E0%A4%A", { headers: { authorization: `Bearer ${BOOTSTRAP}` } })
		expect(r.status).toBe(404)
	})
	it("whoami with bootstrap", async () => {
		const { call } = await app()
		const r = await call("/whoami", { headers: { authorization: `Bearer ${BOOTSTRAP}` } })
		expect(await r.json()).toEqual({
			kind: "bootstrap",
			scopes: ["admin", "build", "deploy", "c8:*"],
		})
	})
	it("401 problem without credentials or with a bad JWT", async () => {
		const { call } = await app()
		for (const headers of [
			{},
			{ "cf-access-jwt-assertion": "junk" },
			{ authorization: "Bearer nope" },
		]) {
			const r = await call("/whoami", { headers: headers as HeadersInit })
			expect(r.status).toBe(401)
			expect(r.headers.get("content-type")).toContain("application/problem+json")
		}
	})
	it("bk_ token works as bearer and enforces scope", async () => {
		const { call } = await app()
		const admin = { authorization: `Bearer ${BOOTSTRAP}`, "content-type": "application/json" }
		const mk = async (scopes: string[]) =>
			(
				(await (
					await call("/tokens", {
						method: "POST",
						headers: admin,
						body: JSON.stringify({ name: "t", scopes }),
					})
				).json()) as { secret: string }
			).secret
		const build = await mk(["build"])
		const w = await call("/whoami", { headers: { authorization: `Bearer ${build}` } })
		expect(await w.json()).toMatchObject({ kind: "token", name: "t", scopes: ["build"] })
		const r = await call("/tokens", { headers: { authorization: `Bearer ${build}` } })
		expect(r.status).toBe(403)
	})
	it("CORS preflight and headers", async () => {
		const { call } = await app()
		const ok = await call("/tokens", { method: "OPTIONS", headers: { origin: ORIGIN } })
		expect(ok.status).toBe(204)
		expect(ok.headers.get("access-control-allow-origin")).toBe(ORIGIN)
		expect(ok.headers.get("access-control-allow-headers")).toContain("authorization")
		expect(
			(await call("/tokens", { method: "OPTIONS", headers: { origin: "http://evil.test" } }))
				.status,
		).toBe(403)
		expect(
			(await call("/health", { headers: { origin: ORIGIN } })).headers.get(
				"access-control-allow-origin",
			),
		).toBe(ORIGIN)
		expect(
			(await call("/health", { headers: { origin: "http://evil.test" } })).headers.get(
				"access-control-allow-origin",
			),
		).toBeNull()
	})
	it("404 and 405 are problems", async () => {
		const { call } = await app()
		const nf = await call("/nope")
		expect(nf.status).toBe(404)
		expect(nf.headers.get("content-type")).toContain("application/problem+json")
		const na = await call("/health", { method: "POST" })
		expect(na.status).toBe(405)
		expect(na.headers.get("content-type")).toContain("application/problem+json")
	})
})
