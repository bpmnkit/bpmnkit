import type { JwksSource } from "./auth/types.js"
import { ulid } from "./ids.js"

/** What tests replace: clock, id source, Access keys. */
export interface Deps {
	now(): number
	id(): string
	/** Null when Access is not configured. */
	jwks: JwksSource | null
}

export function defaultDeps(jwks: JwksSource | null): Deps {
	return { now: () => Date.now(), id: () => ulid(), jwks }
}
