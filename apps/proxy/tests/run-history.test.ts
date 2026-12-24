import { chmodSync, mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs"
import type http from "node:http"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest"
import { close, listening, send } from "./helpers/http.js"

let home: string
let server: http.Server

beforeAll(async () => {
	vi.spyOn(console, "log").mockImplementation(() => {})
	home = mkdtempSync(join(tmpdir(), "run-history-"))
	// The database path is fixed when the module loads.
	vi.stubEnv("HOME", home)
	const { createProxyServer } = await import("../src/index.js")
	server = await listening(createProxyServer())
})
afterAll(async () => {
	vi.unstubAllEnvs()
	vi.restoreAllMocks()
	await close(server)
	rmSync(home, { recursive: true, force: true })
})

describe("run history database", () => {
	it("is readable by its owner only, also when an earlier release created it", async () => {
		mkdirSync(join(home, ".bpmnkit"))
		const file = join(home, ".bpmnkit", "run-history.db")
		writeFileSync(file, "")
		chmodSync(file, 0o644)
		expect((await send(server, "GET", "/run-history")).status).toBe(200)
		// Windows has no file modes to read.
		const ownerOnly = process.platform === "win32" ? 0o666 : 0o600
		for (const suffix of ["", "-wal", "-shm"]) {
			expect(statSync(file + suffix).mode & 0o777, suffix).toBe(ownerOnly)
		}
	})
})
