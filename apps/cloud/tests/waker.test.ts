import { beforeEach, describe, expect, it } from "vitest"
import { insertDeployment, updateDeployment } from "../src/db/deployments.js"
import type { Deps } from "../src/deps.js"
import { BACKOFF_BASE_MS, DRAIN_GRACE_MS, POKE_MIN_MS, POLL_MS, Waker } from "../src/do/waker.js"
import { FakeFly } from "../src/fly/index.js"
import { createApp } from "../src/worker.js"
import { seedBuild } from "./helpers/deploy.js"
import { FakeNamespace, stubBuilder } from "./helpers/do.js"
import { asBootstrap, testEnv } from "./helpers/env.js"

const T0 = 2_000_000
const META1 = "http://gw.test/_bpmnkit/backends/bk-default-order-1/_bpmnkit/meta"

let clock: number
let fly: FakeFly
let ns: FakeNamespace
let env: ReturnType<typeof testEnv>
let metaBody: () => Response
let metaCalls: string[]
let gatewayAuth: (string | null)[]
let deps: Deps

beforeEach(async () => {
	clock = T0
	fly = new FakeFly()
	metaCalls = []
	gatewayAuth = []
	metaBody = () => Response.json({ activeInstances: 0, nextTimerAt: null })
	deps = { now: () => clock, id: () => "x", jwks: null, fly: () => fly, sleep: async () => {} }
	// biome-ignore lint/style/useConst: assigned after the namespace that closes over it
	let e: ReturnType<typeof testEnv>
	ns = new FakeNamespace((state) => new Waker(state as never, e, deps))
	e = env = testEnv({
		WAKER: ns.asBinding(),
		GATEWAY_TOKEN: "gw-secret",
		GATEWAY: stubBuilder((r) => {
			metaCalls.push(r.url)
			gatewayAuth.push(r.headers.get("authorization"))
			return metaBody()
		}),
	})
	env.DB.exec("UPDATE envs SET gateway_url = 'http://gw.test' WHERE name = 'default'")
	await seedBuild(env, { id: "b1" })
})

/** An active/draining deployment row with a real (fake) machine behind it. */
async function seed(id: string, status: "active" | "draining" = "active", partition = 1) {
	const app = `bk-default-order-${partition}`
	await fly.createApp(app)
	const machine = await fly.createMachine(app, { region: "fra", config: { image: "x" } })
	await insertDeployment(env.DB, {
		id,
		env: "default",
		process_id: "order",
		version: partition,
		partition_id: partition,
		build_id: "b1",
		artifact: "a".repeat(64),
		definition_hash: "h",
		region: "fra",
		vm_size: "shared-cpu-1x",
		created_at: T0,
	})
	await updateDeployment(
		env.DB,
		id,
		{
			status,
			url: `http://${app}.flycast:8080`,
			fly_app: app,
			fly_machine_id: machine.id,
			machine_state: "started",
		},
		T0,
	)
	return { app, machine: machine.id }
}

const poke = (id: string) =>
	ns
		.get(ns.idFromName(id))
		.fetch("https://waker/poke", { method: "POST", body: JSON.stringify({ id }) })
const row = (id: string) =>
	env.DB.prepare("SELECT * FROM deployments WHERE id = ?").bind(id).first<Record<string, unknown>>()
const version = async () =>
	(
		await env.DB.prepare("SELECT backends_version AS v FROM envs WHERE name = 'default'").first<{
			v: number
		}>()
	)?.v

/** Wake the Waker the way activity does, then run its alarm once. */
async function refresh(id: string) {
	await poke(id)
	await ns.runAlarmsOnce()
}

describe("Waker alarm scheduling", () => {
	it("stores meta and sets the alarm at nextTimerAt", async () => {
		await seed("d1")
		const timer = T0 + 600_000
		metaBody = () => Response.json({ activeInstances: 2, nextTimerAt: timer })
		await refresh("d1")
		expect(metaCalls).toEqual([META1])
		expect(gatewayAuth).toEqual(["Bearer gw-secret"])
		expect(await row("d1")).toMatchObject({ active_instances: 2, next_timer_at: timer })
		expect(ns.alarmOf("d1")).toBe(timer)
	})

	it("never schedules an overdue timer in the past", async () => {
		await seed("d1")
		metaBody = () => Response.json({ activeInstances: 1, nextTimerAt: T0 - 5_000 })
		await refresh("d1")
		expect(ns.alarmOf("d1")).toBe(T0 + 1_000)
	})

	it("polls every minute while instances are active and no timer is pending", async () => {
		await seed("d1")
		metaBody = () => Response.json({ activeInstances: 3, nextTimerAt: null })
		await refresh("d1")
		expect(ns.alarmOf("d1")).toBe(T0 + POLL_MS)
		clock += POLL_MS
		await ns.runAlarmsOnce()
		expect(metaCalls).toHaveLength(2)
		expect(ns.alarmOf("d1")).toBe(clock + POLL_MS)
	})

	it("sets no alarm when idle and clears a stale one", async () => {
		await seed("d1")
		metaBody = () => Response.json({ activeInstances: 1, nextTimerAt: null })
		await refresh("d1")
		expect(ns.alarmOf("d1")).not.toBeNull()
		metaBody = () => Response.json({ activeInstances: 0, nextTimerAt: null })
		clock += POLL_MS
		await ns.runAlarmsOnce()
		expect(ns.alarmOf("d1")).toBeNull()
		expect(await row("d1")).toMatchObject({ active_instances: 0, next_timer_at: null })
	})

	it("ignores deployments that are not serving", async () => {
		await seed("d1")
		await updateDeployment(env.DB, "d1", { status: "stopped" }, T0)
		await refresh("d1")
		expect(metaCalls).toHaveLength(0)
		expect(ns.alarmOf("d1")).toBeNull()
	})
})

describe("Waker failures", () => {
	it("backs off exponentially on a meta failure and recovers", async () => {
		await seed("d1")
		metaBody = () => new Response("boom", { status: 500 })
		await refresh("d1")
		expect(ns.alarmOf("d1")).toBe(T0 + BACKOFF_BASE_MS)
		clock += BACKOFF_BASE_MS
		await ns.runAlarmsOnce()
		expect(ns.alarmOf("d1")).toBe(clock + BACKOFF_BASE_MS * 2)
		metaBody = () => {
			throw new TypeError("connection refused")
		}
		clock += BACKOFF_BASE_MS * 2
		await ns.runAlarmsOnce()
		expect(ns.alarmOf("d1")).toBe(clock + BACKOFF_BASE_MS * 4)
		// the deployment keeps its last known counters and stays active
		expect((await row("d1"))?.status).toBe("active")

		metaBody = () => Response.json({ activeInstances: 0, nextTimerAt: null })
		clock += BACKOFF_BASE_MS * 4
		await ns.runAlarmsOnce()
		expect(ns.alarmOf("d1")).toBeNull()
		metaBody = () => new Response("boom", { status: 500 })
		await refresh("d1")
		expect(ns.alarmOf("d1")).toBe(clock + BACKOFF_BASE_MS)
	})

	it("treats a malformed meta body as a failure", async () => {
		await seed("d1")
		metaBody = () => Response.json({ hello: 1 })
		await refresh("d1")
		expect(ns.alarmOf("d1")).toBe(T0 + BACKOFF_BASE_MS)
	})
})

describe("Waker reaping", () => {
	it("stops a drained deployment after the grace period and keeps its machine", async () => {
		const { app, machine } = await seed("d1", "draining")
		const v0 = await version()
		await refresh("d1")
		expect(await row("d1")).toMatchObject({ status: "draining" })
		expect(ns.alarmOf("d1")).toBe(T0 + DRAIN_GRACE_MS)
		clock += DRAIN_GRACE_MS
		await ns.runAlarmsOnce()
		expect(await row("d1")).toMatchObject({ status: "stopped", machine_state: "stopped" })
		expect(fly.callsTo("stopMachine")[0]?.args).toEqual([app, machine])
		expect(fly.callsTo("destroyMachine")).toHaveLength(0)
		expect(fly.machines.get(machine)?.state).toBe("stopped")
		expect(ns.alarmOf("d1")).toBeNull()
		expect(await version()).toBeGreaterThan(v0 as number)
	})

	it("keeps a draining deployment that still has instances and polls it", async () => {
		await seed("d1", "draining")
		metaBody = () => Response.json({ activeInstances: 2, nextTimerAt: null })
		clock += DRAIN_GRACE_MS * 2
		await refresh("d1")
		expect((await row("d1"))?.status).toBe("draining")
		expect(fly.callsTo("stopMachine")).toHaveLength(0)
		expect(ns.alarmOf("d1")).toBe(clock + POLL_MS)
		// the last instance finishes; it has been draining longer than the grace period, so it is reaped at once
		metaBody = () => Response.json({ activeInstances: 0, nextTimerAt: null })
		clock += POLL_MS
		await ns.runAlarmsOnce()
		expect((await row("d1"))?.status).toBe("stopped")
	})

	it("retries with backoff when stopping fails", async () => {
		await seed("d1", "draining")
		await refresh("d1")
		clock += DRAIN_GRACE_MS
		fly.failNext("stopMachine")
		await ns.runAlarmsOnce()
		expect((await row("d1"))?.status).toBe("draining")
		expect(ns.alarmOf("d1")).toBe(clock + BACKOFF_BASE_MS)
		clock += BACKOFF_BASE_MS
		await ns.runAlarmsOnce()
		expect((await row("d1"))?.status).toBe("stopped")
	})

	it("does not reap a deployment that became active again (rollback)", async () => {
		await seed("d1", "draining")
		await refresh("d1")
		await updateDeployment(env.DB, "d1", { status: "active" }, clock)
		clock += DRAIN_GRACE_MS
		await ns.runAlarmsOnce()
		expect((await row("d1"))?.status).toBe("active")
		expect(fly.callsTo("stopMachine")).toHaveLength(0)
	})
})

describe("Waker poke", () => {
	it("schedules a refresh now when none is pending", async () => {
		await seed("d1")
		await poke("d1")
		expect(ns.alarmOf("d1")).toBe(T0)
	})

	it("debounces to one refresh per window and never delays an earlier alarm", async () => {
		await seed("d1")
		await refresh("d1") // idle: no alarm, lastRefresh = T0
		clock += 1_000
		await poke("d1")
		expect(ns.alarmOf("d1")).toBe(T0 + POKE_MIN_MS)
		const earlier = clock + 500
		await ns
			.get(ns.idFromName("d1"))
			.fetch("https://waker/poke", { method: "POST", body: JSON.stringify({ id: "d1" }) })
		expect(ns.alarmOf("d1")).toBeLessThanOrEqual(T0 + POKE_MIN_MS)
		expect(earlier).toBeLessThan(T0 + POKE_MIN_MS)
	})

	it("pulls a distant timer alarm forward", async () => {
		await seed("d1")
		metaBody = () => Response.json({ activeInstances: 1, nextTimerAt: T0 + 3_600_000 })
		await refresh("d1")
		expect(ns.alarmOf("d1")).toBe(T0 + 3_600_000)
		clock += POKE_MIN_MS
		await poke("d1")
		expect(ns.alarmOf("d1")).toBe(clock)
	})

	it("is triggered by C8 proxy traffic for the env's serving deployments only", async () => {
		await seed("d1")
		await seed("d2", "draining", 2)
		await seed("d3", "active", 3)
		await updateDeployment(env.DB, "d3", { status: "stopped" }, T0)
		const app = createApp({ ...deps })
		const res = await app.fetch(
			new Request("http://cloud.test/c8/default/v2/topology", { headers: asBootstrap }),
			env,
		)
		expect(res.status).toBe(200)
		await new Promise((r) => setTimeout(r, 0))
		expect(ns.alarmOf("d1")).toBe(T0)
		expect(ns.alarmOf("d2")).toBe(T0)
		expect(ns.alarmOf("d3")).toBeNull()
	})
})
