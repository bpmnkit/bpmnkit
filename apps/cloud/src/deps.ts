import type { JwksSource } from "./auth/types.js"
import type { Env } from "./env.js"
import type { FlyApi } from "./fly/index.js"
import { ulid } from "./ids.js"

/** What tests replace: clock, id source, Access keys. */
export interface Deps {
	now(): number
	id(): string
	/** Null when Access is not configured. */
	jwks: JwksSource | null
	/** Fly client factory; absent = the real API with `FLY_API_TOKEN` (503 without it). Tests inject `FakeFly`. */
	fly?: (env: Env) => FlyApi
	/** Waits between polls (health checks, SSE); absent = `setTimeout`. Tests no-op it. */
	sleep?: (ms: number) => Promise<void>
}

export function defaultDeps(jwks: JwksSource | null): Deps {
	return { now: () => Date.now(), id: () => ulid(), jwks }
}
