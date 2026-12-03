import { beforeEach, describe, expect, it, vi } from "vitest"
import {
	c8BaseUrl,
	compileDiagnostics,
	createCloudApi,
	hasBlockingDiagnostic,
	parseCloudProfile,
	startInstanceBody,
	startMockWorker,
} from "../src/api/cloud.js"
import { cloudDeps, useCloudStore } from "../src/stores/cloud.js"

const json = (b: unknown, status = 200) =>
	new Response(JSON.stringify(b), { status, headers: { "content-type": "application/json" } })
const sse = (frames: string) =>
	new Response(
		new ReadableStream({
			start(c) {
				c.enqueue(new TextEncoder().encode(frames))
				c.close()
			},
		}),
	)
const cfg = { endpoint: "https://cp.test/", token: "tok", env: "default" }

describe("cloud api", () => {
	it("sends bearer auth and parses ProblemDetail errors", async () => {
		const f = vi.fn().mockResolvedValue(json({ detail: "nope" }, 403))
		await expect(createCloudApi(cfg, f).whoami()).rejects.toThrow("nope")
		expect(f.mock.calls[0]?.[0]).toBe("https://cp.test/whoami")
		expect(f.mock.calls[0]?.[1].headers.authorization).toBe("Bearer tok")
	})

	it("posts multipart builds and parses SSE with replay header", async () => {
		const f = vi
			.fn()
			.mockResolvedValueOnce(json({ id: "b1", status: "queued" }, 201))
			.mockResolvedValueOnce(
				sse(
					'id: 1\nevent: log\ndata: {"t":1,"stream":"out","line":"hi"}\n\nid: 2\nevent: status\ndata: {"status":"succeeded"}\n\n',
				),
			)
		const api = createCloudApi(cfg, f)
		await api.createBuild({ bpmn: "<x/>" })
		const body = f.mock.calls[0]?.[1].body as FormData
		expect(body.get("profile")).toBe("cloud")
		expect(body.get("bpmn")).toBeInstanceOf(Blob)
		const evs = []
		for await (const e of api.streamBuild("b1", "0")) evs.push(e)
		expect(f.mock.calls[1]?.[1].headers["last-event-id"]).toBe("0")
		expect(evs.map((e) => e.type)).toEqual(["log", "status"])
	})

	it("profile helpers and C8 base url", () => {
		expect(parseCloudProfile("cloud:prod")).toBe("prod")
		expect(parseCloudProfile("reebe-wasm")).toBeNull()
		expect(c8BaseUrl(cfg)).toBe("https://cp.test/c8/default/v2")
	})

	it("diagnostics fall back when compile-wasm is missing, and block on errors", async () => {
		const missing = await compileDiagnostics("<x/>", () => Promise.reject(new Error("x")))
		expect(missing.available).toBe(false)
		const ok = await compileDiagnostics("<x/>", async () => ({
			diagnostics: () => [{ severity: "error" as const, message: "unsupported" }],
		}))
		expect(hasBlockingDiagnostic(ok)).toBe(true)
		expect(hasBlockingDiagnostic(missing)).toBe(false)
	})

	it("mock worker activates and completes jobs", async () => {
		const done: string[] = []
		const f = vi.fn(async (url: string) =>
			url.endsWith("/jobs/activation") ? json({ jobs: [{ jobKey: "7" }] }) : json({}),
		)
		const h = startMockWorker(cfg, ["t"], {
			fetch: f,
			intervalMs: 1e6,
			onComplete: (k) => done.push(k),
		})
		await vi.waitFor(() => expect(done).toEqual(["7"]))
		h.stop()
		expect(f.mock.calls[1]?.[0]).toBe("https://cp.test/c8/default/v2/jobs/7/completion")
	})
})

describe("cloud store", () => {
	beforeEach(() => {
		useCloudStore.setState({
			builds: {},
			logs: {},
			deployments: [],
			activeBuildId: null,
			error: null,
		})
	})

	it("builds, streams logs into the store, deploys and lists", async () => {
		const stream = async function* () {
			yield { type: "log", log: { t: 1, stream: "out", line: "compiling" }, id: "1" } as const
			yield { type: "status", status: "succeeded", id: "2" } as const
		}
		const api = {
			createBuild: vi.fn().mockResolvedValue({ id: "b1", status: "queued" }),
			streamBuild: stream,
			getBuild: vi.fn().mockResolvedValue({ id: "b1", status: "succeeded", jobTypes: ["j"] }),
			deploy: vi.fn().mockResolvedValue({ id: "d1", status: "creating" }),
			listDeployments: vi.fn().mockResolvedValue([{ id: "d1", status: "active" }]),
		}
		cloudDeps.api = () => api as never
		await useCloudStore.getState().build({ bpmn: "<x/>" })
		await vi.waitFor(() => expect(useCloudStore.getState().builds.b1?.jobTypes).toEqual(["j"]))
		expect(useCloudStore.getState().logs.b1?.[0]?.line).toBe("compiling")
		await useCloudStore.getState().deploy("b1")
		expect(api.deploy).toHaveBeenCalledWith("b1")
		expect(useCloudStore.getState().deployments).toHaveLength(1)
	})

	it("surfaces API errors in state", async () => {
		cloudDeps.api = () => ({ createBuild: vi.fn().mockRejectedValue(new Error("boom")) }) as never
		expect(await useCloudStore.getState().build({ bpmn: "<x/>" })).toBeNull()
		expect(useCloudStore.getState().error).toBe("boom")
	})

	it("mock worker toggle starts and stops", () => {
		const stop = vi.fn()
		cloudDeps.worker = vi.fn(() => ({ stop })) as never
		useCloudStore.getState().setMockWorker(true, ["j"])
		expect(useCloudStore.getState().mockWorker).toBe(true)
		useCloudStore.getState().setMockWorker(false)
		expect(stop).toHaveBeenCalled()
	})
})

describe("startInstanceBody", () => {
	it("uses processDefinitionId, which the compiled apps require (regression: bpmnProcessId was sent)", () => {
		expect(startInstanceBody("order", { a: 1 })).toEqual({
			processDefinitionId: "order",
			variables: { a: 1 },
		})
	})
})
