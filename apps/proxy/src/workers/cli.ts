import { exec } from "node:child_process"
import { homedir } from "node:os"
import { promisify } from "node:util"
import type { WorkerJob } from "../worker.js"
import { interpolate, redactSecrets, resolvePlaceholder } from "../worker.js"
import { assertAllowedCommands, bindCommand } from "./shell-template.js"

const execAsync = promisify(exec)

export const JOB_TYPE = "io.bpmnkit:cli:1"

/**
 * CLI worker — runs a shell command and returns stdout/stderr/exitCode.
 *
 * Task headers:
 *   command       (required) — shell command, supports {{varName}} and {{secrets.NAME}} interpolation;
 *                              values reach the shell as environment variables, never as shell text
 *   cwd           (optional) — working directory; default ~
 *   timeout       (optional) — timeout in seconds; default 60
 *   ignoreExitCode (optional) — "true" to complete even on non-zero exit; default false
 *   resultVariable (optional) — if set, wraps result under this key; default outputs at root
 */
export async function handle(job: WorkerJob): Promise<Record<string, unknown>> {
	const commandTemplate = job.customHeaders.command
	if (!commandTemplate) {
		throw new Error('CLI worker requires a "command" task header')
	}

	const cwd = job.customHeaders.cwd
		? expandHome(interpolate(job.customHeaders.cwd, job.variables))
		: homedir()
	const timeoutSec = Number(job.customHeaders.timeout ?? "60")
	const ignoreExitCode = job.customHeaders.ignoreExitCode === "true"

	const resolve = (key: string) => resolvePlaceholder(key, job.variables)

	const allowed = process.env.BPMNKIT_CLI_ALLOWED
	if (allowed) {
		const prefixes = allowed
			.split(",")
			.map((s) => s.trim())
			.filter(Boolean)
		try {
			assertAllowedCommands(commandTemplate, resolve, prefixes)
		} catch (err) {
			throw new Error(redactSecrets(job, err instanceof Error ? err.message : String(err)))
		}
	}

	const { command, env } = bindCommand(commandTemplate, resolve)

	console.log(`[worker:cli] running: ${commandTemplate}`)

	let stdout = ""
	let stderr = ""
	let exitCode = 0

	try {
		const result = await execAsync(command, {
			cwd,
			timeout: timeoutSec * 1000,
			shell: "/bin/sh",
			env: { ...process.env, ...env },
		})
		stdout = result.stdout
		stderr = result.stderr
	} catch (err) {
		const e = err as { stdout?: string; stderr?: string; code?: number; message?: string }
		stdout = e.stdout ?? ""
		stderr = e.stderr ?? e.message ?? String(err)
		exitCode = e.code ?? 1

		if (!ignoreExitCode) {
			const output = redactSecrets(job, stderr.trim() || stdout.trim())
			throw new Error(`Command exited with code ${exitCode}: ${output}`)
		}
	}

	const result: Record<string, unknown> = { stdout, stderr, exitCode }

	const rv = job.customHeaders.resultVariable
	if (rv) return { [rv]: result }
	return result
}

function expandHome(p: string): string {
	if (p === "~" || p.startsWith("~/")) return homedir() + p.slice(1)
	return p
}
