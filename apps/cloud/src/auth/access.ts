import type { JwksSource, Principal } from "./types.js"

/** A key source that can be told to refetch (a kid it does not know may mean a key rotation). */
export interface RefreshableJwks extends JwksSource {
	refresh(): Promise<readonly JsonWebKey[]>
	/** Refetch for an unknown kid, at most once per cooldown; otherwise the cached keys. */
	refreshOnMiss(): Promise<readonly JsonWebKey[]>
}

/** Forged kids must not turn every request into a JWKS fetch. */
const MISS_REFRESH_COOLDOWN_MS = 30_000

/** Keys of the Access team, cached; Cloudflare rotates them rarely, so 10 minutes is plenty. */
export class CachedJwks implements RefreshableJwks {
	private cached: readonly JsonWebKey[] = []
	private fetchedAt = Number.NEGATIVE_INFINITY
	private missRefreshAt = Number.NEGATIVE_INFINITY

	constructor(
		readonly url: string,
		private readonly fetchFn: typeof fetch = fetch,
		private readonly ttlMs = 10 * 60_000,
		private readonly clock: () => number = Date.now,
	) {}

	async keys(): Promise<readonly JsonWebKey[]> {
		if (this.clock() - this.fetchedAt >= this.ttlMs) return this.refresh()
		return this.cached
	}

	async refreshOnMiss(): Promise<readonly JsonWebKey[]> {
		if (this.clock() - this.missRefreshAt < MISS_REFRESH_COOLDOWN_MS) return this.cached
		this.missRefreshAt = this.clock()
		return this.refresh()
	}

	async refresh(): Promise<readonly JsonWebKey[]> {
		const res = await this.fetchFn(this.url)
		if (!res.ok) throw new Error(`jwks fetch failed: ${res.status}`)
		const body = (await res.json()) as { keys?: JsonWebKey[] }
		this.cached = Array.isArray(body.keys) ? body.keys : []
		this.fetchedAt = this.clock()
		return this.cached
	}
}

function isRefreshable(j: JwksSource): j is RefreshableJwks {
	return typeof (j as Partial<RefreshableJwks>).refreshOnMiss === "function"
}

interface VerifyOptions {
	jwks: JwksSource
	audience: string
	issuer: string
	now: number
}

const SKEW_S = 60

function decodeB64u(s: string): Uint8Array {
	const b = atob(s.replace(/-/g, "+").replace(/_/g, "/"))
	return Uint8Array.from(b, (c) => c.charCodeAt(0))
}

function parseJson(s: string): unknown {
	return JSON.parse(new TextDecoder().decode(decodeB64u(s)))
}

function isRecord(v: unknown): v is Record<string, unknown> {
	return typeof v === "object" && v !== null && !Array.isArray(v)
}

/** Verifies a Cloudflare Access JWT (RS256). Anything unexpected is "not authenticated", never a throw. */
export async function verifyAccessJwt(jwt: string, o: VerifyOptions): Promise<Principal | null> {
	try {
		const parts = jwt.split(".")
		if (parts.length !== 3) return null
		const [h, p, s] = parts as [string, string, string]
		const header = parseJson(h)
		const claims = parseJson(p)
		if (!isRecord(header) || !isRecord(claims)) return null
		if (header.alg !== "RS256" || typeof header.kid !== "string") return null

		const find = (keys: readonly JsonWebKey[]) =>
			keys.find((k) => (k as { kid?: string }).kid === header.kid && k.kty === "RSA")
		let jwk = find(await o.jwks.keys())
		// A miss may be a key rotation; the cooldown keeps a stream of forged kids to one fetch.
		if (!jwk && isRefreshable(o.jwks)) jwk = find(await o.jwks.refreshOnMiss())
		if (!jwk) return null
		const key = await crypto.subtle.importKey(
			"jwk",
			jwk,
			{ name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
			false,
			["verify"],
		)
		const ok = await crypto.subtle.verify(
			"RSASSA-PKCS1-v1_5",
			key,
			decodeB64u(s),
			new TextEncoder().encode(`${h}.${p}`),
		)
		if (!ok) return null

		const aud = Array.isArray(claims.aud) ? claims.aud : [claims.aud]
		if (!aud.includes(o.audience) || claims.iss !== o.issuer) return null
		const nowS = o.now / 1000
		if (typeof claims.exp !== "number" || claims.exp <= nowS) return null
		if (claims.nbf !== undefined && (typeof claims.nbf !== "number" || claims.nbf > nowS + SKEW_S))
			return null
		if (typeof claims.email !== "string" || claims.email === "") return null
		return {
			kind: "access",
			email: claims.email,
			sub: typeof claims.sub === "string" ? claims.sub : "",
		}
	} catch {
		return null
	}
}
