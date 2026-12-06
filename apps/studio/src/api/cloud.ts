// Control-plane client (doc/bpmn-to-rust/cloud.md §4). Pure functions over an injected `fetch`
// so tests stub the network; no store imports (the store and api/client.ts depend on this).

export type BuildStatus = "queued" | "running" | "succeeded" | "failed"
export type DeploymentStatus =
	| "creating"
	| "active"
	| "draining"
	| "stopped"
	| "failed"
	| "destroyed"

export interface Diagnostic {
	severity: "error" | "warning" | "info"
	message: string
	elementId?: string
}

export interface Build {
	id: string
	status: BuildStatus
	sourceHash?: string
	definitionHash?: string
	processIds?: string[]
	jobTypes?: string[]
	diagnostics?: Diagnostic[]
	startedAt?: number // epoch ms
	durationMs?: number
}

export interface Deployment {
	id: string
	env: string
	processId: string
	version: number
	partitionId: number
	buildId: string
	status: DeploymentStatus
	machineState?: string
	activeInstances?: number
	nextTimerAt?: number | null // epoch ms
	url?: string
}

export interface LogLine {
	t: number
	stream: string
	line: string
}

export type BuildEvent =
	| { type: "log"; log: LogLine }
	| { type: "status"; status: BuildStatus; id?: string }

export interface CloudConfig {
	endpoint: string
	token: string
	env: string
}

export type FetchLike = (input: string, init?: RequestInit) => Promise<Response>

export class CloudApiError extends Error {
	constructor(
		readonly status: number,
		message: string,
	) {
		super(message)
	}
}

/** Body of `POST /v2/process-instances` on a compiled app: it reads `processDefinitionId`, not the v1 `bpmnProcessId`. */
export const startInstanceBody = (processId: string, variables: Record<string, unknown>) => ({
	processDefinitionId: processId,
	variables,
})
export const cloudProfileName = (env: string): string => `cloud:${env}`
export const parseCloudProfile = (name: string | null): string | null =>
	name?.startsWith("cloud:") ? name.slice(6) || "default" : null

const trimSlash = (s: string): string => s.replace(/\/+$/, "")

/** Base URL job workers and `bpmnkit` profiles use for C8 REST v2 (cloud.md §4). */
export const c8BaseUrl = (cfg: Pick<CloudConfig, "endpoint" | "env">): string =>
	`${trimSlash(cfg.endpoint)}/c8/${cfg.env}/v2`

/** Parse an SSE byte stream; `Last-Event-ID` replay is the caller's job. */
export async function* parseSse(
	body: ReadableStream<Uint8Array>,
): AsyncGenerator<{ event: string; data: string; id?: string }> {
	const reader = body.getReader()
	const dec = new TextDecoder()
	let buf = ""
	for (;;) {
		const { done, value } = await reader.read()
		if (done) break
		buf += dec.decode(value, { stream: true })
		for (;;) {
			const m = /\r?\n\r?\n/.exec(buf)
			if (!m) break
			const block = buf.slice(0, m.index)
			buf = buf.slice(m.index + m[0].length)
			let event = "message"
			let id: string | undefined
			const data: string[] = []
			for (const l of block.split(/\r?\n/)) {
				if (l.startsWith("event:")) event = l.slice(6).trim()
				else if (l.startsWith("data:")) data.push(l.slice(5).replace(/^ /, ""))
				else if (l.startsWith("id:")) id = l.slice(3).trim()
			}
			if (data.length) yield { event, data: data.join("\n"), ...(id && { id }) }
		}
	}
}

export function createCloudApi(cfg: CloudConfig, fetchImpl: FetchLike = (u, i) => fetch(u, i)) {
	const base = trimSlash(cfg.endpoint)
	const auth = (extra?: Record<string, string>): Record<string, string> => ({
		accept: "application/json",
		...(cfg.token && { authorization: `Bearer ${cfg.token}` }),
		...extra,
	})

	async function req<T>(path: string, init?: RequestInit): Promise<T> {
		const res = await fetchImpl(`${base}${path}`, {
			...init,
			headers: auth(init?.headers as Record<string, string> | undefined),
		})
		if (!res.ok) {
			let msg = `HTTP ${res.status}`
			try {
				const p = (await res.json()) as { detail?: string; title?: string }
				msg = p.detail ?? p.title ?? msg
			} catch {
				// non-JSON body
			}
			throw new CloudApiError(res.status, msg)
		}
		return (res.status === 204 ? undefined : await res.json()) as T
	}
	const post = <T>(path: string, body?: unknown) =>
		req<T>(path, {
			method: "POST",
			...(body !== undefined && {
				body: JSON.stringify(body),
				headers: { "content-type": "application/json" },
			}),
		})

	return {
		whoami: () => req<{ id?: string; scopes?: string[] }>("/whoami"),
		createBuild(input: {
			bpmn: string
			dmn?: { name: string; xml: string }[]
			profile?: "cloud" | "release"
		}): Promise<Build> {
			const form = new FormData()
			form.set("bpmn", new Blob([input.bpmn], { type: "application/xml" }), "process.bpmn")
			for (const d of input.dmn ?? [])
				form.append("dmn", new Blob([d.xml], { type: "application/xml" }), `${d.name}.dmn`)
			form.set("profile", input.profile ?? "cloud")
			return req<Build>("/builds", { method: "POST", body: form })
		},
		getBuild: (id: string) => req<Build>(`/builds/${id}`),
		listBuilds: () => req<Build[]>("/builds"),
		/** Streams events until the server closes; resumes with `lastEventId` after a drop. */
		async *streamBuild(id: string, lastEventId?: string, signal?: AbortSignal) {
			const res = await fetchImpl(`${base}/builds/${id}/logs`, {
				headers: auth({
					accept: "text/event-stream",
					...(lastEventId && { "last-event-id": lastEventId }),
				}),
				...(signal && { signal }),
			})
			if (!res.ok || !res.body) throw new CloudApiError(res.status, `HTTP ${res.status}`)
			for await (const ev of parseSse(res.body)) {
				try {
					if (ev.event === "log")
						yield { type: "log", log: JSON.parse(ev.data) as LogLine, id: ev.id } as const
					else if (ev.event === "status") {
						const d = JSON.parse(ev.data) as { status: BuildStatus }
						yield { type: "status", status: d.status, id: ev.id } as const
					}
				} catch {
					// skip malformed frame
				}
			}
		},
		deploy: (buildId: string, opts?: { region?: string; vm?: string }) =>
			post<{ id: string; status: DeploymentStatus }>("/deployments", {
				buildId,
				env: cfg.env,
				...opts,
			}),
		listDeployments: () => req<Deployment[]>(`/deployments?env=${encodeURIComponent(cfg.env)}`),
		getDeployment: (id: string) => req<Deployment>(`/deployments/${id}`),
		rollback: (id: string) => post<Deployment>(`/deployments/${id}/rollback`),
		stop: (id: string) => post<Deployment>(`/deployments/${id}/stop`),
		start: (id: string) => post<Deployment>(`/deployments/${id}/start`),
		destroy: (id: string, force = false) =>
			req<void>(`/deployments/${id}${force ? "?force=true" : ""}`, { method: "DELETE" }),
	}
}
export type CloudApi = ReturnType<typeof createCloudApi>

// ── Browser-side compile diagnostics (phase 14, optional) ─────────────────────

export type CompileDiagnostics =
	| { available: true; diagnostics: Diagnostic[] }
	| { available: false; reason: string }

/** `@bpmnkit/compile-wasm` is loaded lazily and by a computed specifier so this phase neither
 *  depends on nor type-checks against a package that may not exist yet. */
export async function compileDiagnostics(
	bpmn: string,
	load: (spec: string) => Promise<unknown> = (s) => import(/* @vite-ignore */ s),
): Promise<CompileDiagnostics> {
	try {
		const mod = (await load("@bpmnkit/compile-wasm")) as {
			diagnostics?: (xml: string) => Diagnostic[] | Promise<Diagnostic[]>
		}
		if (typeof mod.diagnostics !== "function")
			return { available: false, reason: "compile-wasm has no diagnostics export" }
		return { available: true, diagnostics: await mod.diagnostics(bpmn) }
	} catch {
		return { available: false, reason: "Diagnostics unavailable (compile-wasm not installed)" }
	}
}

export const hasBlockingDiagnostic = (d: CompileDiagnostics): boolean =>
	d.available && d.diagnostics.some((x) => x.severity === "error")

// ── Mock worker: completes jobs from the browser over C8 REST v2 ─────────────
// `@bpmnkit/worker-client` reads process.env and targets Node; the browser needs only two
// REST calls, so this issues them directly against `/c8/:env/v2`.

export interface MockWorkerHandle {
	stop(): void
}

export function startMockWorker(
	cfg: CloudConfig,
	jobTypes: string[],
	opts: { fetch?: FetchLike; intervalMs?: number; onComplete?: (jobKey: string) => void } = {},
): MockWorkerHandle {
	const f = opts.fetch ?? ((u, i) => fetch(u, i))
	const base = c8BaseUrl(cfg)
	const headers = {
		"content-type": "application/json",
		accept: "application/json",
		...(cfg.token && { authorization: `Bearer ${cfg.token}` }),
	}
	let stopped = false
	let timer: ReturnType<typeof setTimeout> | undefined
	const tick = async (): Promise<void> => {
		if (stopped) return
		try {
			for (const type of jobTypes) {
				const res = await f(`${base}/jobs/activation`, {
					method: "POST",
					headers,
					body: JSON.stringify({
						type,
						worker: "studio-mock",
						timeout: 30_000,
						maxJobsToActivate: 10,
						requestTimeout: 1_000,
					}),
				})
				if (!res.ok) continue
				const { jobs } = (await res.json()) as { jobs?: { jobKey: string }[] }
				for (const j of jobs ?? []) {
					const done = await f(`${base}/jobs/${j.jobKey}/completion`, {
						method: "POST",
						headers,
						body: JSON.stringify({ variables: {} }),
					})
					if (done.ok) opts.onComplete?.(j.jobKey)
				}
			}
		} catch {
			// transient; retry next tick
		}
		if (!stopped) timer = setTimeout(() => void tick(), opts.intervalMs ?? 2_000)
	}
	void tick()
	return {
		stop() {
			stopped = true
			if (timer) clearTimeout(timer)
		},
	}
}
