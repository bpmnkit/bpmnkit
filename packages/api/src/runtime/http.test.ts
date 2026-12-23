import { afterEach, describe, expect, it, vi } from "vitest"
import { CamundaClient } from "../generated/resources.js"
import { CamundaAuthError } from "./errors.js"

afterEach(() => {
	vi.unstubAllGlobals()
})

function stubFetch(): ReturnType<typeof vi.fn> {
	const fetchMock = vi.fn(async () => Response.json({ deploymentKey: "1", deployments: [] }))
	vi.stubGlobal("fetch", fetchMock)
	return fetchMock
}

describe("HttpClient request bodies", () => {
	it("sends a deployment's files as multipart form data", async () => {
		const fetchMock = stubFetch()
		const client = new CamundaClient({
			baseUrl: "http://localhost:8080/v2",
			auth: { type: "none" },
		})
		const form = new FormData()
		form.append("resources", new Blob(["<definitions/>"]), "order.bpmn")

		await client.resource.createDeployment(form)

		const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit]
		expect(url).toBe("http://localhost:8080/v2/deployments")
		expect(init.body).toBe(form)
		// fetch sets multipart/form-data with its boundary only when no Content-Type is given
		expect(init.headers).not.toHaveProperty("Content-Type")
	})

	it("still sends JSON bodies as JSON", async () => {
		const fetchMock = stubFetch()
		const client = new CamundaClient({
			baseUrl: "http://localhost:8080/v2",
			auth: { type: "none" },
		})

		await client.processInstance.createProcessInstance({ processDefinitionId: "order" } as never)

		const [, init] = fetchMock.mock.calls[0] as [string, RequestInit]
		expect(init.body).toBe(JSON.stringify({ processDefinitionId: "order" }))
		expect(init.headers).toHaveProperty("Content-Type", "application/json")
	})
})

describe("HttpClient text responses", () => {
	const client = () =>
		new CamundaClient({ baseUrl: "http://localhost:8080/v2", auth: { type: "none" } })

	it("returns a process definition's XML as text", async () => {
		const xml = '<?xml version="1.0"?><definitions/>'
		const fetchMock = vi.fn(
			async () => new Response(xml, { headers: { "content-type": "text/xml" } }),
		)
		vi.stubGlobal("fetch", fetchMock)

		expect(await client().processDefinition.getProcessDefinitionXML("1")).toBe(xml)
		const [, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
		expect(init.headers).toHaveProperty("Accept", "text/xml")
	})

	it("returns undefined when the definition has no XML (204)", async () => {
		vi.stubGlobal(
			"fetch",
			vi.fn(async () => new Response(null, { status: 204 })),
		)

		expect(await client().processDefinition.getProcessDefinitionXML("1")).toBeUndefined()
	})
})

describe("HttpClient retries", () => {
	const problem = (status: number, headers: Record<string, string> = {}) =>
		Response.json({ title: "Boom", detail: "it broke" }, { status, headers })
	const mk = () =>
		new CamundaClient({
			baseUrl: "http://localhost:8080/v2",
			auth: { type: "none" },
			retry: { initialDelay: 1, maxDelay: 5 },
		})

	it("sends a POST once on a 500 and names the request in the message", async () => {
		const fetchMock = vi.fn(async () => problem(500))
		vi.stubGlobal("fetch", fetchMock)
		const err = await mk()
			.processInstance.createProcessInstance({ processDefinitionId: "p" } as never)
			.catch((e: Error) => e)
		expect(fetchMock).toHaveBeenCalledTimes(1)
		expect((err as Error).message).toBe("500 Boom: it broke (POST /v2/process-instances)")
	})

	it("retries a POST on 503 with Retry-After", async () => {
		const fetchMock = vi
			.fn()
			.mockResolvedValueOnce(problem(503, { "retry-after": "0" }))
			.mockResolvedValueOnce(Response.json({ processInstanceKey: "1" }))
		vi.stubGlobal("fetch", fetchMock)
		await mk().processInstance.createProcessInstance({ processDefinitionId: "p" } as never)
		expect(fetchMock).toHaveBeenCalledTimes(2)
	})

	it("retries a POST when the connection was refused before sending", async () => {
		const refused = Object.assign(new TypeError("fetch failed"), {
			cause: { code: "ECONNREFUSED" },
		})
		const fetchMock = vi
			.fn()
			.mockRejectedValueOnce(refused)
			.mockResolvedValueOnce(Response.json({ processInstanceKey: "1" }))
		vi.stubGlobal("fetch", fetchMock)
		await mk().processInstance.createProcessInstance({ processDefinitionId: "p" } as never)
		expect(fetchMock).toHaveBeenCalledTimes(2)
	})

	it("still retries a GET on 500", async () => {
		const fetchMock = vi
			.fn()
			.mockResolvedValueOnce(problem(500))
			.mockResolvedValueOnce(Response.json({ items: [] }))
		vi.stubGlobal("fetch", fetchMock)
		await mk().authentication.getAuthentication()
		expect(fetchMock).toHaveBeenCalledTimes(2)
	})
})

describe("HttpClient token refresh", () => {
	/** Answers the token endpoint with a new token each time and the API with `api`, in order. */
	function setup(api: (() => Response)[]) {
		const calls = { token: 0, api: 0 }
		vi.stubGlobal(
			"fetch",
			vi.fn(async (url: string) => {
				if (url === "http://localhost/token") {
					calls.token++
					return Response.json({ access_token: `t${calls.token}`, expires_in: 3600 })
				}
				const answer = api[Math.min(calls.api, api.length - 1)] as () => Response
				calls.api++
				// Bounds a client that never stops asking
				if (calls.api > 20) throw new Error("too many requests")
				return answer()
			}),
		)
		const client = new CamundaClient({
			baseUrl: "http://localhost:8080/v2",
			auth: {
				type: "oauth2",
				clientId: "id",
				clientSecret: "s",
				tokenUrl: "http://localhost/token",
				tokenCache: { disabled: true },
			},
			retry: { initialDelay: 1, maxDelay: 5 },
			logger: { level: "none" },
		})
		return { client, calls }
	}
	const status = (code: number) => () => Response.json({}, { status: code })

	it("refreshes the token once, then reports the 401", async () => {
		const { client, calls } = setup([status(401)])
		await expect(client.authentication.getAuthentication()).rejects.toBeInstanceOf(CamundaAuthError)
		expect(calls).toEqual({ token: 2, api: 2 })
	})

	it("succeeds when the refreshed token is accepted", async () => {
		const { client, calls } = setup([status(401), status(200)])
		await client.authentication.getAuthentication()
		expect(calls).toEqual({ token: 2, api: 2 })
	})

	it("does not refresh again when a retry of the same request gets a 401", async () => {
		const { client, calls } = setup([status(401), status(500), status(401)])
		await expect(client.authentication.getAuthentication()).rejects.toBeInstanceOf(CamundaAuthError)
		expect(calls).toEqual({ token: 2, api: 3 })
	})

	it("refreshes when the first 401 comes on a retry", async () => {
		const { client, calls } = setup([status(500), status(401), status(200)])
		await client.authentication.getAuthentication()
		expect(calls).toEqual({ token: 2, api: 3 })
	})
})

describe("HttpClient logging", () => {
	it("keeps credentials out of the log and leaves the events as they are", async () => {
		stubFetch()
		const logged: unknown[] = []
		const client = new CamundaClient({
			baseUrl: "http://localhost:8080/v2",
			auth: { type: "bearer", token: "tok-123" },
			logger: { level: "debug", sink: (_level, _message, data) => logged.push(data) },
		})
		const events: { request?: unknown; raw?: unknown } = {}
		client.on("request", (e) => {
			events.request = e
		})
		client.on("rawResponse", (e) => {
			events.raw = e
		})

		await client.user.createUser({ username: "ann", password: "pw-456" } as never)

		expect(JSON.stringify(logged)).toContain("ann")
		expect(JSON.stringify(logged)).not.toMatch(/tok-123|pw-456/)
		expect(events.request).toMatchObject({
			headers: { Authorization: "Bearer tok-123" },
			body: { username: "ann", password: "pw-456" },
		})
		expect(events.raw).toMatchObject({ requestHeaders: { Authorization: "Bearer tok-123" } })
	})
})
