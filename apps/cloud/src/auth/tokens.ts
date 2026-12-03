// STUB — replaced by the auth implementation.
import type { Principal } from "./types.js"

export async function lookupToken(
	_db: D1Database,
	_secret: string,
	_now: number,
): Promise<Principal | null> {
	return null
}
