export interface TokenRow {
	id: string
	name: string
	hash: string
	prefix: string
	scopes: string
	created_by: string | null
	created_at: number
	last_used_at: number | null
	expires_at: number | null
	revoked_at: number | null
}

export async function insertToken(db: D1Database, r: TokenRow): Promise<void> {
	await db
		.prepare(
			"INSERT INTO tokens (id, name, hash, prefix, scopes, created_by, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
		)
		.bind(r.id, r.name, r.hash, r.prefix, r.scopes, r.created_by, r.created_at, r.expires_at)
		.run()
}

export function tokenByHash(db: D1Database, hash: string): Promise<TokenRow | null> {
	return db.prepare("SELECT * FROM tokens WHERE hash = ?").bind(hash).first<TokenRow>()
}

export async function touchToken(db: D1Database, id: string, now: number): Promise<void> {
	await db
		.prepare(
			"UPDATE tokens SET last_used_at = ? WHERE id = ? AND (last_used_at IS NULL OR last_used_at <= ?)",
		)
		.bind(now, id, now - 60_000)
		.run()
}

export async function allTokens(db: D1Database): Promise<TokenRow[]> {
	const r = await db
		.prepare("SELECT * FROM tokens ORDER BY created_at DESC, id DESC")
		.all<TokenRow>()
	return r.results
}

export async function markRevoked(db: D1Database, id: string, now: number): Promise<boolean> {
	const r = await db
		.prepare("UPDATE tokens SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL")
		.bind(now, id)
		.run()
	return (r.meta.changes ?? 0) > 0
}
