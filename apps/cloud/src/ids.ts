/** ULIDs, random secrets and hashing on WebCrypto. */

const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"

export function ulid(now: number = Date.now(), random: Uint8Array = randomBytes(10)): string {
	let time = ""
	let t = now
	for (let i = 0; i < 10; i++) {
		time = CROCKFORD[t % 32] + time
		t = Math.floor(t / 32)
	}
	let rand = ""
	let acc = 0
	let bits = 0
	for (const byte of random) {
		acc = (acc << 8) | byte
		bits += 8
		while (bits >= 5) {
			bits -= 5
			rand += CROCKFORD[(acc >> bits) & 31]
		}
	}
	return time + rand.slice(0, 16)
}

export function randomBytes(n: number): Uint8Array {
	return crypto.getRandomValues(new Uint8Array(n))
}

export function hex(bytes: ArrayBuffer | Uint8Array): string {
	const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes)
	let out = ""
	for (const b of view) out += b.toString(16).padStart(2, "0")
	return out
}

export async function sha256Hex(data: string | ArrayBuffer | Uint8Array): Promise<string> {
	const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data
	return hex(await crypto.subtle.digest("SHA-256", bytes))
}

/** A random secret with a readable prefix, e.g. `bk_…`, `bkb_…` (build), `bkd_…` (deployment). */
export function secret(prefix: string): string {
	return prefix + hex(randomBytes(24))
}
