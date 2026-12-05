/**
 * One BuildSession per build: calls the builder, persists its NDJSON log lines, fans them out to
 * SSE clients and writes the final state. Everything is served from the in-memory `lines` array
 * (rehydrated from storage on wake), so replay and live delivery cannot race each other.
 */
import { type Build, finishBuild, markRunning } from "../db/builds.js"
import type { Env } from "../env.js"
import { secret, sha256Hex } from "../ids.js"
import { readTar } from "../tar.js"

export interface LogLine {
	t: number
	stream: string
	line: string
}

export type FinalStatus = "succeeded" | "failed"

const TOKEN_TTL_MS = 10 * 60 * 1000
const enc = new TextEncoder()

export function sseLog(id: number, entry: LogLine): string {
	return `id: ${id}\nevent: log\ndata: ${JSON.stringify(entry)}\n\n`
}

export function sseStatus(status: string): string {
	return `event: status\ndata: ${JSON.stringify({ status })}\n\n`
}

const key = (seq: number) => `log:${String(seq).padStart(9, "0")}`

type Client = ReadableStreamDefaultController<Uint8Array>

export class BuildSession implements DurableObject {
	private buildId: string | undefined
	private final: FinalStatus | undefined
	private lines: LogLine[] = []
	private readonly clients = new Set<Client>()
	private readonly ready: Promise<void>

	constructor(
		private readonly state: DurableObjectState,
		private readonly env: Env,
	) {
		this.ready = state.blockConcurrencyWhile(async () => {
			this.buildId = await state.storage.get<string>("buildId")
			this.final = await state.storage.get<FinalStatus>("final")
			const stored = await state.storage.list<LogLine>({ prefix: "log:" })
			this.lines = [...stored.values()]
		})
	}

	async fetch(request: Request): Promise<Response> {
		await this.ready
		const url = new URL(request.url)
		if (url.pathname === "/start" && request.method === "POST") return this.start(request)
		if (url.pathname === "/logs" && request.method === "GET") return this.logs(request, url)
		return new Response("not found", { status: 404 })
	}

	private async start(request: Request): Promise<Response> {
		const { buildId } = (await request.json()) as { buildId: string }
		if (this.buildId === undefined) {
			this.buildId = buildId
			await this.state.storage.put("buildId", buildId)
			await this.state.storage.setAlarm(Date.now())
		}
		return new Response(null, { status: 202 })
	}

	private logs(request: Request, url: URL): Response {
		if (this.buildId === undefined) return new Response("no such build session", { status: 404 })
		if (url.searchParams.get("format") === "text") {
			const text = this.lines.map((l) => `${l.line}\n`).join("")
			return new Response(text, { headers: { "content-type": "text/plain; charset=utf-8" } })
		}
		const after = Number.parseInt(request.headers.get("last-event-id") ?? "0", 10) || 0
		let client: Client | undefined
		const body = new ReadableStream<Uint8Array>({
			start: (controller) => {
				for (let i = after; i < this.lines.length; i++) {
					controller.enqueue(enc.encode(sseLog(i + 1, this.lines[i] as LogLine)))
				}
				if (this.final !== undefined) {
					controller.enqueue(enc.encode(sseStatus(this.final)))
					controller.close()
					return
				}
				client = controller
				this.clients.add(controller)
			},
			cancel: () => {
				if (client) this.clients.delete(client)
			},
		})
		return new Response(body, {
			headers: { "content-type": "text/event-stream", "cache-control": "no-cache" },
		})
	}

	async alarm(): Promise<void> {
		await this.ready
		const id = this.buildId
		if (id === undefined || this.final !== undefined) return
		const startedAt = Date.now()
		let result: BuildOutcome
		try {
			result = await this.runBuild(id, startedAt)
		} catch (err) {
			const message = err instanceof Error ? err.message : String(err)
			await this.emit("system", `build failed: ${message}`)
			result = failure(message)
		}
		try {
			const ndjson = this.lines.map((l) => JSON.stringify(l)).join("\n")
			await this.env.BUCKET.put(`logs/${id}.ndjson`, ndjson === "" ? "" : `${ndjson}\n`, {
				httpMetadata: { contentType: "application/x-ndjson" },
			})
		} catch (err) {
			console.error("could not persist build log", err)
		}
		await finishBuild(this.env.DB, id, { ...result, durationMs: Date.now() - startedAt })
		this.final = result.status
		await this.state.storage.put("final", result.status)
		const tail = enc.encode(sseStatus(result.status))
		for (const c of this.clients) {
			c.enqueue(tail)
			c.close()
		}
		this.clients.clear()
	}

	private async runBuild(id: string, startedAt: number): Promise<BuildOutcome> {
		const uploadToken = secret("bkb_")
		await markRunning(
			this.env.DB,
			id,
			startedAt,
			await sha256Hex(uploadToken),
			startedAt + TOKEN_TTL_MS,
		)
		const source = await this.env.BUCKET.get(`sources/${id}.tar`)
		if (source === null) return this.fail("source archive is missing")

		const form = new FormData()
		for (const e of readTar(new Uint8Array(await source.arrayBuffer()))) {
			const [kind, name] = e.path.split("/") as [string, string]
			form.append(kind, new Blob([e.data]), name)
		}
		const build = await this.env.DB.prepare("SELECT profile FROM builds WHERE id = ?")
			.bind(id)
			.first<Pick<Build, "profile">>()
		form.append("profile", build?.profile ?? "cloud")
		form.append("upload_url", `${this.env.PUBLIC_URL}/internal/builds/${id}/artifact`)
		form.append("upload_token", uploadToken)

		const headers: Record<string, string> = { authorization: `Bearer ${uploadToken}` }
		if (this.env.BUILDER_TOKEN) headers["x-bpmnkit-builder-token"] = this.env.BUILDER_TOKEN
		const request = new Request(`${this.env.BUILDER_URL}/build`, {
			method: "POST",
			body: form,
			headers,
		})
		const response = await (this.env.BUILDER ? this.env.BUILDER.fetch(request) : fetch(request))

		if (response.status === 429) return this.fail("builder is busy (429), try again later")
		if (!response.ok || response.body === null) {
			return this.fail(`builder returned HTTP ${response.status}`)
		}
		const final = await this.consume(response.body)
		if (final === undefined) return this.fail("builder stream ended without a result")
		return this.interpret(final)
	}

	private async consume(
		body: ReadableStream<Uint8Array>,
	): Promise<Record<string, unknown> | undefined> {
		const reader = body.pipeThrough(new TextDecoderStream()).getReader()
		let buffer = ""
		let final: Record<string, unknown> | undefined
		const handle = async (raw: string) => {
			if (raw.trim() === "") return
			let msg: Record<string, unknown>
			try {
				msg = JSON.parse(raw)
			} catch {
				await this.emit("stdout", raw)
				return
			}
			if (typeof msg.status === "string") final = msg
			else if (typeof msg.line === "string") {
				await this.emit(
					typeof msg.stream === "string" ? msg.stream : "stdout",
					msg.line,
					typeof msg.t === "number" ? msg.t : undefined,
				)
			}
		}
		for (;;) {
			const { done, value } = await reader.read()
			if (done) break
			buffer += value
			let nl = buffer.indexOf("\n")
			while (nl >= 0) {
				await handle(buffer.slice(0, nl))
				buffer = buffer.slice(nl + 1)
				nl = buffer.indexOf("\n")
			}
		}
		await handle(buffer)
		return final
	}

	private async interpret(msg: Record<string, unknown>): Promise<BuildOutcome> {
		const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : [])
		const base = {
			definitionHash: typeof msg.definitionHash === "string" ? msg.definitionHash : null,
			processIds: arr(msg.processIds),
			jobTypes: arr(msg.jobTypes),
			diagnostics: arr(msg.diagnostics),
		}
		if (msg.status !== "succeeded") return { ...base, status: "failed", artifact: null }
		const artifact = msg.artifact
		const uploaded = await this.env.DB.prepare(
			"SELECT uploaded_artifact AS sha FROM builds WHERE id = ?",
		)
			.bind(this.buildId ?? "")
			.first<{ sha: string | null }>()
		if (
			typeof artifact !== "string" ||
			artifact.toLowerCase() !== uploaded?.sha ||
			(await this.env.BUCKET.head(`artifacts/${artifact}`)) === null
		) {
			const message = "builder reported success but the artifact was not uploaded"
			await this.emit("system", message)
			return {
				...base,
				status: "failed",
				artifact: null,
				diagnostics: [...base.diagnostics, { severity: "error", message }],
			}
		}
		return { ...base, status: "succeeded", artifact }
	}

	private async fail(message: string): Promise<BuildOutcome> {
		await this.emit("system", message)
		return failure(message)
	}

	private async emit(stream: string, line: string, t = Date.now()): Promise<void> {
		const entry: LogLine = { t, stream, line }
		this.lines.push(entry)
		const seq = this.lines.length
		const chunk = enc.encode(sseLog(seq, entry))
		for (const c of this.clients) c.enqueue(chunk)
		await this.state.storage.put(key(seq), entry)
	}
}

interface BuildOutcome {
	status: FinalStatus
	artifact: string | null
	definitionHash: string | null
	processIds: unknown[]
	jobTypes: unknown[]
	diagnostics: unknown[]
}

function failure(message: string): BuildOutcome {
	return {
		status: "failed",
		artifact: null,
		definitionHash: null,
		processIds: [],
		jobTypes: [],
		diagnostics: [{ severity: "error", message }],
	}
}
