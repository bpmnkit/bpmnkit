import type { Env } from "../../src/env.js"
import { migratedDb } from "./d1.js"
import { FakeR2 } from "./r2.js"

export const BOOTSTRAP = "bootstrap-secret"
export const ORIGIN = "http://studio.test"

/** An Env with real-SQL D1 and in-memory R2. BUILD_SESSION/BUILDER come from tests/helpers/do.ts when needed. */
export function testEnv(overrides: Partial<Env> = {}): Env & { bucket: FakeR2 } {
	const bucket = new FakeR2()
	return {
		DB: migratedDb(),
		BUCKET: bucket.asBinding(),
		BUILD_SESSION: undefined as unknown as DurableObjectNamespace,
		WAKER: undefined as unknown as DurableObjectNamespace,
		RUNNER_IMAGE: "registry.fly.io/bk-runner:test",
		BUILDER_URL: "http://builder.test",
		PUBLIC_URL: "http://cloud.test",
		CORS_ORIGIN: ORIGIN,
		TOOLCHAIN: "test-lock",
		BOOTSTRAP_TOKEN: BOOTSTRAP,
		...overrides,
		bucket,
	}
}

export const asBootstrap = { authorization: `Bearer ${BOOTSTRAP}` }
