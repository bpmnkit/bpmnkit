import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs"
import type http from "node:http"
import net, { type AddressInfo } from "node:net"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest"
import { createProxyServer } from "../src/index.js"
import { MAX_BODY_BYTES } from "../src/read-body.js"
import { close, listening, send } from "./helpers/http.js"

const getActiveProfile = vi.hoisted(() => vi.fn())
vi.mock("@bpmnkit/profiles", async (orig) => ({
	...(await orig<typeof import("@bpmnkit/profiles")>()),
	getActiveProfile,
}))

let server: http.Server
let dir: string
let errors: string[] = []
const rejections: unknown[] = []
const onRejection = (err: unknown) => rejections.push(err)

beforeAll(async () => {
	process.on("unhandledRejection", onRejection)
	vi.spyOn(console, "log").mockImplementation(() => {})
	vi.spyOn(console, "error").mockImplementation((...a: unknown[]) => {
		errors.push(a.join(" "))
	})
	dir = realpathSync(mkdtempSync(join(tmpdir(), "proxy-req-")))
	server = await listening(createProxyServer())
})
beforeEach(() => {
	errors = []
})
afterAll(async () => {
	process.off("unhandledRejection", onRejection)
	vi.restoreAllMocks()
	await close(server)
	rmSync(dir, { recursive: true, force: true })
})

async function expectStillServing(): Promise<void> {
	await new Promise((r) => setTimeout(r, 50))
	expect((await send(server, "GET", "/worker-templates")).status).toBe(200)
	expect(rejections).toEqual([])
}

describe("requests that fail", () => {
	it("answers 400 for a URL that cannot be parsed", async () => {
		expect((await send(server, "GET", "//")).status).toBe(400)
		await expectStillServing()
	})

	it("answers 500 for a webhook when the cluster is down, without details in the log", async () => {
		vi.stubEnv("WEBHOOK_TOKEN", "hook-token")
		getActiveProfile.mockReturnValue({
			name: "t",
			apiType: "c8",
			config: { baseUrl: "http://user:pw@127.0.0.1:1", auth: { type: "none" } },
			createdAt: null,
		})
		try {
			const headers = { authorization: "Bearer hook-token" }
			const reply = await send(server, "POST", "/webhooks/order", headers, "{}")
			expect(reply.status).toBe(500)
			expect(reply.body).not.toContain("pw")
			expect(errors).toHaveLength(1)
			expect(errors[0]).toContain("POST /webhooks/order")
			expect(errors[0]).not.toMatch(/pw|hook-token/)
		} finally {
			vi.unstubAllEnvs()
		}
		await expectStillServing()
	})

	it("survives a client that disconnects in the middle of a body", async () => {
		const { port } = server.address() as AddressInfo
		await new Promise<void>((resolve) => {
			const socket = net.connect(port, "127.0.0.1", () => {
				socket.write("POST /fs/write HTTP/1.1\r\nHost: localhost\r\nContent-Length: 100\r\n\r\n{")
				setTimeout(() => socket.destroy(), 50)
			})
			socket.on("close", () => resolve())
		})
		await expectStillServing()
		expect(errors).toHaveLength(1)
	})
})

describe("request body size", () => {
	it("answers 413 past the limit, on every way a body is read", async () => {
		getActiveProfile.mockReturnValue({
			name: "t",
			apiType: "c8",
			config: { baseUrl: "http://127.0.0.1:1", auth: { type: "none" } },
			createdAt: null,
		})
		const large = " ".repeat(MAX_BODY_BYTES + 1)
		for (const path of ["/fs/write", "/api/deployments", "/webhooks/order"]) {
			expect((await send(server, "POST", path, {}, large)).status, path).toBe(413)
		}
		await expectStillServing()
	})

	it("reads a body of exactly the limit", async () => {
		const body = "{}".padEnd(MAX_BODY_BYTES)
		expect((await send(server, "POST", "/secrets/check", {}, body)).status).toBe(200)
	})
})

describe("GET /fs/list", () => {
	it("reads metadata only from inside the workspace", async () => {
		const root = join(dir, "ws")
		mkdirSync(join(root, ".bpmnkit"), { recursive: true })
		mkdirSync(join(root, "sub"))
		mkdirSync(join(dir, "elsewhere"))
		const meta = JSON.stringify({ id: "m", createdAt: 1 })
		writeFileSync(join(dir, "elsewhere", "b.bpmn.meta.json"), meta)
		writeFileSync(join(root, ".bpmnkit", "c.bpmn.meta.json"), meta)
		for (const f of ["a.bpmn", "c.bpmn", "sub/b.bpmn"]) writeFileSync(join(root, f), "<x/>")
		symlinkSync(
			join(dir, "elsewhere", "b.bpmn.meta.json"),
			join(root, ".bpmnkit", "a.bpmn.meta.json"),
		)
		symlinkSync(join(dir, "elsewhere"), join(root, "sub", ".bpmnkit"))

		const reply = await send(server, "GET", `/fs/list?root=${encodeURIComponent(root)}`)
		const files = JSON.parse(reply.body) as Array<{ relativePath: string; meta: unknown }>
		const byPath = Object.fromEntries(files.map((f) => [f.relativePath, f.meta]))
		expect(byPath["a.bpmn"]).toBeNull()
		expect(byPath[join("sub", "b.bpmn")]).toBeNull()
		expect(byPath["c.bpmn"]).toMatchObject({ id: "m" })
	})
})
