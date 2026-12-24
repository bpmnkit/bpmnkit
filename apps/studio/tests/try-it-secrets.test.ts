import { afterEach, describe, expect, it, vi } from "vitest"

const resolve = vi.fn(async (_name: string) => "value")
vi.mock("../src/stores/secrets.js", () => ({ proxySecretResolver: { resolve } }))

const { getJobResults, handleHttpJob } = await import("../src/api/wasm-adapter.js")

let key = 0

async function run(vars: Record<string, unknown>, headers: Record<string, unknown>, trying = true) {
	key += 1
	const fetch = vi.fn(async (_url: string) => new Response("{}"))
	vi.stubGlobal("fetch", fetch)
	const engine = { complete_job: vi.fn(), fail_job: vi.fn() }
	const job = {
		key,
		job_type: "io.camunda:http-json:1",
		state: "ACTIVATABLE",
		process_instance_key: 1,
		element_instance_key: 2,
		element_id: "call",
		custom_headers: headers,
	}
	await handleHttpJob(
		engine as never,
		job,
		Object.entries(vars).map(([name, value]) => ({
			name,
			value,
			scope_key: 2,
			process_instance_key: 1,
		})),
		trying,
	)
	return { fetch, result: getJobResults().find((r) => r.jobKey === key) }
}

const URL = "https://api.example.com/items"
const REF = "{{secrets.TOKEN}}"

describe("Try it with secret placeholders", () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		resolve.mockClear()
	})

	it.each([
		["the URL", { url: `${URL}?k=${REF}` }, {}],
		["a header", { url: URL, headers: { "x-key": REF } }, {}],
		["a connector header", { url: URL }, { "x-key": REF }],
		["a bearer token", { url: URL, authentication: { type: "bearer", token: REF } }, {}],
		["a query parameter", { url: URL, queryParameters: { k: REF } }, {}],
		["the body", { url: URL, body: { nested: [REF] } }, {}],
	])("simulates a GET with one in %s", async (_where, vars, headers) => {
		const { fetch, result } = await run(vars, headers)
		expect(fetch).not.toHaveBeenCalled()
		expect(resolve).not.toHaveBeenCalled()
		expect(result).toMatchObject({ kind: "simulated", note: expect.stringContaining("secret") })
	})

	it("sends a GET without one", async () => {
		const { fetch } = await run({ url: URL }, {})
		expect(fetch).toHaveBeenCalledOnce()
	})
})

describe("a normal in-browser run with secret placeholders", () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		resolve.mockClear()
	})

	it.each([
		["GET", "the URL", { url: `${URL}?k=${REF}` }, {}],
		["GET", "a header", { url: URL, headers: { "x-key": REF } }, {}],
		["GET", "a connector header", { url: URL }, { "x-key": REF }],
		["GET", "a bearer token", { url: URL, authentication: { type: "bearer", token: REF } }, {}],
		["POST", "the URL", { url: `${URL}?k=${REF}` }, {}],
		["POST", "a header", { url: URL, headers: { "x-key": REF } }, {}],
		["POST", "the body", { url: URL, body: { nested: [REF] } }, {}],
	])("simulates a %s with one in %s", async (method, _where, vars, headers) => {
		const { fetch, result } = await run({ method, ...vars }, headers, false)
		expect(fetch).not.toHaveBeenCalled()
		expect(resolve).not.toHaveBeenCalled()
		expect(result).toMatchObject({
			kind: "simulated",
			note: `${method} not sent: a run in the browser does not use secrets`,
		})
	})

	it.each(["GET", "POST"])("sends a %s without one", async (method) => {
		const { fetch, result } = await run({ method, url: URL, body: { a: 1 } }, {}, false)
		expect(fetch).toHaveBeenCalledOnce()
		expect(fetch).toHaveBeenCalledWith(URL, expect.objectContaining({ method }))
		expect(result).toMatchObject({ kind: "rest-ok" })
	})
})
