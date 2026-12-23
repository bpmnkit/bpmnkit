import type http from "node:http"
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest"
import { createProxyServer } from "../src/index.js"
import { close, listening, send } from "./helpers/http.js"

const JSON_TYPE = { "content-type": "application/json" }
const KEY = JSON.stringify({ key: Buffer.alloc(32).toString("base64") })

let server: http.Server

beforeAll(async () => {
	vi.spyOn(console, "log").mockImplementation(() => {})
	server = await listening(createProxyServer())
})
afterEach(() => {
	vi.unstubAllEnvs()
})
afterAll(async () => {
	vi.restoreAllMocks()
	await close(server)
})

describe("secrets for clients", () => {
	async function check(): Promise<unknown> {
		const names = JSON.stringify({ names: ["LISTED", "OTHER", ""] })
		return JSON.parse((await send(server, "POST", "/secrets/check", JSON_TYPE, names)).body)
	}

	it("serves only the names in BPMNKIT_SECRETS", async () => {
		vi.stubEnv("LISTED", "a")
		vi.stubEnv("OTHER", "b")
		vi.stubEnv("BPMNKIT_SECRETS", "UNSET, LISTED")
		expect(await check()).toEqual({ LISTED: true, OTHER: false, "": false })
		expect((await send(server, "POST", "/secrets/LISTED", JSON_TYPE, KEY)).status).toBe(200)
		const refused = await send(server, "POST", "/secrets/OTHER", JSON_TYPE, KEY)
		expect(refused.status).toBe(404)
		expect(refused.body).toContain("BPMNKIT_SECRETS")
	})

	it("serves none by default", async () => {
		vi.stubEnv("LISTED", "a")
		vi.stubEnv("BPMNKIT_SECRETS", undefined)
		expect(await check()).toEqual({ LISTED: false, OTHER: false, "": false })
	})
})
