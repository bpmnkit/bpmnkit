import {
	type TokenRow,
	allTokens,
	insertToken,
	markRevoked,
	tokenByHash,
	touchToken,
} from "../db/tokens.js"
import { secret as newSecret, sha256Hex } from "../ids.js"
import type { Principal, Scope } from "./types.js"

export interface TokenView {
	id: string
	name: string
	scopes: Scope[]
	prefix: string
	createdAt: number
	createdBy: string | null
	lastUsedAt: number | null
	expiresAt: number | null
	revokedAt: number | null
}

const C8 = /^c8:[a-z0-9-]{1,32}$/

export function isScope(s: unknown): s is Scope {
	return s === "admin" || s === "build" || s === "deploy" || (typeof s === "string" && C8.test(s))
}

function view(r: TokenRow): TokenView {
	return {
		id: r.id,
		name: r.name,
		scopes: JSON.parse(r.scopes) as Scope[],
		prefix: r.prefix,
		createdAt: r.created_at,
		createdBy: r.created_by,
		lastUsedAt: r.last_used_at,
		expiresAt: r.expires_at,
		revokedAt: r.revoked_at,
	}
}

/** The secret is returned here and never again: only its SHA-256 is stored. */
export async function createToken(
	db: D1Database,
	o: {
		name: string
		scopes: readonly Scope[]
		createdBy: string | null
		expiresAt?: number | null
		now: number
		id: string
	},
): Promise<{ token: TokenView; secret: string }> {
	if (o.scopes.length === 0 || !o.scopes.every(isScope)) throw new Error("invalid scopes")
	const secret = newSecret("bk_")
	const row: TokenRow = {
		id: o.id,
		name: o.name,
		hash: await sha256Hex(secret),
		prefix: secret.slice(0, 8),
		scopes: JSON.stringify(o.scopes),
		created_by: o.createdBy,
		created_at: o.now,
		last_used_at: null,
		expires_at: o.expiresAt ?? null,
		revoked_at: null,
	}
	await insertToken(db, row)
	return { token: view(row), secret }
}

export async function lookupToken(
	db: D1Database,
	secret: string,
	now: number,
): Promise<Principal | null> {
	const row = await tokenByHash(db, await sha256Hex(secret))
	if (!row || row.revoked_at !== null) return null
	if (row.expires_at !== null && row.expires_at <= now) return null
	// Throttled so a busy job worker does not write to D1 on every request.
	await touchToken(db, row.id, now)
	return { kind: "token", tokenId: row.id, name: row.name, scopes: view(row).scopes }
}

export async function listTokens(db: D1Database): Promise<TokenView[]> {
	return (await allTokens(db)).map(view)
}

export function revokeToken(db: D1Database, id: string, now: number): Promise<boolean> {
	return markRevoked(db, id, now)
}
