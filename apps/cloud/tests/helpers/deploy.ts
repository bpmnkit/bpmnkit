import { finishBuild, insertBuild } from "../../src/db/builds.js"
import type { Env } from "../../src/env.js"
import { sha256Hex } from "../../src/ids.js"

/** A `succeeded` build whose artifact bytes are in R2; the artifact sha is that of `bytes`. */
export async function seedBuild(
	env: Env & { bucket: { put(k: string, v: string): Promise<unknown> } },
	opts: {
		id: string
		processId?: string
		definitionHash?: string
		modelHash?: string
		bytes?: string
		status?: "succeeded" | "failed"
	},
): Promise<{ id: string; sha: string }> {
	const bytes = opts.bytes ?? `ELF-${opts.id}`
	const sha = await sha256Hex(bytes)
	await insertBuild(env.DB, {
		id: opts.id,
		profile: "cloud",
		sourceHash: `src-${opts.id}`,
		modelHash: opts.modelHash ?? `model-${opts.id}`,
		toolchain: "test-lock",
		createdBy: null,
		createdAt: 1,
	})
	const ok = (opts.status ?? "succeeded") === "succeeded"
	await finishBuild(env.DB, opts.id, {
		status: ok ? "succeeded" : "failed",
		artifact: ok ? sha : null,
		definitionHash: ok ? (opts.definitionHash ?? `def-${opts.id}`) : null,
		processIds: ok ? [opts.processId ?? "order"] : [],
		jobTypes: [],
		diagnostics: [],
		durationMs: 1,
	})
	await env.bucket.put(`artifacts/${sha}`, bytes)
	return { id: opts.id, sha }
}
