import { type Profile, findReusable, getBuild, insertBuild, listBuilds } from "../db/builds.js"
import { sseLog, sseStatus } from "../do/build-session.js"
import { HttpError, json } from "../http.js"
import { sha256Hex } from "../ids.js"
import type { Ctx, Route } from "../router.js"
import { type TarEntry, writeTar } from "../tar.js"

const MAX_SOURCE_BYTES = 5 * 1024 * 1024

interface SourceFile {
	kind: "bpmn" | "dmn"
	name: string
	data: Uint8Array
}

async function readSource(request: Request): Promise<{ profile: Profile; files: SourceFile[] }> {
	const declared = Number(request.headers.get("content-length") ?? 0)
	if (declared > MAX_SOURCE_BYTES + 64 * 1024) throw new HttpError(413, "source exceeds 5 MB")
	if (!(request.headers.get("content-type") ?? "").startsWith("multipart/form-data")) {
		throw new HttpError(400, "expected multipart/form-data")
	}
	let form: FormData
	try {
		form = await request.formData()
	} catch {
		throw new HttpError(400, "malformed multipart body")
	}
	const profile = (form.get("profile") as string | null) ?? "cloud"
	if (profile !== "cloud" && profile !== "release") {
		throw new HttpError(400, 'profile must be "cloud" or "release"')
	}
	const files: SourceFile[] = []
	let total = 0
	for (const kind of ["bpmn", "dmn"] as const) {
		for (const entry of form.getAll(kind)) {
			if (typeof entry === "string") throw new HttpError(400, `${kind} must be a file`)
			const data = new Uint8Array(await entry.arrayBuffer())
			total += data.length
			files.push({ kind, name: safeName(entry.name, kind, files.length), data })
		}
	}
	if (total > MAX_SOURCE_BYTES) throw new HttpError(413, "source exceeds 5 MB")
	const bpmn = files.filter((f) => f.kind === "bpmn").length
	if (bpmn !== 1) throw new HttpError(400, `exactly one bpmn file is required, got ${bpmn}`)
	const seen = new Set<string>()
	for (const f of files) {
		const id = `${f.kind}/${f.name}`
		if (seen.has(id)) throw new HttpError(400, `duplicate file name ${id}`)
		seen.add(id)
	}
	return { profile, files }
}

/** Basename only and a conservative alphabet: the name ends up in a tar path and a builder temp dir. */
function safeName(raw: string, kind: string, index: number): string {
	const base = (raw.split(/[\\/]/).pop() ?? "").replace(/[^A-Za-z0-9._-]/g, "_").slice(0, 80)
	return base === "" || base === "." || base === ".." ? `${kind}-${index}.${kind}` : base
}

/**
 * Drops XML comments and the whitespace after each, keeping CDATA sections whole (a `<!--`
 * inside one is content, e.g. in a script). Nothing else goes: anything else may change behaviour.
 */
export function stripXmlComments(xml: string): string {
	return xml.replace(/<!\[CDATA\[[\s\S]*?\]\]>|<!--[\s\S]*?-->\s*/g, (m) =>
		m.startsWith("<!--") ? "" : m,
	)
}

async function hashModel(profile: Profile, files: SourceFile[]): Promise<string> {
	const enc = new TextEncoder()
	const dec = new TextDecoder()
	return hashSource(
		profile,
		files.map((f) => ({ ...f, data: enc.encode(stripXmlComments(dec.decode(f.data))) })),
	)
}

async function hashSource(profile: Profile, files: SourceFile[]): Promise<string> {
	const parts = await Promise.all(
		files.map(async (f) => ({
			sort: `${f.kind}/${f.name}`,
			line: `${f.kind}/${f.name}\0${await sha256Hex(f.data)}`,
		})),
	)
	parts.sort((a, b) => (a.sort < b.sort ? -1 : a.sort > b.sort ? 1 : 0))
	return sha256Hex([profile, ...parts.map((p) => p.line)].join("\n"))
}

function createdBy(c: Ctx): string | null {
	const p = c.principal
	if (p === null) return null
	return p.kind === "access" ? p.email : p.kind === "token" ? p.tokenId : "bootstrap"
}

async function createBuild(c: Ctx): Promise<Response> {
	const { profile, files } = await readSource(c.request)
	const sourceHash = await hashSource(profile, files)
	const existing = await findReusable(c.env.DB, sourceHash, c.env.TOOLCHAIN, c.deps.now())
	if (existing !== null) {
		return json(existing, { headers: { location: `/builds/${existing.id}` } })
	}
	const id = c.deps.id()
	await insertBuild(c.env.DB, {
		id,
		profile,
		sourceHash,
		modelHash: await hashModel(profile, files),
		toolchain: c.env.TOOLCHAIN,
		createdBy: createdBy(c),
		createdAt: c.deps.now(),
	})
	const entries: TarEntry[] = files.map((f) => ({ path: `${f.kind}/${f.name}`, data: f.data }))
	await c.env.BUCKET.put(`sources/${id}.tar`, writeTar(entries), {
		httpMetadata: { contentType: "application/x-tar" },
	})
	await session(c, id).fetch("https://build-session/start", {
		method: "POST",
		body: JSON.stringify({ buildId: id }),
	})
	return json({ id, status: "queued" }, { status: 201, headers: { location: `/builds/${id}` } })
}

function session(c: Ctx, id: string): DurableObjectStub {
	return c.env.BUILD_SESSION.get(c.env.BUILD_SESSION.idFromName(id))
}

async function requireBuild(c: Ctx) {
	const build = await getBuild(c.env.DB, c.params.id as string)
	if (build === null) throw new HttpError(404, `build ${c.params.id} not found`)
	return build
}

async function logs(c: Ctx): Promise<Response> {
	const build = await requireBuild(c)
	const headers = new Headers()
	const last = c.request.headers.get("last-event-id")
	if (last !== null) headers.set("last-event-id", last)
	const live = await session(c, build.id).fetch(`https://build-session/logs${c.url.search}`, {
		headers,
	})
	if (live.status !== 404) return live

	// The session has no state (evicted or never started): finished builds keep their log in R2.
	const object = await c.env.BUCKET.get(`logs/${build.id}.ndjson`)
	if (object === null) throw new HttpError(404, "no log available for this build")
	const entries = (await object.text())
		.split("\n")
		.filter((l) => l !== "")
		.map((l) => JSON.parse(l) as { t: number; stream: string; line: string })
	if (c.url.searchParams.get("format") === "text") {
		return new Response(entries.map((e) => `${e.line}\n`).join(""), {
			headers: { "content-type": "text/plain; charset=utf-8" },
		})
	}
	const after = Number.parseInt(last ?? "0", 10) || 0
	let body = ""
	entries.forEach((e, i) => {
		if (i + 1 > after) body += sseLog(i + 1, e)
	})
	body += sseStatus(build.status)
	return new Response(body, {
		headers: { "content-type": "text/event-stream", "cache-control": "no-cache" },
	})
}

export const buildRoutes: Route[] = [
	{ method: "POST", path: "/builds", access: { scope: "build" }, handler: createBuild },
	{
		method: "GET",
		path: "/builds",
		access: { scope: "build" },
		async handler(c) {
			const limit = Math.min(
				Math.max(Number.parseInt(c.url.searchParams.get("limit") ?? "50", 10) || 50, 1),
				200,
			)
			return json({ items: await listBuilds(c.env.DB, limit) })
		},
	},
	{
		method: "GET",
		path: "/builds/:id",
		access: { scope: "build" },
		async handler(c) {
			return json(await requireBuild(c))
		},
	},
	{
		method: "GET",
		path: "/builds/:id/source",
		access: { scope: "build" },
		async handler(c) {
			const build = await requireBuild(c)
			const object = await c.env.BUCKET.get(`sources/${build.id}.tar`)
			if (object === null) throw new HttpError(404, "source archive not found")
			return new Response(object.body, {
				headers: {
					"content-type": "application/x-tar",
					"content-disposition": `attachment; filename="${build.id}.tar"`,
				},
			})
		},
	},
	{ method: "GET", path: "/builds/:id/logs", access: { scope: "build" }, handler: logs },
]
