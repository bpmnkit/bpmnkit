import type { WorkerJob } from "../worker.js"

export const JOB_TYPE = "io.bpmnkit:js:1"

const TIMEOUT_MS = 10_000

/**
 * JavaScript eval worker — evaluates an expression with process variables in scope.
 *
 * Task headers:
 *   expression     (required) — JS expression; receives `variables` object in scope
 *   resultVariable (optional) — variable name to store result; default "result"
 *
 * Example expression:  variables.items.filter(x => x.score > 0.5).length
 */
export async function handle(job: WorkerJob): Promise<Record<string, unknown>> {
	const expression = job.customHeaders.expression
	if (!expression) {
		throw new Error('js worker requires an "expression" task header')
	}

	const resultVariable = job.customHeaders.resultVariable ?? "result"

	// Loaded on first use: isolated-vm is native, and the other workers do not need it.
	const { runSandboxed } = await import("../sandbox.js")
	// Outputs are sent as JSON, so serialising inside the sandbox loses nothing.
	const json = await runSandboxed(
		`return JSON.stringify((${expression}))`,
		{ data: { variables: job.variables } },
		TIMEOUT_MS,
	)

	return { [resultVariable]: typeof json === "string" ? JSON.parse(json) : undefined }
}
