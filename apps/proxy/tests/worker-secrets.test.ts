import http from "node:http"
import type { AddressInfo } from "node:net"
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest"
import * as claude from "../src/adapters/claude.js"
import { type WorkerJob, dispatchJob, interpolate } from "../src/worker.js"
import { handleSend } from "../src/workers/email.js"
import { handleRead } from "../src/workers/fs.js"
import { handle as httpHandle } from "../src/workers/http.js"
import { handle as jsHandle } from "../src/workers/js.js"
import { handle as llmHandle } from "../src/workers/llm.js"
import { close, listening } from "./helpers/http.js"

const sendMail = vi.hoisted(() => vi.fn())
const createTransport = vi.hoisted(() => vi.fn(() => ({ sendMail })))
vi.mock("nodemailer", () => ({ createTransport }))
vi.mock("../src/adapters/claude.js", () => ({
	available: vi.fn(async () => true),
	stream: vi.fn(async () => {}),
}))
vi.mock("../src/routes/run-history.js", () => ({
	onJobStart: vi.fn(),
	onJobComplete: vi.fn(),
	onJobFail: vi.fn(),
}))

const SECRET = "top secret/value"

function job(
	variables: Record<string, unknown>,
	customHeaders: Record<string, string> = {},
): WorkerJob {
	return {
		jobKey: "k",
		type: "t",
		processInstanceKey: "pi",
		elementInstanceKey: "el",
		variables,
		customHeaders,
	}
}

let server: http.Server
let base: string
let received: Array<{ url: string; body: string }> = []
let printed = ""

beforeAll(async () => {
	server = await listening(
		http.createServer((req, res) => {
			let body = ""
			req.on("data", (c) => {
				body += c
			})
			req.on("end", () => {
				received.push({ url: req.url ?? "", body })
				res.writeHead(req.url?.startsWith("/fail") ? 500 : 200)
				res.end("<title>T</title>ok")
			})
		}),
	)
	base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`
})
afterAll(() => close(server))

beforeEach(() => {
	received = []
	printed = ""
	vi.stubEnv("WORKER_TEST_SECRET", SECRET)
	for (const level of ["log", "warn", "error"] as const) {
		vi.spyOn(console, level).mockImplementation((...args: unknown[]) => {
			printed += `${args.join(" ")}\n`
		})
	}
})
afterEach(() => {
	vi.unstubAllEnvs()
	vi.mocked(console.log).mockRestore()
	vi.mocked(console.warn).mockRestore()
	vi.mocked(console.error).mockRestore()
})

function expectNoSecret(text: string): void {
	expect(text).not.toContain(SECRET)
	expect(text).not.toContain(encodeURI(SECRET))
	expect(text).not.toContain(encodeURIComponent(SECRET))
}

describe("secrets in worker templates", () => {
	it("a prompt variable resolves variables but not secrets", async () => {
		await llmHandle(job({ prompt: "{{a}} {{secrets.WORKER_TEST_SECRET}}", a: "hi" }))
		expect(vi.mocked(claude.stream).mock.lastCall?.[0][0]?.content).toBe(
			"hi {{secrets.WORKER_TEST_SECRET}}",
		)
	})

	it("a prompt header still resolves secrets, in a single pass", async () => {
		await llmHandle(
			job(
				{ a: "{{secrets.WORKER_TEST_SECRET}}" },
				{ prompt: "{{a}} {{secrets.WORKER_TEST_SECRET}}" },
			),
		)
		expect(vi.mocked(claude.stream).mock.lastCall?.[0][0]?.content).toBe(
			`{{secrets.WORKER_TEST_SECRET}} ${SECRET}`,
		)
	})

	it("a path variable does not resolve secrets, a path header does", async () => {
		await expect(handleRead(job({ path: "/nope/{{secrets.WORKER_TEST_SECRET}}" }))).rejects.toThrow(
			"/nope/{{secrets.WORKER_TEST_SECRET}}",
		)
		await expect(
			handleRead(job({}, { path: "/nope/{{secrets.WORKER_TEST_SECRET}}" })),
		).rejects.toThrow(`/nope/${SECRET}`)
		expectNoSecret(printed)
	})

	it("the default sender is not interpolated a second time", async () => {
		await handleSend(job({ user: "{{secrets.WORKER_TEST_SECRET}}" }, { smtpUser: "{{user}}" }))
		expect(sendMail.mock.lastCall?.[0].from).toBe("{{secrets.WORKER_TEST_SECRET}}")
	})

	it("interpolate leaves secrets alone when told to", () => {
		expect(interpolate("{{a}}{{secrets.WORKER_TEST_SECRET}}", { a: 1 }, { secrets: false })).toBe(
			"1{{secrets.WORKER_TEST_SECRET}}",
		)
	})
})

describe("secrets in http worker output", () => {
	it("sends the secret but reports the template form", async () => {
		const url = `${base}/ok?q={{q}}&k={{secrets.WORKER_TEST_SECRET}}`
		const result = await httpHandle(job({ q: "x" }, { url }))
		expect(received[0]?.url).toContain("secret")
		expect(result.url).toBe(`${base}/ok?q=x&k={{secrets.WORKER_TEST_SECRET}}`)
		expectNoSecret(printed)
	})

	it("reports the resolved url when no secret is used", async () => {
		const result = await httpHandle(job({ q: "x" }, { url: `${base}/ok?q={{q}}` }))
		expect(result).toMatchObject({ url: `${base}/ok?q=x`, title: "T", statusCode: 200 })
	})

	it("keeps the secret out of the error", async () => {
		const url = `${base}/fail?k={{secrets.WORKER_TEST_SECRET}}`
		await expect(httpHandle(job({}, { url }))).rejects.toThrow(`HTTP 500 from ${url}`)
	})
})

describe("dispatchJob", () => {
	it("redacts resolved secrets from the failure it reports and prints", async () => {
		const failing = job({}, { any: "{{secrets.WORKER_TEST_SECRET}}" })
		await dispatchJob(base, "", failing, async () => {
			throw new Error(`bad ${SECRET} and ${encodeURIComponent(SECRET)}`)
		})
		expect(JSON.parse(received[0]?.body ?? "")).toEqual({
			retries: 0,
			errorMessage: "bad {{secrets.WORKER_TEST_SECRET}} and {{secrets.WORKER_TEST_SECRET}}",
		})
		expect(printed).toContain("failed: bad")
		expectNoSecret(printed)
	})

	it("does not fail a finished job when the completion times out", async () => {
		const calls: string[] = []
		vi.stubGlobal("fetch", async (url: string) => {
			calls.push(new URL(url).pathname)
			throw new DOMException("timed out", "TimeoutError")
		})
		try {
			await dispatchJob(base, "", job({}), async () => ({}))
		} finally {
			vi.unstubAllGlobals()
		}
		expect(calls).toHaveLength(1)
		expect(calls[0]).toMatch(/completion$/)
	})
})

describe("js worker", () => {
	const run = (expression: string, variables: Record<string, unknown> = {}) =>
		jsHandle(job(variables, { expression }))

	it("returns what JSON keeps of the result", async () => {
		expect(await run("variables.items.filter(x => x > 1).length", { items: [1, 2, 3] })).toEqual({
			result: 2,
		})
		expect((await run("({ a: [1, { b: null }], c: undefined, d: () => 1 })")).result).toEqual({
			a: [1, { b: null }],
		})
		expect((await run("new Date(0)")).result).toBe("1970-01-01T00:00:00.000Z")
		expect((await run("0 / 0")).result).toBeNull()
		for (const e of ["undefined", "() => 1"]) {
			expect(JSON.stringify(await run(e)), e).toBe("{}")
		}
	})

	it("sees no host objects", async () => {
		expect((await run("variables.constructor.constructor('return typeof process')()")).result).toBe(
			"undefined",
		)
	})

	it("reports errors thrown by the expression", async () => {
		await expect(run("missing.x")).rejects.toThrow(/missing is not defined/)
	})

	it("stops an expression that never ends", async () => {
		await expect(run("(() => { while (true) {} })()")).rejects.toThrow(/timed out/)
	}, 20_000)
})
