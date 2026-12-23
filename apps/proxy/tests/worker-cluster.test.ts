import { getActiveProfile } from "@bpmnkit/profiles"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { scanAndApply } from "../src/triggers/file-watcher.js"
import { getServedCluster } from "../src/worker-cluster.js"
import { startWorkerDaemon } from "../src/worker.js"

vi.mock("@bpmnkit/profiles", async (original) => ({
	...(await original<typeof import("@bpmnkit/profiles")>()),
	getActiveProfile: vi.fn(),
}))

function activate(baseUrl: string): void {
	vi.mocked(getActiveProfile).mockReturnValue({
		name: "p",
		config: { baseUrl, auth: { type: "none" } },
	} as never)
}

beforeEach(() => {
	vi.stubEnv("BPMNKIT_WORKERS_REMOTE", "")
	vi.spyOn(console, "log").mockImplementation(() => {})
})

afterEach(() => {
	vi.useRealTimers()
	vi.unstubAllEnvs()
	vi.unstubAllGlobals()
	vi.restoreAllMocks()
})

describe("getServedCluster", () => {
	it.each([
		"http://localhost:8080/v2",
		"http://127.0.0.1:8080",
		"http://[::1]:8080/",
		"HTTP://LOCALHOST:8080",
	])("serves a cluster on this machine: %s", (url) => {
		activate(url)
		expect(getServedCluster()?.baseUrl).toBe(url.replace(/\/$/, ""))
	})

	it.each([
		"https://bru-2.zeebe.example.com/id",
		"http://192.168.1.4:8080",
		"http://localhost.example.com",
		"http://localhost@example.com",
	])("serves another machine only when allowed: %s", (url) => {
		activate(url)
		expect(getServedCluster()).toBeNull()
		vi.stubEnv("BPMNKIT_WORKERS_REMOTE", "true")
		expect(getServedCluster()?.baseUrl).toBe(url)
	})

	it("serves no profile without an engine", () => {
		vi.stubEnv("BPMNKIT_WORKERS_REMOTE", "true")
		activate("wasm://local")
		expect(getServedCluster()).toBeNull()
	})
})

describe("workers and triggers", () => {
	async function requestsFor(baseUrl: string): Promise<number> {
		vi.useFakeTimers()
		const fetchMock = vi.fn(async () => Response.json({ jobs: [], items: [] }))
		vi.stubGlobal("fetch", fetchMock)
		activate(baseUrl)
		startWorkerDaemon()
		await scanAndApply()
		await vi.advanceTimersByTimeAsync(1_100)
		vi.clearAllTimers()
		return fetchMock.mock.calls.length
	}

	it("ask a cluster on this machine for work", async () => {
		expect(await requestsFor("http://localhost:8080")).toBeGreaterThan(1)
	})

	it("send nothing to a cluster on another machine", async () => {
		expect(await requestsFor("https://cluster.example.com")).toBe(0)
	})
})
