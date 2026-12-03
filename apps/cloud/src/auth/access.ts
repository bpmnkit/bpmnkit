// STUB — replaced by the auth implementation.
import type { JwksSource, Principal } from "./types.js"

export class CachedJwks implements JwksSource {
	constructor(readonly url: string) {}
	async keys(): Promise<readonly JsonWebKey[]> {
		return []
	}
}

export async function verifyAccessJwt(
	_jwt: string,
	_o: { jwks: JwksSource; audience: string; issuer: string; now: number },
): Promise<Principal | null> {
	return null
}
