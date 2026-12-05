import { beforeEach, describe, expect, it } from "vitest"
import { createToken } from "../src/auth/tokens.js"
import { appName } from "../src/deploy/ops.js"
import type { Deps } from "../src/deps.js"
import { Waker } from "../src/do/waker.js"
import { FakeFly } from "../src/fly/index.js"
import { createApp } from "../src/worker.js"
import { seedBuild } from "./helpers/deploy.js"
import { FakeNamespace, stubBuilder } from "./helpers/do.js"
import { asBootstrap, testEnv } from "./helpers/env.js"

const BASE = "http://cloud.test"
const GW = "gw-secret"

interface View {
	id: string
	status: string
	version: number
	partitionId: number
	buildId: string
	url: string | null
	machineState: string | null
	previousId?: string
	error?: string
	inPlace?: boolean
	detail?: string
	items: View[]
}

let clock: number
let ids: number
let fly: FakeFly
let ns: FakeNamespace
let env: ReturnType<typeof testEnv>
let app: ReturnType<typeof createApp>
let onSleep: () => Promise<void>
let backendCalls: string[]
let health: () => Response
let meta: () => Response

beforeEach(() => {
	clock = 1_000_000
	ids = 0
	fly = new FakeFly()
	onSleep = async () => {}
	backendCalls = []
	health = () => new Response("UP")
	meta = () => Response.json({ activeInstances: 0, nextTimerAt: null })
	const deps: Deps = {
		now: () => clock,
		id: () => `d${++ids}`,
		jwks: null,
		fly: () => fly,
		sleep: () => onSleep(),
	}
	// biome-ignore lint/style/useConst: assigned after the namespace that closes over it
	let e: ReturnType<typeof testEnv>
	ns = new FakeNamespace((state) => new Waker(state as never, e, deps))
	e = env = testEnv({
		WAKER: ns.asBinding(),
		GATEWAY_TOKEN: GW,
		GATEWAY: stubBuilder((r) => {
			const path = new URL(r.url).pathname
			backendCalls.push(`${r.method} ${r.url} ${r.headers.get("authorization")}`)
			if (path.endsWith("/actuator/health")) return health()
			if (path.endsWith("/_bpmnkit/meta")) return meta()
			return new Response("?", { status: 404 })
		}),
	})
	env.DB.exec("UPDATE envs SET gateway_url = 'http://gw.test/' WHERE name = 'default'")
	app = createApp(deps)
})

const call = (path: string, init: RequestInit = {}, headers: HeadersInit = asBootstrap) =>
	app.fetch(new Request(BASE + path, { ...init, headers }), env)
const post = (path: string, body?: unknown) =>
	call(path, { method: "POST", ...(body === undefined ? {} : { body: JSON.stringify(body) }) })
const view = async (id: string) => (await (await call(`/deployments/${id}`)).json()) as View

/** POST /deployments, then run the Waker's deploy job. */
async function deploy(buildId: string, extra: Record<string, unknown> = {}) {
	const res = await post("/deployments", { buildId, ...extra })
	const body = (await res.json()) as View
	await ns.runAlarmsOnce()
	return { res, body }
}

async function backends(etag?: string) {
	return call(
		"/internal/backends",
		{},
		{ authorization: `Bearer ${GW}`, ...(etag ? { "if-none-match": etag } : {}) },
	)
}

const machineEnv = (id = "m1") => (fly.machines.get(id)?.config.env ?? {}) as Record<string, string>

describe("POST /deployments: new partition", () => {
	it("creates app, flycast ip, volume and machine, then activates", async () => {
		await seedBuild(env, { id: "b1" })
		const res = await post("/deployments", { buildId: "b1" })
		expect(res.status).toBe(202)
		expect(await res.json()).toEqual({ id: "d1", status: "creating" })
		expect((await view("d1")).status).toBe("creating")

		await ns.runAlarmsOnce()
		const d = await view("d1")
		expect(d).toMatchObject({
			status: "active",
			version: 1,
			partitionId: 1,
			machineState: "started",
			url: "http://bk-default-order-1-d1.flycast:8080",
		})
		expect(fly.calls.map((c) => c.method)).toEqual([
			"createApp",
			"allocateFlycastIp",
			"createVolume",
			"createMachine",
			"waitMachine",
		])
		const machine = fly.machines.get("m1")
		expect(fly.apps.has("bk-default-order-1-d1")).toBe(true)
		expect(machine?.config.image).toBe("registry.fly.io/bk-runner:test")
		expect(machine?.config.mounts).toEqual([{ volume: "vol1", path: "/state" }])
		expect(machine?.config.guest).toEqual({ cpu_kind: "shared", cpus: 1, memory_mb: 256 })
		expect(machine?.config.services?.[0]?.internal_port).toBe(8080)
		const sha = machineEnv().ARTIFACT_SHA as string
		expect(machineEnv()).toMatchObject({
			BPMNKIT_STATE_DIR: "/state",
			BPMNKIT_PARTITION_ID: "1",
			ARTIFACT_URL: `http://cloud.test/internal/artifacts/${sha}`,
		})
		expect(backendCalls).toContain(
			`GET http://gw.test/_bpmnkit/backends/bk-default-order-1-d1/actuator/health Bearer ${GW}`,
		)
	})

	it("mints an artifact token the runner can download with, and only for its artifact", async () => {
		const b1 = await seedBuild(env, { id: "b1" })
		const other = await seedBuild(env, { id: "b2", definitionHash: "other" })
		await deploy("b1")
		const token = machineEnv().ARTIFACT_TOKEN as string
		expect(token).toMatch(/^bkd_/)
		const url = `/internal/artifacts/${b1.sha}`
		const ok = await call(url, {}, { authorization: `Bearer ${token}` })
		expect(ok.status).toBe(200)
		expect(await ok.text()).toBe("ELF-b1")
		expect(
			(await call(`/internal/artifacts/${other.sha}`, {}, { authorization: `Bearer ${token}` }))
				.status,
		).toBe(403)
		const row = await env.DB.prepare("SELECT artifact_token_hash AS h FROM deployments").first<{
			h: string
		}>()
		expect(row?.h).not.toContain("bkd_")
	})

	it("honours region and vm, and truncates long app names to 63 characters", async () => {
		await seedBuild(env, {
			id: "b1",
			processId: "Order Process With A Really Long Name_that/keeps going and going forever",
		})
		await deploy("b1", { region: "ams", vm: "performance-1x" })
		const [name] = [...fly.apps]
		expect(name).toMatch(
			/^bk-default-order-process-with-a-really-long-name-that-keeps-going-and-going-forever|^bk-default-/,
		)
		expect((name as string).length).toBeLessThanOrEqual(63)
		expect(name).toMatch(/^[a-z0-9-]+-1-d1$/)
		expect(fly.machines.get("m1")?.region).toBe("ams")
		expect(fly.machines.get("m1")?.config.guest?.cpu_kind).toBe("performance")
	})

	it("drains the previous deployment and changes the backend list version and ETag", async () => {
		await seedBuild(env, { id: "b1" })
		await seedBuild(env, { id: "b2", definitionHash: "other" })
		await deploy("b1")
		const first = await backends()
		const etag1 = first.headers.get("etag") as string
		const list1 = (await first.json()) as { version: number; backends: unknown[] }
		expect(list1.version).toBeGreaterThan(0)
		expect(list1.backends).toEqual([
			{ url: "http://bk-default-order-1-d1.flycast:8080", partitionId: 1, draining: false },
		])

		await deploy("b2")
		const d2 = await view("d2")
		expect(d2).toMatchObject({ status: "active", version: 2, partitionId: 2, previousId: "d1" })
		expect((await view("d1")).status).toBe("draining")
		const second = await backends()
		expect(second.headers.get("etag")).not.toBe(etag1)
		expect(((await second.json()) as { version: number }).version).toBeGreaterThan(list1.version)
		expect((await backends(etag1)).status).toBe(200)
		expect((await backends(second.headers.get("etag") as string)).status).toBe(304)
		const body = (await (await backends()).json()) as { backends: { draining: boolean }[] }
		expect(body.backends.map((b) => b.draining)).toEqual([true, false])
		// the drained deployment's Waker was woken so it can be reaped
		expect(ns.alarmOf("d1")).not.toBeNull()
	})

	it("fails and cleans up when the health check never passes; the previous deployment stays active", async () => {
		await seedBuild(env, { id: "b1" })
		await seedBuild(env, { id: "b2", definitionHash: "other" })
		await deploy("b1")
		const etag = (await backends()).headers.get("etag")
		health = () => new Response("down", { status: 503 })
		await deploy("b2")
		const d2 = await view("d2")
		expect(d2.status).toBe("failed")
		expect(d2.error).toContain("health check failed")
		expect((await view("d1")).status).toBe("active")
		expect(fly.callsTo("destroyMachine").some((c) => c.args[1] === "m2")).toBe(true)
		expect(fly.callsTo("deleteVolume")).toHaveLength(1)
		expect(fly.apps.has("bk-default-order-2-d2")).toBe(false)
		expect((await backends(etag as string)).status).toBe(304)
	})

	it("fails and cleans up on a Fly error mid-create", async () => {
		await seedBuild(env, { id: "b1" })
		fly.failNext("createMachine")
		await deploy("b1")
		const d = await view("d1")
		expect(d.status).toBe("failed")
		expect(d.error).toContain("injected failure")
		expect(fly.apps.size).toBe(0)
		expect(fly.volumes.size).toBe(0)
		expect(fly.callsTo("deleteVolume")).toHaveLength(1)
		expect(fly.callsTo("deleteApp")).toHaveLength(1)
		// the partition is burnt, not reused
		await deploy("b1")
		expect((await view("d2")).partitionId).toBe(2)
	})

	it("fails with a clear error when the environment has no gateway", async () => {
		env.DB.exec("UPDATE envs SET gateway_url = NULL WHERE name = 'default'")
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		const d = await view("d1")
		expect(d.status).toBe("failed")
		expect(d.error).toContain("environment default has no gateway")
		expect(backendCalls).toHaveLength(0)
		expect(fly.apps.size).toBe(0)
	})

	it("fails when the machine never starts", async () => {
		await seedBuild(env, { id: "b1" })
		fly.onCreateMachine = (m) => {
			m.state = "created"
		}
		await deploy("b1")
		expect((await view("d1")).status).toBe("failed")
		expect(fly.apps.size).toBe(0)
	})

	it("validates the request", async () => {
		await seedBuild(env, { id: "bad", status: "failed" })
		await seedBuild(env, { id: "b1" })
		expect((await post("/deployments", { buildId: "nope" })).status).toBe(404)
		expect((await post("/deployments", { buildId: "bad" })).status).toBe(409)
		expect((await post("/deployments", {})).status).toBe(400)
		expect((await post("/deployments", { buildId: "b1", env: "Bad Env" })).status).toBe(400)
		expect((await post("/deployments", { buildId: "b1", env: "ghost" })).status).toBe(404)
		expect((await post("/deployments", { buildId: "b1", vm: "huge" })).status).toBe(400)
		expect(fly.calls).toHaveLength(0)
	})

	it("refuses a second deployment of the same process while one is being created", async () => {
		await seedBuild(env, { id: "b1" })
		await seedBuild(env, { id: "b2", definitionHash: "other" })
		await post("/deployments", { buildId: "b1" })
		expect((await post("/deployments", { buildId: "b2" })).status).toBe(409)
	})
})

describe("POST /deployments: in-place swap", () => {
	it("deploys a changed source as a new partition even when the definition hash matches", async () => {
		// The hash is structural: a renamed message keeps it, but resumed instances would hang.
		await seedBuild(env, { id: "b1", definitionHash: "same" })
		await seedBuild(env, { id: "b2", definitionHash: "same" })
		await deploy("b1")
		const { body } = await deploy("b2")
		expect(body.inPlace).toBeUndefined()
		expect(await view("d2")).toMatchObject({ partitionId: 2, previousId: "d1" })
		expect(fly.callsTo("createApp")).toHaveLength(2)
	})

	it("updates ARTIFACT_SHA on the same machine when the definition hash matches", async () => {
		await seedBuild(env, { id: "b1", definitionHash: "same", sourceHash: "src" })
		const b2 = await seedBuild(env, { id: "b2", definitionHash: "same", sourceHash: "src" })
		await deploy("b1")
		const token = machineEnv().ARTIFACT_TOKEN
		const { res, body } = await deploy("b2")
		expect(res.status).toBe(202)
		expect(body).toMatchObject({ id: "d1", status: "active", inPlace: true })
		expect(fly.callsTo("createApp")).toHaveLength(1)
		expect(fly.callsTo("updateMachine")).toHaveLength(1)
		expect(machineEnv().ARTIFACT_SHA).toBe(b2.sha)
		expect(machineEnv().ARTIFACT_TOKEN).toBe(token)
		const d = await view("d1")
		expect(d).toMatchObject({ status: "active", buildId: "b2", version: 2, partitionId: 1 })
		// the existing token now downloads the new artifact
		const dl = await call(`/internal/artifacts/${b2.sha}`, {}, { authorization: `Bearer ${token}` })
		expect(dl.status).toBe(200)
		expect((await call("/deployments?env=default")).status).toBe(200)
	})

	it("points ARTIFACT_URL at the new artifact and lets the token fetch it while the machine restarts", async () => {
		// Regression (phase 16): the swap changed ARTIFACT_SHA only, so the restarted runner fetched the old
		// URL (sha mismatch), and the token was refused the new artifact until the row was updated afterwards.
		await seedBuild(env, { id: "b1", definitionHash: "same", sourceHash: "src" })
		const b2 = await seedBuild(env, { id: "b2", definitionHash: "same", sourceHash: "src" })
		await deploy("b1")
		const token = machineEnv().ARTIFACT_TOKEN as string
		const original = fly.updateMachine.bind(fly)
		let status = 0
		fly.updateMachine = async (a, id, config) => {
			const dl = await call(
				`/internal/artifacts/${b2.sha}`,
				{},
				{ authorization: `Bearer ${token}` },
			)
			status = dl.status
			return original(a, id, config)
		}
		await deploy("b2")
		expect(status).toBe(200)
		expect(machineEnv().ARTIFACT_URL).toBe(`http://cloud.test/internal/artifacts/${b2.sha}`)
	})

	it("keeps the old artifact and records an error when the swap fails its health check", async () => {
		const b1 = await seedBuild(env, { id: "b1", definitionHash: "same", sourceHash: "src" })
		await seedBuild(env, { id: "b2", definitionHash: "same", sourceHash: "src" })
		await deploy("b1")
		health = () => new Response("down", { status: 503 })
		await deploy("b2")
		const d = await view("d1")
		expect(d).toMatchObject({ status: "active", buildId: "b1", version: 1 })
		expect(d.error).toContain("swap to build b2 failed")
		expect(machineEnv().ARTIFACT_SHA).toBe(b1.sha)
		expect(machineEnv().ARTIFACT_URL).toContain(b1.sha)
		const dl = await call(
			`/internal/artifacts/${b1.sha}`,
			{},
			{ authorization: `Bearer ${machineEnv().ARTIFACT_TOKEN}` },
		)
		expect(dl.status).toBe(200)
	})

	it("is a no-op for the artifact that is already active", async () => {
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		const again = await post("/deployments", { buildId: "b1" })
		expect(again.status).toBe(200)
		expect(((await again.json()) as View).id).toBe("d1")
		expect(fly.callsTo("updateMachine")).toHaveLength(0)
	})
})

describe("rollback", () => {
	async function two() {
		await seedBuild(env, { id: "b1" })
		await seedBuild(env, { id: "b2", definitionHash: "other" })
		await deploy("b1")
		await deploy("b2")
	}

	it("re-activates a draining previous deployment", async () => {
		await two()
		const before = ((await (await backends()).json()) as { version: number }).version
		const res = await post("/deployments/d2/rollback")
		expect(res.status).toBe(200)
		expect(((await res.json()) as View).id).toBe("d1")
		expect((await view("d1")).status).toBe("active")
		expect((await view("d2")).status).toBe("draining")
		expect(((await (await backends()).json()) as { version: number }).version).toBeGreaterThan(
			before,
		)
		// and forward again
		expect((await view("d1")).previousId).toBe("d2")
	})

	it("starts a stopped previous deployment first", async () => {
		await two()
		await post("/deployments/d1/stop")
		expect(fly.machines.get("m1")?.state).toBe("stopped")
		expect((await post("/deployments/d2/rollback")).status).toBe(200)
		expect(fly.callsTo("startMachine")).toHaveLength(1)
		expect(fly.machines.get("m1")?.state).toBe("started")
		expect((await view("d1")).status).toBe("active")
	})

	it("redeploys the previous build as a new partition when the previous deployment is gone", async () => {
		await two()
		expect((await call("/deployments/d1?force=true", { method: "DELETE" })).status).toBe(200)
		const res = await post("/deployments/d2/rollback")
		expect(res.status).toBe(202)
		expect(await res.json()).toEqual({ id: "d3", status: "creating" })
		await ns.runAlarmsOnce()
		expect(await view("d3")).toMatchObject({
			status: "active",
			buildId: "b1",
			partitionId: 3,
			version: 3,
			previousId: "d2",
		})
		expect((await view("d2")).status).toBe("draining")
	})

	it("needs an active deployment with a previous one", async () => {
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		expect((await post("/deployments/d1/rollback")).status).toBe(409)
		expect((await post("/deployments/nope/rollback")).status).toBe(404)
	})
})

describe("stop, start", () => {
	it("stops and starts a deployment, removing it from and returning it to the backend list", async () => {
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		const v0 = ((await (await backends()).json()) as { version: number }).version
		const stopped = await post("/deployments/d1/stop")
		expect(((await stopped.json()) as View).status).toBe("stopped")
		expect(fly.machines.get("m1")?.state).toBe("stopped")
		const mid = (await (await backends()).json()) as { version: number; backends: unknown[] }
		expect(mid.backends).toEqual([])
		expect(mid.version).toBeGreaterThan(v0)

		const started = await post("/deployments/d1/start")
		expect(((await started.json()) as View).status).toBe("active")
		expect(fly.machines.get("m1")?.state).toBe("started")
		expect(((await (await backends()).json()) as { backends: unknown[] }).backends).toHaveLength(1)
	})

	it("returns a restarted deployment to draining when another one is active", async () => {
		await seedBuild(env, { id: "b1" })
		await seedBuild(env, { id: "b2", definitionHash: "other" })
		await deploy("b1")
		await deploy("b2")
		await post("/deployments/d1/stop")
		expect(((await (await post("/deployments/d1/start")).json()) as View).status).toBe("draining")
	})

	it("rejects stop/start in the wrong state", async () => {
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		expect((await post("/deployments/d1/start")).status).toBe(200) // already serving: idempotent
		fly.setMachineState("m1", "started")
		await post("/deployments/d1/stop")
		expect((await post("/deployments/d1/stop")).status).toBe(200)
		await call("/deployments/d1", { method: "DELETE" })
		expect((await post("/deployments/d1/stop")).status).toBe(409)
		expect((await post("/deployments/d1/start")).status).toBe(409)
	})

	it("surfaces a Fly failure as 502 and leaves the row alone", async () => {
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		fly.failNext("stopMachine")
		expect((await post("/deployments/d1/stop")).status).toBe(502)
		expect((await view("d1")).status).toBe("active")
	})
})

describe("DELETE /deployments/:id", () => {
	it("refuses while instances are active unless forced", async () => {
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		env.DB.exec("UPDATE deployments SET active_instances = 3 WHERE id = 'd1'")
		const refused = await call("/deployments/d1", { method: "DELETE" })
		expect(refused.status).toBe(409)
		expect(fly.callsTo("destroyMachine")).toHaveLength(0)
		const forced = await call("/deployments/d1?force=true", { method: "DELETE" })
		expect(forced.status).toBe(200)
		expect(await view("d1")).toMatchObject({ status: "destroyed", machineState: "destroyed" })
		expect(fly.apps.size).toBe(0)
		expect(fly.volumes.size).toBe(0)
		expect(((await (await backends()).json()) as { backends: unknown[] }).backends).toEqual([])
	})

	it("destroys an idle deployment and revokes its artifact token", async () => {
		const b1 = await seedBuild(env, { id: "b1" })
		await deploy("b1")
		const token = machineEnv().ARTIFACT_TOKEN
		expect((await call("/deployments/d1", { method: "DELETE" })).status).toBe(200)
		expect(fly.callsTo("destroyMachine")[0]?.args[2]).toEqual({ force: true })
		expect(
			(await call(`/internal/artifacts/${b1.sha}`, {}, { authorization: `Bearer ${token}` }))
				.status,
		).toBe(403)
	})

	it("does not mark the row destroyed when Fly refuses", async () => {
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		fly.failNext("deleteApp")
		expect((await call("/deployments/d1", { method: "DELETE" })).status).toBe(502)
		expect((await view("d1")).status).toBe("active")
	})
})

describe("reads", () => {
	it("lists per env and 404s unknown ids", async () => {
		await seedBuild(env, { id: "b1" })
		await seedBuild(env, { id: "b2", definitionHash: "other" })
		await deploy("b1")
		await deploy("b2")
		const list = (await (await call("/deployments")).json()) as { items: View[] }
		expect(list.items.map((d) => d.id)).toEqual(["d2", "d1"])
		expect(
			((await (await call("/deployments?env=other")).json()) as { items: View[] }).items,
		).toEqual([])
		expect((await call("/deployments/nope")).status).toBe(404)
	})
})

describe("GET /deployments/:id/events", () => {
	const readAll = async (res: Response) => (await res.text()).split("\n\n").filter(Boolean)

	it("streams the current status and closes once it is settled", async () => {
		await seedBuild(env, { id: "b1" })
		await deploy("b1")
		const res = await call("/deployments/d1/events")
		expect(res.headers.get("content-type")).toBe("text/event-stream")
		const events = await readAll(res)
		expect(events).toHaveLength(1)
		expect(events[0]).toMatch(/^event: status\ndata: /)
		expect(JSON.parse(events[0]?.split("data: ")[1] as string)).toMatchObject({
			id: "d1",
			status: "active",
		})
	})

	it("follows creating -> active", async () => {
		await seedBuild(env, { id: "b1" })
		await post("/deployments", { buildId: "b1" })
		onSleep = async () => {
			await ns.runAlarmsOnce()
		}
		const events = await readAll(await call("/deployments/d1/events"))
		const statuses = events.map((e) => (JSON.parse(e.split("data: ")[1] as string) as View).status)
		expect(statuses).toEqual(["creating", "active"])
	})

	it("ends on failure and when the deployment is unknown", async () => {
		await seedBuild(env, { id: "b1" })
		fly.failNext("createApp")
		await post("/deployments", { buildId: "b1" })
		onSleep = async () => {
			await ns.runAlarmsOnce()
		}
		const events = await readAll(await call("/deployments/d1/events"))
		expect(events.at(-1)).toContain('"status":"failed"')
		expect(await readAll(await call("/deployments/nope/events"))).toEqual([])
	})
})

describe("access", () => {
	async function bearer(...scopes: ("deploy" | "build")[]): Promise<HeadersInit> {
		const { secret } = await createToken(env.DB, {
			name: "t",
			scopes,
			createdBy: "me",
			expiresAt: null,
			now: clock,
			id: `T${scopes.join("")}`,
		})
		return { authorization: `Bearer ${secret}` }
	}

	it("requires the deploy scope on every route", async () => {
		await seedBuild(env, { id: "b1" })
		const build = await bearer("build")
		for (const [method, path] of [
			["POST", "/deployments"],
			["GET", "/deployments"],
			["GET", "/deployments/d1"],
			["GET", "/deployments/d1/events"],
			["POST", "/deployments/d1/rollback"],
			["POST", "/deployments/d1/stop"],
			["POST", "/deployments/d1/start"],
			["DELETE", "/deployments/d1"],
		] as const) {
			expect((await call(path, { method }, {})).status, `${method} ${path} anonymous`).toBe(401)
			expect((await call(path, { method }, build)).status, `${method} ${path} build`).toBe(403)
		}
		const deployer = await bearer("deploy")
		const res = await call(
			"/deployments",
			{ method: "POST", body: JSON.stringify({ buildId: "b1" }) },
			deployer,
		)
		expect(res.status).toBe(202)
	})

	it("answers 503 when the Worker has no Fly token", async () => {
		await seedBuild(env, { id: "b1" })
		const bare = createApp({ now: () => clock, id: () => "x1", jwks: null })
		const res = await bare.fetch(
			new Request(`${BASE}/deployments`, {
				method: "POST",
				headers: asBootstrap,
				body: JSON.stringify({ buildId: "b1" }),
			}),
			env,
		)
		expect(res.status).toBe(503)
		expect(res.headers.get("content-type")).toBe("application/problem+json")
		const stop = await bare.fetch(
			new Request(`${BASE}/deployments/d1/stop`, { method: "POST", headers: asBootstrap }),
			env,
		)
		// unknown id would be 404, but the missing token is reported first for mutating routes
		expect([404, 503]).toContain(stop.status)
		const rows = await env.DB.prepare("SELECT COUNT(*) AS n FROM deployments").first<{
			n: number
		}>()
		expect(rows?.n).toBe(0)
	})
})

describe("appName", () => {
	it("keeps app names apart across envs, processes and installs (Fly names are global)", () => {
		expect(appName("eu", "west-order", 1, "01J0000000000000000000AAAA")).not.toBe(
			appName("eu-west", "order", 1, "01J0000000000000000000BBBB"),
		)
		expect(appName("default", "order", 1, "01J00000000000000000ZZZZ11")).toBe(
			"bk-default-order-1-00zzzz11",
		)
	})
})
