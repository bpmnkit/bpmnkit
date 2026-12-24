/**
 * Worker daemon — polls a local reebe instance for BPMN service task jobs and
 * dispatches them to built-in handlers (CLI, LLM, FS, JS).
 *
 * Activated on proxy startup; respects BPMNKIT_WORKERS=false to opt out. Serves a cluster
 * on another machine only with BPMNKIT_WORKERS_REMOTE=true.
 */
import { clusterApiUrl, getAuthHeader } from "@bpmnkit/profiles"
import { clusterFetch } from "./cluster-fetch.js"
import { onJobComplete, onJobFail, onJobStart } from "./routes/run-history.js"
import { getServedCluster } from "./worker-cluster.js"
import * as cliWorker from "./workers/cli.js"
import * as emailWorker from "./workers/email.js"
import * as fsWorker from "./workers/fs.js"
import * as httpWorker from "./workers/http.js"
import * as jsWorker from "./workers/js.js"
import * as llmWorker from "./workers/llm.js"

// ── Types ─────────────────────────────────────────────────────────────────────

export interface WorkerJob {
	jobKey: string
	type: string
	processInstanceKey: string
	elementInstanceKey: string
	variables: Record<string, unknown>
	customHeaders: Record<string, string>
}

type WorkerHandler = (job: WorkerJob) => Promise<Record<string, unknown>>

// ── Template variable interpolation ──────────────────────────────────────────

const VAR_RE = /\{\{([\w.]+)\}\}/g

/**
 * The value of one placeholder key (`varName` or `secrets.NAME`), if it has one.
 * Secrets are read from `process.env` (proxy runs in Node.js).
 */
export function resolvePlaceholder(key: string, vars: Record<string, unknown>): string | undefined {
	if (key.startsWith("secrets.")) return process.env[key.slice("secrets.".length)]
	const val = vars[key]
	return val !== undefined ? String(val) : undefined
}

/**
 * Replace `{{varName}}` and `{{secrets.NAME}}` placeholders in a string, in a
 * single pass. Pass `secrets: false` when the template is itself a variable's
 * value, or when the result is shown: secret placeholders then stay as they are.
 */
export function interpolate(
	template: string,
	vars: Record<string, unknown>,
	{ secrets = true }: { secrets?: boolean } = {},
): string {
	return template.replace(VAR_RE, (match, key: string) =>
		!secrets && key.startsWith("secrets.") ? match : (resolvePlaceholder(key, vars) ?? match),
	)
}

/** `text` with the value of every secret the job's headers use replaced by its placeholder. */
export function redactSecrets(job: WorkerJob, text: string): string {
	const replacements: Array<[value: string, placeholder: string]> = []
	for (const header of Object.values(job.customHeaders)) {
		for (const [placeholder, key = ""] of String(header).matchAll(VAR_RE)) {
			const value = key.startsWith("secrets.") ? resolvePlaceholder(key, {}) : undefined
			if (!value) continue
			// Command output is trimmed before it is reported, so a trimmed secret counts too.
			for (const form of [value, value.trim(), encodeURI(value), encodeURIComponent(value)]) {
				if (form) replacements.push([form, placeholder])
			}
		}
	}
	// Longest first, so one secret inside another does not leave a remainder.
	replacements.sort((a, b) => b[0].length - a[0].length)
	return replacements.reduce(
		(acc, [value, placeholder]) => acc.replaceAll(value, () => placeholder),
		text,
	)
}

// ── Registry ──────────────────────────────────────────────────────────────────

const registry = new Map<string, WorkerHandler>([
	[cliWorker.JOB_TYPE, cliWorker.handle],
	[llmWorker.JOB_TYPE, llmWorker.handle],
	[fsWorker.JOB_TYPE_READ, fsWorker.handleRead],
	[fsWorker.JOB_TYPE_WRITE, fsWorker.handleWrite],
	[fsWorker.JOB_TYPE_APPEND, fsWorker.handleAppend],
	[fsWorker.JOB_TYPE_LIST, fsWorker.handleList],
	[jsWorker.JOB_TYPE, jsWorker.handle],
	[httpWorker.JOB_TYPE, httpWorker.handle],
	[emailWorker.JOB_TYPE_FETCH, emailWorker.handleFetch],
	[emailWorker.JOB_TYPE_SEND, emailWorker.handleSend],
])

// ── Daemon state (exported for /status) ──────────────────────────────────────

export const workerState = {
	active: false,
	pollCount: 0,
	jobTypes: [...registry.keys()],
	lastError: null as string | null,
}

// ── HTTP helpers ──────────────────────────────────────────────────────────────

interface ReebJobResponse {
	jobs: Array<{
		jobKey: string
		type: string
		processInstanceKey: string
		elementInstanceKey: string
		variables: Record<string, unknown>
		customHeaders: Record<string, string>
	}>
}

async function activateJobs(
	baseUrl: string,
	authHeader: string,
	type: string,
): Promise<WorkerJob[]> {
	const res = await clusterFetch(clusterApiUrl(baseUrl, "/jobs/activation"), {
		method: "POST",
		headers: { authorization: authHeader, "content-type": "application/json" },
		body: JSON.stringify({
			type,
			timeout: 30_000,
			maxJobsToActivate: 5,
			worker: "bpmnkit-worker",
		}),
	})
	if (!res.ok) return []
	const data = (await res.json()) as ReebJobResponse
	return (data.jobs ?? []).map((j) => ({
		jobKey: j.jobKey,
		type: j.type,
		processInstanceKey: j.processInstanceKey,
		elementInstanceKey: j.elementInstanceKey,
		variables: j.variables ?? {},
		customHeaders: j.customHeaders ?? {},
	}))
}

async function completeJob(
	baseUrl: string,
	authHeader: string,
	jobKey: string,
	variables: Record<string, unknown>,
): Promise<void> {
	await clusterFetch(clusterApiUrl(baseUrl, `/jobs/${jobKey}/completion`), {
		method: "POST",
		headers: { authorization: authHeader, "content-type": "application/json" },
		body: JSON.stringify({ variables }),
	})
}

async function failJob(
	baseUrl: string,
	authHeader: string,
	jobKey: string,
	message: string,
	retries: number,
): Promise<void> {
	await clusterFetch(clusterApiUrl(baseUrl, `/jobs/${jobKey}/failure`), {
		method: "POST",
		headers: { authorization: authHeader, "content-type": "application/json" },
		body: JSON.stringify({ retries, errorMessage: message }),
	})
}

// ── Dispatch ──────────────────────────────────────────────────────────────────

/** Runs one job and reports its outcome. Exported for tests. */
export async function dispatchJob(
	baseUrl: string,
	authHeader: string,
	job: WorkerJob,
	handler: WorkerHandler,
): Promise<void> {
	console.log(`[worker] job ${job.jobKey} type=${job.type} pi=${job.processInstanceKey}`)
	onJobStart(job)
	const startMs = Date.now()
	try {
		const outputs = await handler(job)
		const durationMs = Date.now() - startMs
		try {
			await completeJob(baseUrl, authHeader, job.jobKey, outputs)
		} catch (err) {
			if (!(err instanceof DOMException && err.name === "TimeoutError")) throw err
			// The work is done and the cluster may still record it: failing the job here could turn a
			// finished one into an incident. If it did not, the job comes back when its lease ends.
			const message = "The cluster did not confirm the completion in time"
			console.error(`[worker] job ${job.jobKey}: ${message}`)
			onJobFail(job, message, durationMs)
			return
		}
		onJobComplete(job, outputs, durationMs)
		console.log(`[worker] job ${job.jobKey} completed in ${durationMs}ms`)
	} catch (err) {
		const durationMs = Date.now() - startMs
		const message = redactSecrets(job, err instanceof Error ? err.message : String(err))
		console.error(`[worker] job ${job.jobKey} failed: ${message}`)
		await failJob(baseUrl, authHeader, job.jobKey, message, 0)
		onJobFail(job, message, durationMs)
	}
}

async function pollOnce(baseUrl: string, authHeader: string): Promise<void> {
	workerState.pollCount++
	const types = [...registry.keys()]
	await Promise.all(
		types.map(async (type) => {
			const handler = registry.get(type)
			if (!handler) return
			let jobs: WorkerJob[]
			try {
				jobs = await activateJobs(baseUrl, authHeader, type)
			} catch {
				return // reebe unreachable, skip
			}
			await Promise.all(jobs.map((job) => dispatchJob(baseUrl, authHeader, job, handler)))
		}),
	)
}

// ── Startup ───────────────────────────────────────────────────────────────────

const POLL_INTERVAL_MS = 1_000

export function startWorkerDaemon(): void {
	if (process.env.BPMNKIT_WORKERS === "false") {
		console.log("[worker] disabled via BPMNKIT_WORKERS=false")
		return
	}

	// Run the poll loop in the background, refreshing profile on each cycle
	workerState.active = true
	console.log(`[worker] daemon starting, polling types: ${[...registry.keys()].join(", ")}`)

	let running = false
	setInterval(async () => {
		if (running) return // don't overlap
		running = true
		try {
			const cluster = getServedCluster()
			if (!cluster) return
			const { profile, baseUrl } = cluster

			let authHeader = ""
			try {
				authHeader = await getAuthHeader(profile.config)
			} catch {
				// Unauthenticated reebe — proceed without auth
			}

			await pollOnce(baseUrl, authHeader)
			workerState.lastError = null
		} catch (err) {
			workerState.lastError = err instanceof Error ? err.message : String(err)
		} finally {
			running = false
		}
	}, POLL_INTERVAL_MS)
}
