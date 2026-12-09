// The browser-equivalent half of tools/cloud/e2e.sh: every call is one the studio or a job worker makes
// against the Worker's public API. Env: WORKER GATEWAY FLY CP_TOKEN GATEWAY_URL GATEWAY_TOKEN BPMN BPMN_V2 ROOT.
import { existsSync, readFileSync } from "node:fs"
import { join } from "node:path"

const { WORKER, FLY, CP_TOKEN, GATEWAY_URL, GATEWAY_TOKEN, BPMN, BPMN_V2, ROOT } = process.env
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const t0 = Date.now()
const step = (s) => console.log(`\n-- [${Math.round((Date.now() - t0) / 1000)}s] ${s}`)
const fail = (m) => {
	throw new Error(`FAIL: ${m}`)
}
const ok = (c, m) => c || fail(m)

async function call(method, path, { body, token = CP_TOKEN, headers = {}, raw } = {}) {
	const h = { authorization: `Bearer ${token}`, ...headers }
	let b = body
	if (body !== undefined && !(body instanceof FormData)) {
		h["content-type"] = "application/json"
		b = JSON.stringify(body)
	}
	const res = await fetch(`${WORKER}${path}`, { method, headers: h, body: b })
	const text = await res.text()
	if (raw) return { status: res.status, text }
	let json
	try {
		json = text ? JSON.parse(text) : undefined
	} catch {}
	return { status: res.status, json, text }
}
const must = async (p, expect, what) => {
	const r = await p
	ok(expect.includes(r.status), `${what}: HTTP ${r.status} ${r.text.slice(0, 300)}`)
	return r
}
/** Polls `fn` until it returns a truthy value. */
async function until(what, fn, { secs = 60, every = 500 } = {}) {
	const end = Date.now() + secs * 1000
	let last
	while (Date.now() < end) {
		try {
			last = await fn()
			if (last) return last
		} catch (e) {
			last = e.message
		}
		await sleep(every)
	}
	return fail(
		`timeout waiting for ${what} (last: ${typeof last === "string" ? last : JSON.stringify(last)})`,
	)
}

const form = (xml, name = "order.bpmn") => {
	const f = new FormData()
	f.append("bpmn", new Blob([xml], { type: "application/xml" }), name)
	f.append("profile", "cloud")
	return f
}
async function build(xml, what) {
	const r = await must(
		call("POST", "/builds", { body: form(xml) }),
		[200, 201],
		`POST /builds (${what})`,
	)
	const id = r.json.id
	const b = await until(
		`build ${what}`,
		async () => {
			const g = (await call("GET", `/builds/${id}`)).json
			if (g.status === "failed") {
				const log = (await call("GET", `/builds/${id}/logs?format=text`, { raw: true })).text
				fail(`build ${what} failed: ${JSON.stringify(g.diagnostics)}\n${log.slice(-1500)}`)
			}
			return g.status === "succeeded" ? g : null
		},
		{ secs: 900, every: 1000 },
	)
	ok(/^[0-9a-f]{64}$/.test(b.artifact), "artifact sha")
	ok(b.processIds?.includes("order"), `processIds ${JSON.stringify(b.processIds)}`)
	ok(b.jobTypes?.includes("charge-payment"), `jobTypes ${JSON.stringify(b.jobTypes)}`)
	ok(typeof b.definitionHash === "string" && b.definitionHash.length > 0, "definitionHash")
	return b
}
const deployments = async () =>
	(await call("GET", "/deployments?env=default")).json.items ??
	(await call("GET", "/deployments?env=default")).json
const dep = async (id) => (await call("GET", `/deployments/${id}`)).json
const flyState = async () => await (await fetch(`${FLY}/_fake/state`)).json()

step("health, whoami, scoped token")
ok((await must(call("GET", "/health", { token: "" }), [200], "health")).json.ok, "health ok")
const who = (await must(call("GET", "/whoami"), [200], "whoami")).json
ok(who.scopes.includes("admin"), "bootstrap is admin")
const tok = (
	await must(
		call("POST", "/tokens", { body: { name: "e2e-c8", scopes: ["c8:default"] } }),
		[200, 201],
		"mint token",
	)
).json
const C8TOKEN = tok.secret ?? tok.token
ok(
	typeof C8TOKEN === "string" && C8TOKEN.startsWith("bk_"),
	`token secret in ${JSON.stringify(Object.keys(tok))}`,
)
ok((await call("GET", "/builds", { token: C8TOKEN })).status === 403, "c8 token cannot list builds")
ok((await call("GET", "/builds", { token: "nope" })).status === 401, "bad token is 401")

step("environment gateway_url")
await must(
	call("PUT", "/envs/default", { body: { gatewayUrl: GATEWAY_URL } }),
	[200, 201],
	"PUT /envs/default",
)

step("compile-wasm diagnostics (browser step)")
if (existsSync(join(ROOT, "packages/compile-wasm/src/generated/bpmnkit_codegen_wasm.js"))) {
	const { loadCompiler } = await import(join(ROOT, "packages/compile-wasm/src/index.ts")).catch(
		() => ({}),
	)
	if (loadCompiler) {
		// Node's fetch cannot read file:// URLs, so hand the module bytes over as the browser gets them.
		const wasm = readFileSync(
			join(ROOT, "packages/compile-wasm/src/generated/bpmnkit_codegen_wasm_bg.wasm"),
		)
		const diags = (await loadCompiler(wasm)).check(readFileSync(BPMN, "utf8"))
		ok(diags.length === 0, `wasm diagnostics: ${JSON.stringify(diags)}`)
		console.log("wasm check: no diagnostics")
	} else console.log("SKIP wasm check: cannot import packages/compile-wasm (needs a TS loader)")
} else
	console.log(
		"SKIP wasm check: packages/compile-wasm is not built (needs wasm32 target + wasm-bindgen)",
	)

const xml1 = readFileSync(BPMN, "utf8")
step("build v1 (real build agent + bpmnkit compile)")
const b1 = await build(xml1, "v1")
console.log(`built ${b1.artifact.slice(0, 12)} hash=${b1.definitionHash} in ${b1.durationMs}ms`)
const again = await must(call("POST", "/builds", { body: form(xml1) }), [200], "dedupe rebuild")
ok(again.json.id === b1.id, "same source -> same build (dedupe)")
const logs = (await call("GET", `/builds/${b1.id}/logs?format=text`, { raw: true })).text
ok(logs.includes("uploading"), "build log contains the upload line")

step("deploy v1 (fake Fly spawns bpmnkit-runner; runner downloads the artifact from the Worker)")
const d1id = (
	await must(call("POST", "/deployments", { body: { buildId: b1.id } }), [202], "POST /deployments")
).json.id
const d1 = await until(
	"deployment v1 active",
	async () => {
		const d = await dep(d1id)
		if (d.status === "failed") fail(`deployment failed: ${d.error}`)
		return d.status === "active" ? d : null
	},
	{ secs: 120 },
)
ok(d1.url?.includes("/_flycast/bk-default-order-"), `flycast url ${d1.url}`)
{
	// The Worker's only path to a process app: the gateway pass-through (token-checked).
	const via = `${GATEWAY_URL}/_bpmnkit/backends/${d1.url.split("/_flycast/")[1]}/_bpmnkit/meta`
	ok((await fetch(via)).status === 401, "gateway pass-through needs the gateway token")
	const meta = await fetch(via, { headers: { authorization: `Bearer ${GATEWAY_TOKEN}` } })
	ok(meta.status === 200, `gateway pass-through reaches the app: HTTP ${meta.status}`)
}
ok(
	(
		await must(
			call("POST", "/deployments", { body: { buildId: b1.id } }),
			[200, 409],
			"redeploy same artifact",
		)
	).status === 200,
	"same artifact is a no-op",
)

const C8 = (p, o = {}) => call(o.method ?? "GET", `/c8/default/v2${p}`, { token: C8TOKEN, ...o })
const API = (p, o = {}) =>
	call(o.method ?? "GET", `/api${p}`, {
		token: C8TOKEN,
		headers: { "x-profile": "cloud:default" },
		...o,
	})

step("gateway picks the backend up (deploy-check, then C8 REST)")
await until(
	"gateway routes /v2/deployments",
	async () => {
		const f = new FormData()
		f.append("resources", new Blob([xml1], { type: "application/xml" }), "order.bpmn")
		const r = await C8("/deployments", { method: "POST", body: f })
		return r.status < 300 ? r : null
	},
	{ secs: 60 },
)

async function worker(stop) {
	// A stock C8 REST worker (like tools/compiled-showcase/worker.mjs, without the Node client).
	while (!stop.done) {
		const r = await C8("/jobs/activation", {
			method: "POST",
			body: {
				type: "charge-payment",
				worker: "e2e",
				timeout: 30000,
				maxJobsToActivate: 5,
				requestTimeout: 1000,
			},
		}).catch(() => null)
		for (const j of r?.json?.jobs ?? []) {
			await C8(`/jobs/${j.jobKey}/completion`, {
				method: "POST",
				body: { variables: { charged: true } },
			})
			stop.completed.push(j.jobKey)
		}
		await sleep(300)
	}
}
const stop = { done: false, completed: [] }
const workerP = worker(stop)

const start = async (orderId, via = "c8") => {
	const body = { processDefinitionId: "order", variables: { orderId } }
	const r =
		via === "c8"
			? await C8("/process-instances", { method: "POST", body })
			: await API("/process-instances", { method: "POST", body })
	ok(
		r.status === 200 || r.status === 201,
		`start instance via ${via}: ${r.status} ${r.text.slice(0, 200)}`,
	)
	return String(r.json.processInstanceKey)
}
const state = async (key) => (await C8(`/process-instances/${key}`)).json?.state
const finish = async (orderId, key) => {
	await until(`job completed for ${orderId}`, () => stop.completed.length > 0 && true)
	await until(`message publication ${orderId}`, async () => {
		const r = await C8("/messages/publication", {
			method: "POST",
			body: { name: "payment-confirmed", correlationKey: orderId, timeToLive: 60000 },
		})
		return r.status < 300
	})
	const task = await until(`user task of ${key}`, async () => {
		const r = await C8("/user-tasks/search", {
			method: "POST",
			body: { filter: { processInstanceKey: key } },
		})
		return r.json?.items?.find((i) => String(i.processInstanceKey) === key || !i.processInstanceKey)
			?.userTaskKey
	})
	await must(
		C8(`/user-tasks/${task}/completion`, {
			method: "POST",
			body: { variables: { approved: true } },
		}),
		[200, 204],
		"complete user task",
	)
	await until(`instance ${key} COMPLETED`, async () => (await state(key)) === "COMPLETED", {
		secs: 30,
	})
}

step("instance A via /c8/default/v2: job, message, user task, COMPLETED")
const a = await start("o-a")
await finish("o-a", a)
const found = await C8("/process-instances/search", {
	method: "POST",
	body: { filter: { processDefinitionId: "order" } },
})
ok(
	found.json.items.some((i) => String(i.processInstanceKey) === a && i.state === "COMPLETED"),
	"search lists A as COMPLETED",
)

step("instance via the studio path: /api/* + x-profile cloud:default")
const viaApi = await start("o-api", "api")
ok((await API(`/process-instances/${viaApi}`)).json.processInstanceKey, "studio-path get")
const noProfile = await call("POST", "/api/process-instances/search", { token: C8TOKEN, body: {} })
ok(
	noProfile.status >= 400 && noProfile.status < 500,
	`/api without x-profile is a 4xx, got ${noProfile.status}`,
)

step("instance B left waiting, then in-place swap (same definition hash, new artifact)")
const bkey = await start("o-b")
const xml1b = xml1
	.replace("<?xml", "<!-- v1b -->\n<?xml")
	.replace(/^<!-- v1b -->\n(<\?xml[^>]*\?>)/, "$1\n<!-- v1b -->")
const b1b = await build(xml1b, "v1b")
ok(
	b1b.artifact !== b1.artifact && b1b.definitionHash === b1.definitionHash,
	"v1b: new artifact, same definitionHash",
)
const sw = await must(call("POST", "/deployments", { body: { buildId: b1b.id } }), [202], "swap")
ok(sw.json.inPlace === true && sw.json.id === d1id, `in-place swap ${JSON.stringify(sw.json)}`)
await until("swap applied", async () => {
	const d = await dep(d1id)
	if (d.error) fail(`swap error ${d.error}`)
	return d.version === 2 && d.status === "active"
})
const m = (await flyState()).find((x) => x.app === d1.url.split("/_flycast/")[1])
ok(
	m?.machines.length === 1 && m.machines[0].env.ARTIFACT_SHA === b1b.artifact,
	"machine env has the new ARTIFACT_SHA",
)
await until("B survives the restart", async () => (await state(bkey)) === "ACTIVE", { secs: 30 })

step("changed process: new partition, previous draining")
const b2 = await build(readFileSync(BPMN_V2, "utf8"), "v2")
ok(b2.definitionHash !== b1.definitionHash, "v2 has a different definitionHash")
const d2id = (
	await must(call("POST", "/deployments", { body: { buildId: b2.id } }), [202], "deploy v2")
).json.id
const d2 = await until(
	"v2 active",
	async () => {
		const d = await dep(d2id)
		if (d.status === "failed") fail(`v2 failed: ${d.error}`)
		return d.status === "active" ? d : null
	},
	{ secs: 120 },
)
ok(d2.partitionId !== d1.partitionId, "new partition id")
ok((await dep(d1id)).status === "draining", "v1 is draining")
await until("gateway sees both backends", async () => (await state(bkey)) === "ACTIVE", {
	secs: 30,
})
step("draining backend still serves its instance B; new instances go to v2")
await finish("o-b", bkey)
await sleep(3000) // gateway refresh interval is 1 s
const cKey = await start("o-c")
// Keys carry the partition id in their top bits (Zeebe layout: 51 key bits).
const partOf = (k) => Number(BigInt(k) >> 51n)
console.log(
	`partitions: A=${partOf(a)} B=${partOf(bkey)} C=${partOf(cKey)} v1=${d1.partitionId} v2=${d2.partitionId}`,
)
ok(
	partOf(bkey) === d1.partitionId && partOf(cKey) === d2.partitionId,
	"B stays on v1, C is minted on v2's partition",
)
await until(
	"v2 reports its active instance",
	async () => {
		const r = await call("GET", "/deployments?env=default")
		const l = r.json.items ?? r.json
		console.log(JSON.stringify(l.map((d) => [d.id.slice(-4), d.status, d.activeInstances])))
		return l.find((d) => d.id === d2id)?.activeInstances >= 1
	},
	{ secs: 30, every: 2000 },
)

step("rollback to v1 (previous machine still exists)")
const rb = await must(call("POST", `/deployments/${d2id}/rollback`), [200], "rollback")
ok(
	(await dep(d1id)).status === "active" && (await dep(d2id)).status === "draining",
	`rollback state ${rb.text}`,
)

step("stop / start")
await must(call("POST", `/deployments/${d1id}/stop`), [200, 202], "stop")
await until("machine stopped", async () =>
	(await flyState()).flatMap((a) => a.machines).some((x) => x.state === "stopped"),
)
ok((await dep(d1id)).status === "stopped", "row stopped")
await must(call("POST", `/deployments/${d1id}/start`), [200, 202], "start")
ok(["active", "draining"].includes((await dep(d1id)).status), "row running again")

step("delete: 409 while instances are active, then force")
const busy = await until(
	"a deployment with active instances",
	async () => {
		const list = await call("GET", "/deployments?env=default")
		return (list.json.items ?? list.json).find((d) => d.activeInstances > 0)
	},
	{ secs: 30 },
)
ok(
	(await call("DELETE", `/deployments/${busy.id}`)).status === 409,
	"delete refused with active instances",
)
stop.done = true
await workerP
for (const d of (await call("GET", "/deployments?env=default")).json.items ?? []) {
	if (d.status !== "destroyed")
		await must(call("DELETE", `/deployments/${d.id}?force=true`), [200, 202, 204], `delete ${d.id}`)
}
await until("fly is empty", async () => (await flyState()).length === 0)
console.log(`\nsteps done in ${Math.round((Date.now() - t0) / 1000)}s`)
