import { describe, expect, it } from "vitest"
import { FakeFly, FlyApiError, createFlyApi, vmGuest } from "../src/fly/index.js"

interface Rec {
	method: string
	url: string
	headers: Record<string, string>
	body: unknown
}

function setup(responses: { status: number; body?: unknown }[]) {
	const recs: Rec[] = []
	const queue = [...responses]
	const fetchFn = (async (url: string, init: RequestInit) => {
		recs.push({
			method: init.method ?? "GET",
			url,
			headers: init.headers as Record<string, string>,
			body: init.body ? JSON.parse(init.body as string) : undefined,
		})
		const r = queue.shift() ?? { status: 200, body: {} }
		const text = typeof r.body === "string" ? r.body : JSON.stringify(r.body ?? {})
		return new Response(text, { status: r.status })
	}) as unknown as typeof fetch
	const sleeps: number[] = []
	const api = createFlyApi({
		token: "tok",
		org: "acme",
		fetch: fetchFn,
		sleep: async (ms) => {
			sleeps.push(ms)
		},
	})
	return { api, recs, sleeps }
}

const BASE = "https://api.machines.dev/v1"
const AUTH = { Authorization: "Bearer tok" }

describe("createFlyApi", () => {
	it("createApp posts app_name and org_slug", async () => {
		const { api, recs } = setup([{ status: 201 }])
		await api.createApp("a1")
		expect(recs[0]).toMatchObject({
			method: "POST",
			url: `${BASE}/apps`,
			body: { app_name: "a1", org_slug: "acme" },
		})
		expect(recs[0]?.headers).toMatchObject({ ...AUTH, "Content-Type": "application/json" })
	})

	it("createApp treats already-exists as success but not other 422s", async () => {
		const ok = setup([{ status: 422, body: "Name has already been taken" }])
		await expect(ok.api.createApp("a1")).resolves.toBeUndefined()
		const bad = setup([{ status: 422, body: "invalid name" }])
		await expect(bad.api.createApp("A!")).rejects.toMatchObject({ status: 422 })
	})

	it("deleteApp treats 404 as success", async () => {
		const { api, recs } = setup([{ status: 404, body: "nope" }])
		await api.deleteApp("a1")
		expect(recs[0]).toMatchObject({ method: "DELETE", url: `${BASE}/apps/a1` })
		const bad = setup([{ status: 403, body: "no" }])
		await expect(bad.api.deleteApp("a1")).rejects.toBeInstanceOf(FlyApiError)
	})

	it("allocates a flycast ip through GraphQL", async () => {
		const { api, recs } = setup([
			{ status: 200, body: { data: { allocateIpAddress: { ipAddress: { address: "fdaa::7" } } } } },
		])
		expect(await api.allocateFlycastIp("a1")).toBe("fdaa::7")
		expect(recs[0]?.url).toBe("https://api.fly.io/graphql")
		expect(recs[0]?.method).toBe("POST")
		expect(recs[0]?.headers).toMatchObject(AUTH)
		expect(recs[0]?.body).toMatchObject({
			variables: { input: { appId: "a1", type: "private_v6" } },
		})
	})

	it("maps GraphQL errors to FlyApiError", async () => {
		const { api } = setup([{ status: 200, body: { errors: [{ message: "no quota" }] } }])
		const err = await api.allocateFlycastIp("a1").catch((e) => e)
		expect(err).toBeInstanceOf(FlyApiError)
		expect(err.body).toContain("no quota")
	})

	it("volumes", async () => {
		const vol = { id: "vol_1", name: "data", region: "ams", size_gb: 3 }
		const { api, recs } = setup([{ status: 200, body: vol }, { status: 200 }])
		expect(await api.createVolume("a1", { name: "data", region: "ams", sizeGb: 3 })).toEqual(vol)
		await api.deleteVolume("a1", "vol_1")
		expect(recs[0]).toMatchObject({
			method: "POST",
			url: `${BASE}/apps/a1/volumes`,
			body: { name: "data", region: "ams", size_gb: 3 },
		})
		expect(recs[1]).toMatchObject({ method: "DELETE", url: `${BASE}/apps/a1/volumes/vol_1` })
	})

	it("machine lifecycle calls", async () => {
		const machine = { id: "m1", name: "n", state: "started", region: "ams", config: { image: "i" } }
		const { api, recs } = setup([
			{ status: 200, body: machine },
			{ status: 200, body: machine },
			{ status: 200, body: machine },
			{ status: 200 },
			{ status: 200 },
			{ status: 200 },
			{ status: 200 },
			{ status: 200 },
			{ status: 200 },
		])
		const config = { image: "i", env: { A: "1" } }
		expect(await api.createMachine("a1", { name: "n", region: "ams", config })).toEqual(machine)
		await api.getMachine("a1", "m1")
		await api.updateMachine("a1", "m1", config)
		await api.startMachine("a1", "m1")
		await api.stopMachine("a1", "m1")
		await api.destroyMachine("a1", "m1")
		await api.destroyMachine("a1", "m1", { force: true })
		await api.waitMachine("a1", "m1", "started")
		await api.waitMachine("a1", "m1", "stopped", { timeoutSec: 5 })
		const m = `${BASE}/apps/a1/machines`
		expect(recs.map((r) => [r.method, r.url])).toEqual([
			["POST", m],
			["GET", `${m}/m1`],
			["POST", `${m}/m1`],
			["POST", `${m}/m1/start`],
			["POST", `${m}/m1/stop`],
			["DELETE", `${m}/m1`],
			["DELETE", `${m}/m1?force=true`],
			["GET", `${m}/m1/wait?state=started&timeout=60`],
			["GET", `${m}/m1/wait?state=stopped&timeout=5`],
		])
		expect(recs[0]?.body).toEqual({ name: "n", region: "ams", config })
		expect(recs[2]?.body).toEqual({ config })
		for (const r of recs) expect(r.headers).toMatchObject(AUTH)
	})

	it("retries 503 then succeeds, and gives up after retries", async () => {
		const { api, recs, sleeps } = setup([{ status: 503 }, { status: 429 }, { status: 200 }])
		await api.startMachine("a1", "m1")
		expect(recs).toHaveLength(3)
		expect(sleeps).toHaveLength(2)

		const bad = setup([{ status: 503 }, { status: 503 }, { status: 503, body: "down" }])
		await expect(bad.api.startMachine("a1", "m1")).rejects.toMatchObject({ status: 503 })
		expect(bad.recs).toHaveLength(3)
	})

	it("does not retry 4xx and maps error fields", async () => {
		const { api, recs } = setup([{ status: 404, body: "missing" }])
		const err = await api.getMachine("a1", "zz").catch((e) => e)
		expect(err).toBeInstanceOf(FlyApiError)
		expect(err).toMatchObject({
			status: 404,
			method: "GET",
			path: "/apps/a1/machines/zz",
			body: "missing",
		})
		expect(recs).toHaveLength(1)
	})
})

describe("vmGuest", () => {
	it("maps presets and rejects unknown", () => {
		expect(vmGuest("shared-cpu-1x")).toEqual({ cpu_kind: "shared", cpus: 1, memory_mb: 256 })
		expect(vmGuest("performance-4x").cpus).toBe(4)
		expect(() => vmGuest("huge")).toThrow()
		expect(() => vmGuest("toString")).toThrow()
	})
})

describe("FakeFly", () => {
	const config = { image: "i" }

	it("assigns deterministic ids and tracks state", async () => {
		const f = new FakeFly()
		await f.createApp("a")
		await f.createApp("a")
		expect(await f.allocateFlycastIp("a")).toBe("fdaa::1")
		expect(await f.allocateFlycastIp("a")).toBe("fdaa::2")
		expect((await f.createVolume("a", { name: "d", region: "ams", sizeGb: 1 })).id).toBe("vol1")
		const m = await f.createMachine("a", { region: "ams", config })
		expect(m).toMatchObject({ id: "m1", state: "started" })
		await f.waitMachine("a", "m1", "started")
		await f.stopMachine("a", "m1")
		expect((await f.getMachine("a", "m1")).state).toBe("stopped")
		await f.startMachine("a", "m1")
		expect((await f.getMachine("a", "m1")).state).toBe("started")
		await f.destroyMachine("a", "m1", { force: true })
		await f.waitMachine("a", "m1", "destroyed")
		await f.deleteVolume("a", "vol1")
		expect(f.callsTo("createMachine")).toHaveLength(1)
	})

	it("waitMachine throws 408 on mismatch", async () => {
		const f = new FakeFly()
		await f.createMachine("a", { region: "ams", config })
		await expect(f.waitMachine("a", "m1", "stopped")).rejects.toMatchObject({ status: 408 })
	})

	it("failNext fails once, then recovers", async () => {
		const f = new FakeFly()
		f.failNext("createApp")
		await expect(f.createApp("a")).rejects.toBeInstanceOf(FlyApiError)
		await f.createApp("a")
		expect(f.apps.has("a")).toBe(true)
		f.failNext("startMachine", new Error("boom"))
		await f.createMachine("a", { region: "ams", config })
		await expect(f.startMachine("a", "m1")).rejects.toThrow("boom")
	})

	it("onCreateMachine can keep a machine from starting", async () => {
		const f = new FakeFly()
		f.onCreateMachine = (m) => {
			m.state = "created"
		}
		const m = await f.createMachine("a", { region: "ams", config })
		expect(m.state).toBe("created")
		await expect(f.waitMachine("a", m.id, "started")).rejects.toMatchObject({ status: 408 })
		f.setMachineState(m.id, "started")
		await f.waitMachine("a", m.id, "started")
	})

	it("updateMachine replaces config; deleteApp cleans up", async () => {
		const f = new FakeFly()
		await f.createApp("a")
		await f.createMachine("a", { region: "ams", config })
		const u = await f.updateMachine("a", "m1", { image: "j" })
		expect(u.config.image).toBe("j")
		await f.deleteApp("a")
		expect(f.machines.size).toBe(0)
		await expect(f.getMachine("a", "m1")).rejects.toMatchObject({ status: 404 })
	})
})
