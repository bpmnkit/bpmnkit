import { beforeEach, describe, expect, it } from "vitest"
import { BuildSession } from "../src/do/build-session.js"
import { sha256Hex } from "../src/ids.js"
import { stripXmlComments } from "../src/routes/builds.js"
import { readTar } from "../src/tar.js"
import { createApp } from "../src/worker.js"
import { FakeNamespace, stubBuilder } from "./helpers/do.js"
import { asBootstrap, testEnv } from "./helpers/env.js"

const BASE = "http://cloud.test"
const BPMN = "<definitions id='a'/>"
const text = (b: Uint8Array) => new TextDecoder().decode(b)

interface BuildJson {
	id: string
	status: string
	profile: string
	artifact?: string
	startedAt: number | null
	durationMs: number | null
	diagnostics: { message: string }[]
	items: BuildJson[]
	title: string
}

type Handler = (request: Request) => Response | Promise<Response>

function ndjson(...objs: unknown[]): Response {
	return new Response(`${objs.map((o) => JSON.stringify(o)).join("\n")}\n`)
}

function form(opts: { bpmn?: string[]; dmn?: string[]; profile?: string } = {}): FormData {
	const fd = new FormData()
	const bpmn = opts.bpmn ?? [BPMN]
	bpmn.forEach((c, i) => fd.append("bpmn", new File([c], `p${i}.bpmn`)))
	for (const [i, c] of (opts.dmn ?? []).entries()) fd.append("dmn", new File([c], `d${i}.dmn`))
	if (opts.profile !== undefined) fd.append("profile", opts.profile)
	return fd
}

let clock: number
let ids: number
let builder: Handler
let env: ReturnType<typeof testEnv>
let ns: FakeNamespace
let app: ReturnType<typeof createApp>

const call = (path: string, init: RequestInit = {}, headers: HeadersInit = asBootstrap) =>
	app.fetch(new Request(BASE + path, { ...init, headers }), env)

const create = (fd: FormData = form()) => call("/builds", { method: "POST", body: fd })

async function run(fd?: FormData): Promise<string> {
	const res = await create(fd)
	const { id } = (await res.json()) as { id: string }
	await ns.runAlarms()
	return id
}

const getBuild = async (id: string) => (await (await call(`/builds/${id}`)).json()) as BuildJson

/** A builder that uploads `binary` through the real upload route, then reports success. */
function uploading(binary = "ELF-binary", extra: Record<string, unknown> = {}): Handler {
	return async (req) => {
		const f = await req.formData()
		const up = await app.fetch(
			new Request(f.get("upload_url") as string, {
				method: "PUT",
				headers: { authorization: req.headers.get("authorization") as string },
				body: binary,
			}),
			env,
		)
		expect(up.status).toBe(201)
		return ndjson(
			{ t: 1, stream: "stdout", line: "compiling" },
			{ t: 2, stream: "stderr", line: "warning: x" },
			{ t: 3, stream: "stdout", line: "done" },
			{
				status: "succeeded",
				artifact: await sha256Hex(binary),
				definitionHash: "dh1",
				processIds: ["order"],
				jobTypes: ["pay"],
				diagnostics: [],
				...extra,
			},
		)
	}
}

beforeEach(() => {
	clock = 1_000_000
	ids = 0
	builder = () => new Response("no builder", { status: 500 })
	// biome-ignore lint/style/useConst: assigned after the namespace that closes over it
	let e: ReturnType<typeof testEnv>
	ns = new FakeNamespace((state) => new BuildSession(state as never, e))
	e = env = testEnv({
		BUILD_SESSION: ns.asBinding(),
		BUILDER: stubBuilder((r) => builder(r)),
	})
	app = createApp({ now: () => clock, id: () => `b${++ids}`, jwks: null })
})

describe("POST /builds validation", () => {
	it("requires credentials", async () => {
		const res = await call("/builds", { method: "POST", body: form() }, {})
		expect(res.status).toBe(401)
	})
	it("rejects missing, duplicate bpmn, bad profile and non-multipart", async () => {
		expect((await create(form({ bpmn: [] }))).status).toBe(400)
		expect((await create(form({ bpmn: ["a", "b"] }))).status).toBe(400)
		expect((await create(form({ profile: "debug" }))).status).toBe(400)
		const res = await call("/builds", { method: "POST", body: "{}" })
		expect(res.status).toBe(400)
		expect(((await res.json()) as BuildJson).title).toBe("Bad Request")
	})
	it("rejects more than 5 MB", async () => {
		const res = await create(form({ dmn: ["x".repeat(5 * 1024 * 1024 + 1)] }))
		expect(res.status).toBe(413)
	})
})

describe("create and dedupe", () => {
	it("creates a queued build and stores the source tar", async () => {
		const res = await create(form({ dmn: ["<dmn/>"] }))
		expect(res.status).toBe(201)
		expect(res.headers.get("location")).toBe("/builds/b1")
		expect(await res.json()).toEqual({ id: "b1", status: "queued" })
		const tar = env.bucket.objects.get("sources/b1.tar")
		expect(tar?.contentType).toBe("application/x-tar")
		const files = readTar((tar as { body: Uint8Array }).body).map((e) => [e.path, text(e.data)])
		expect(files).toEqual([
			["bpmn/p0.bpmn", BPMN],
			["dmn/d0.dmn", "<dmn/>"],
		])
		expect((await getBuild("b1")).status).toBe("queued")
	})

	it("returns the succeeded build for the same source", async () => {
		builder = uploading()
		const id = await run()
		const again = await create()
		expect(again.status).toBe(200)
		expect(((await again.json()) as BuildJson).id).toBe(id)
		expect(env.bucket.objects.has("sources/b2.tar")).toBe(false)
	})

	it("returns the in-flight build (queued, then running) instead of starting a duplicate", async () => {
		await create()
		expect(((await (await create()).json()) as BuildJson).id).toBe("b1")
		await env.DB.prepare("UPDATE builds SET status = 'running' WHERE id = 'b1'").run()
		const res = await create()
		expect(res.status).toBe(200)
		expect(((await res.json()) as BuildJson).status).toBe("running")
	})

	it("does not reuse an in-flight build stuck for over 30 minutes", async () => {
		await create()
		await env.DB.prepare("UPDATE builds SET status = 'running' WHERE id = 'b1'").run()
		clock += 30 * 60_000 + 1
		expect((await create()).status).toBe(201)
	})

	it("treats a different profile or toolchain as a new build; failed builds are retried", async () => {
		await create()
		expect((await create(form({ profile: "release" }))).status).toBe(201)
		env.TOOLCHAIN = "other-lock"
		expect((await create()).status).toBe(201)
		env.TOOLCHAIN = "test-lock"
		await env.DB.prepare("UPDATE builds SET status = 'failed'").run()
		expect((await create()).status).toBe(201)
	})
})

describe("build session", () => {
	it("builds, persists logs and artifact, and records the result", async () => {
		builder = uploading()
		const id = await run()
		const b = await getBuild(id)
		expect(b).toMatchObject({
			status: "succeeded",
			profile: "cloud",
			artifact: await sha256Hex("ELF-binary"),
			definitionHash: "dh1",
			processIds: ["order"],
			jobTypes: ["pay"],
			diagnostics: [],
		})
		expect(b.startedAt).toBeTypeOf("number")
		expect(b.durationMs).toBeTypeOf("number")
		expect(text(env.bucket.objects.get(`artifacts/${b.artifact}`)?.body as Uint8Array)).toBe(
			"ELF-binary",
		)
		const log = text(env.bucket.objects.get(`logs/${id}.ndjson`)?.body as Uint8Array)
		expect(
			log
				.trim()
				.split("\n")
				.map((l) => JSON.parse(l).line),
		).toEqual(["compiling", "warning: x", "done"])
		const row = await env.DB.prepare("SELECT upload_token_hash h FROM builds WHERE id = ?")
			.bind(id)
			.first<{ h: string | null }>()
		expect(row?.h).toBeNull()
	})

	it("sends the upload coordinates, source files and builder token", async () => {
		env.BUILDER_TOKEN = "shh"
		let seen: { auth: string | null; token: string | null; f: FormData } | undefined
		builder = async (req) => {
			const f = await req.formData()
			seen = {
				auth: req.headers.get("authorization"),
				token: req.headers.get("x-bpmnkit-builder-token"),
				f,
			}
			return ndjson({ status: "failed" })
		}
		const id = await run(form({ dmn: ["<dmn/>"], profile: "release" }))
		expect(seen?.token).toBe("shh")
		expect(seen?.f.get("profile")).toBe("release")
		expect(seen?.f.get("upload_url")).toBe(`${BASE}/internal/builds/${id}/artifact`)
		expect(seen?.auth).toBe(`Bearer ${seen?.f.get("upload_token")}`)
		expect(seen?.auth).toMatch(/^Bearer bkb_/)
		expect(await (seen?.f.get("bpmn") as File).text()).toBe(BPMN)
		expect(await (seen?.f.get("dmn") as File).text()).toBe("<dmn/>")
	})

	it("replays SSE after Last-Event-ID and finishes with a status event", async () => {
		builder = uploading()
		const id = await run()
		const all = await (await call(`/builds/${id}/logs`)).text()
		expect(all).toContain("id: 1\nevent: log\n")
		expect(all.endsWith('event: status\ndata: {"status":"succeeded"}\n\n')).toBe(true)
		const res = await call(`/builds/${id}/logs`, {}, { ...asBootstrap, "last-event-id": "2" })
		expect(res.headers.get("content-type")).toBe("text/event-stream")
		const part = await res.text()
		expect(part).not.toContain("id: 1\n")
		expect(part).not.toContain("id: 2\n")
		expect(part).toContain('id: 3\nevent: log\ndata: {"t":3,"stream":"stdout","line":"done"}')
		expect(part).toContain("event: status")
	})

	it("streams live lines to a connected client and closes on completion", async () => {
		let release: () => void = () => {}
		const gate = new Promise<void>((r) => {
			release = r
		})
		builder = async () => {
			await gate
			return ndjson({ t: 1, stream: "stdout", line: "late" }, { status: "failed" })
		}
		await create()
		const alarms = ns.runAlarms()
		const res = await call("/builds/b1/logs")
		const reading = res.text()
		release()
		await alarms
		const body = await reading
		expect(body).toContain('"line":"late"')
		expect(body).toContain('{"status":"failed"}')
	})

	it("serves plain text with ?format=text and falls back to R2 when the DO is gone", async () => {
		builder = uploading()
		const id = await run()
		const txt = await call(`/builds/${id}/logs?format=text`)
		expect(txt.headers.get("content-type")).toContain("text/plain")
		expect(await txt.text()).toBe("compiling\nwarning: x\ndone\n")
		ns.forget(id)
		expect(await (await call(`/builds/${id}/logs?format=text`)).text()).toBe(
			"compiling\nwarning: x\ndone\n",
		)
		const sse = await (
			await call(`/builds/${id}/logs`, {}, { ...asBootstrap, "last-event-id": "1" })
		).text()
		expect(sse).toContain("id: 2\n")
		expect(sse).not.toContain("id: 1\n")
		expect(sse).toContain('{"status":"succeeded"}')
	})

	it("404s for logs of an unknown build", async () => {
		expect((await call("/builds/nope/logs")).status).toBe(404)
	})

	it("fails on builder HTTP 500", async () => {
		builder = () => new Response("boom", { status: 500 })
		const b = await getBuild(await run())
		expect(b.status).toBe("failed")
		expect(b.diagnostics[0]?.message).toContain("500")
	})

	it("fails on 429 busy", async () => {
		builder = () => new Response("busy", { status: 429 })
		const id = await run()
		expect((await getBuild(id)).diagnostics[0]?.message).toContain("busy")
		expect(await (await call(`/builds/${id}/logs?format=text`)).text()).toContain("429")
	})

	it("fails on network error", async () => {
		builder = () => {
			throw new Error("connection refused")
		}
		const b = await getBuild(await run())
		expect(b.status).toBe("failed")
		expect(b.diagnostics[0]?.message).toContain("connection refused")
	})

	it("fails when the stream ends without a result", async () => {
		builder = () => ndjson({ t: 1, stream: "stdout", line: "half" })
		const id = await run()
		const b = await getBuild(id)
		expect(b.status).toBe("failed")
		expect(b.diagnostics[0]?.message).toContain("without a result")
		expect(env.bucket.objects.has(`logs/${id}.ndjson`)).toBe(true)
	})

	it("fails when the claimed artifact exists but was not this build's upload", async () => {
		const other = "e".repeat(64)
		await env.BUCKET.put(`artifacts/${other}`, "someone else's binary")
		builder = () => ndjson({ status: "succeeded", artifact: other, processIds: ["p"] })
		const b = await getBuild(await run())
		expect(b.status).toBe("failed")
		expect(b.artifact).toBeUndefined()
	})

	it("fails when the claimed artifact was never uploaded", async () => {
		builder = () => ndjson({ status: "succeeded", artifact: "f".repeat(64), processIds: ["p"] })
		const b = await getBuild(await run())
		expect(b.status).toBe("failed")
		expect(b.artifact).toBeUndefined()
		expect(b.diagnostics.at(-1)?.message).toContain("not uploaded")
	})

	it("keeps builder diagnostics when the build fails", async () => {
		builder = () =>
			ndjson({ status: "failed", diagnostics: [{ severity: "error", message: "bad gateway" }] })
		const b = await getBuild(await run())
		expect(b.diagnostics).toEqual([{ severity: "error", message: "bad gateway" }])
	})

	it("ignores a second start", async () => {
		builder = uploading()
		await create()
		const stub = ns.get(ns.idFromName("b1"))
		await stub.fetch("https://build-session/start", { method: "POST", body: '{"buildId":"zzz"}' })
		await ns.runAlarms()
		expect((await getBuild("b1")).status).toBe("succeeded")
	})
})

describe("artifact upload", () => {
	const TOKEN = "bkb_testtoken"
	async function seedRunning(id = "b1", expires = clock + 60_000) {
		await create()
		await env.DB.prepare(
			"UPDATE builds SET status = 'running', upload_token_hash = ?, upload_token_expires_at = ? WHERE id = ?",
		)
			.bind(await sha256Hex(TOKEN), expires, id)
			.run()
	}
	const put = (path: string, token: string | null, body: BodyInit = "bin", method = "PUT") =>
		call(path, { method, body }, token === null ? {} : { authorization: `Bearer ${token}` })

	it("stores the artifact once and burns the token", async () => {
		await seedRunning()
		const sha = await sha256Hex("bin")
		const res = await put("/internal/builds/b1/artifact", TOKEN, "bin", "POST")
		expect(res.status).toBe(201)
		expect(await res.json()).toEqual({ sha256: sha, size: 3 })
		expect(env.bucket.objects.get(`artifacts/${sha}`)?.contentType).toBe("application/octet-stream")
		expect((await put("/internal/builds/b1/artifact", TOKEN)).status).toBe(403)
	})

	it("accepts a matching sha in the path and rejects a mismatch with 422", async () => {
		await seedRunning()
		const sha = await sha256Hex("bin")
		expect((await put(`/internal/builds/b1/artifact/${"0".repeat(64)}`, TOKEN)).status).toBe(422)
		expect((await put(`/internal/builds/b1/artifact/${sha}`, TOKEN)).status).toBe(201)
	})

	it("rejects missing (401), wrong and expired (403) tokens and unknown builds (404)", async () => {
		await seedRunning("b1", clock + 1000)
		expect((await put("/internal/builds/b1/artifact", null)).status).toBe(401)
		expect((await put("/internal/builds/b1/artifact", "bkb_wrong")).status).toBe(403)
		expect((await put("/internal/builds/nope/artifact", TOKEN)).status).toBe(404)
		clock += 2000
		expect((await put("/internal/builds/b1/artifact", TOKEN)).status).toBe(403)
		expect(env.bucket.objects.size).toBe(1)
	})

	it("rejects uploads for a build that is not running", async () => {
		await seedRunning()
		await env.DB.prepare("UPDATE builds SET status = 'failed'").run()
		expect((await put("/internal/builds/b1/artifact", TOKEN)).status).toBe(403)
	})
})

describe("artifact download", () => {
	const SHA = "a".repeat(64)
	async function seedDeployment(status = "active") {
		await env.DB.prepare(
			"INSERT INTO builds (id, status, profile, source_hash, toolchain, created_at) VALUES ('bx','succeeded','cloud','h','t',0)",
		).run()
		await env.DB.prepare(
			`INSERT INTO deployments (id, env, process_id, version, partition_id, build_id, artifact, definition_hash, status, artifact_token_hash, created_at, updated_at)
			 VALUES ('d1','default','order',1,1,'bx',?,'dh',?,?,0,0)`,
		)
			.bind(SHA, status, await sha256Hex("bkd_good"))
			.run()
		await env.BUCKET.put(`artifacts/${SHA}`, "payload")
	}
	const get = (token: string | null, sha = SHA) =>
		call(
			`/internal/artifacts/${sha}`,
			{},
			token === null ? {} : { authorization: `Bearer ${token}` },
		)

	it("streams the artifact to the deployment's runner", async () => {
		await seedDeployment()
		const res = await get("bkd_good")
		expect(res.status).toBe(200)
		expect(await res.text()).toBe("payload")
	})

	it("rejects missing, wrong, other-artifact and destroyed-deployment tokens", async () => {
		await seedDeployment()
		expect((await get(null)).status).toBe(401)
		expect((await get("bkd_bad")).status).toBe(403)
		expect((await get("bk_good")).status).toBe(403)
		expect((await get("bkd_good", "b".repeat(64))).status).toBe(403)
		await env.DB.prepare("UPDATE deployments SET status = 'destroyed'").run()
		expect((await get("bkd_good")).status).toBe(403)
	})

	it("404s when the object is gone", async () => {
		await seedDeployment()
		await env.BUCKET.delete(`artifacts/${SHA}`)
		expect((await get("bkd_good")).status).toBe(404)
	})
})

describe("reads", () => {
	it("lists newest first, honours limit and 404s unknown ids", async () => {
		await create(form({ bpmn: ["1"] }))
		clock += 10
		await create(form({ bpmn: ["2"] }))
		clock += 10
		await create(form({ bpmn: ["3"] }))
		const all = (await (await call("/builds")).json()) as BuildJson
		expect(all.items.map((b: BuildJson) => b.id)).toEqual(["b3", "b2", "b1"])
		const two = (await (await call("/builds?limit=2")).json()) as BuildJson
		expect(two.items).toHaveLength(2)
		expect((await call("/builds/nope")).status).toBe(404)
	})

	it("downloads the source tar", async () => {
		await create()
		const res = await call("/builds/b1/source")
		expect(res.headers.get("content-type")).toBe("application/x-tar")
		expect(readTar(new Uint8Array(await res.arrayBuffer()))[0]?.path).toBe("bpmn/p0.bpmn")
		expect((await call("/builds/nope/source")).status).toBe(404)
	})
})

describe("stripXmlComments", () => {
	it("drops comments but keeps CDATA content that looks like one", () => {
		expect(stripXmlComments("<a><!-- note --><b/></a>")).toBe("<a><b/></a>")
		expect(stripXmlComments('<?xml version="1.0"?>\n<!-- v1b -->\n<a/>')).toBe(
			'<?xml version="1.0"?>\n<a/>',
		)
		expect(stripXmlComments("<s><![CDATA[x = '<!-- y -->']]></s>")).toBe(
			"<s><![CDATA[x = '<!-- y -->']]></s>",
		)
	})
})
