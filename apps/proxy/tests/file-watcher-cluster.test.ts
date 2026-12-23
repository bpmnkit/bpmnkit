import { mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { getActiveProfile } from "@bpmnkit/profiles"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { scanAndApply } from "../src/triggers/file-watcher.js"

vi.mock("@bpmnkit/profiles", async (original) => ({
	...(await original<typeof import("@bpmnkit/profiles")>()),
	getActiveProfile: vi.fn(),
}))

const WITH_TRIGGER = "http://localhost:1111"
const WITHOUT = "http://localhost:2222"

let dir: string
let started: string[]
let deployed: boolean
let searchStatus: number

function activate(baseUrl: string): void {
	vi.mocked(getActiveProfile).mockReturnValue({
		name: "p",
		config: { baseUrl, auth: { type: "none" } },
	} as never)
}

async function drop(name: string): Promise<void> {
	started = []
	writeFileSync(join(dir, name), "x")
	await new Promise((r) => setTimeout(r, 300))
}

beforeEach(() => {
	dir = mkdtempSync(join(tmpdir(), "file-watch-"))
	deployed = true
	searchStatus = 200
	vi.spyOn(console, "log").mockImplementation(() => {})
	vi.stubGlobal(
		"fetch",
		vi.fn(async (url: string) => {
			if (url.endsWith("/process-definitions/search")) {
				const has = deployed && url.startsWith(WITH_TRIGGER)
				const items = has ? [{ processDefinitionId: "p", processDefinitionKey: "1" }] : []
				return Response.json({ items }, { status: searchStatus })
			}
			if (url.endsWith("/xml")) {
				return new Response(
					`<serviceTask id="t"><zeebe:taskDefinition type="io.bpmnkit:trigger:file-watch:1"/><zeebe:header key="watchPath" value="${dir}"/></serviceTask>`,
				)
			}
			started.push(new URL(url).origin)
			return Response.json({ processInstanceKey: "1" })
		}),
	)
	activate(WITH_TRIGGER)
})

afterEach(async () => {
	deployed = false
	searchStatus = 200
	await scanAndApply()
	vi.unstubAllGlobals()
	vi.restoreAllMocks()
	rmSync(dir, { recursive: true, force: true })
})

describe("file watchers and the cluster they belong to", () => {
	it("send files to the cluster the trigger is deployed to", async () => {
		await scanAndApply()
		await drop("a.txt")
		expect(started.length).toBeGreaterThan(0)
		expect(new Set(started)).toEqual(new Set([WITH_TRIGGER]))
	})

	it("send nothing to another cluster, before or after the next scan", async () => {
		await scanAndApply()
		activate(WITHOUT)
		await drop("a.txt")
		expect(started).toEqual([])
		await scanAndApply()
		activate(WITH_TRIGGER)
		await drop("b.txt")
		expect(started).toEqual([])
	})

	it("stop when the trigger is no longer deployed, but not when the search fails", async () => {
		await scanAndApply()
		searchStatus = 503
		await scanAndApply()
		await drop("a.txt")
		expect(started.length).toBeGreaterThan(0)
		searchStatus = 200
		deployed = false
		await scanAndApply()
		await drop("b.txt")
		expect(started).toEqual([])
	})
})
