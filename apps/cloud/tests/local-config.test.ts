import { describe, expect, it } from "vitest"
import { flyOf, flycastUrl } from "../src/deploy/ops.js"
import type { Deps } from "../src/deps.js"
import { testEnv } from "./helpers/env.js"

// The local end-to-end (tools/cloud/e2e.sh) points the Worker at a fake Fly and a local relay.
describe("Fly endpoints from the environment", () => {
	it("flyOf honours FLY_API_URL and FLY_GRAPHQL_URL", async () => {
		const seen: string[] = []
		const realFetch = globalThis.fetch
		globalThis.fetch = (async (url: string) => {
			seen.push(String(url))
			return new Response(
				JSON.stringify({ data: { allocateIpAddress: { ipAddress: { address: "fdaa::1" } } } }),
			)
		}) as unknown as typeof fetch
		try {
			const env = testEnv({
				FLY_API_TOKEN: "t",
				FLY_API_URL: "http://127.0.0.1:9/v1/",
				FLY_GRAPHQL_URL: "http://127.0.0.1:9/graphql",
			})
			const fly = flyOf({} as Deps, env)
			await fly.createApp("a")
			await fly.allocateFlycastIp("a")
		} finally {
			globalThis.fetch = realFetch
		}
		expect(seen).toEqual(["http://127.0.0.1:9/v1/apps", "http://127.0.0.1:9/graphql"])
	})

	it("defaults to the public Fly endpoints", async () => {
		const seen: string[] = []
		const realFetch = globalThis.fetch
		globalThis.fetch = (async (url: string) => {
			seen.push(String(url))
			return new Response("{}")
		}) as unknown as typeof fetch
		try {
			await flyOf({} as Deps, testEnv({ FLY_API_TOKEN: "t" })).createApp("a")
		} finally {
			globalThis.fetch = realFetch
		}
		expect(seen).toEqual(["https://api.machines.dev/v1/apps"])
	})
})

describe("flycastUrl", () => {
	it("defaults to http://<app>.flycast:8080", () => {
		expect(flycastUrl("bk-a-1")).toBe("http://bk-a-1.flycast:8080")
		expect(flycastUrl("bk-a-1", "")).toBe("http://bk-a-1.flycast:8080")
	})
	it("fills every {app} in FLYCAST_URL_TEMPLATE and trims a trailing slash", () => {
		expect(flycastUrl("bk-a-1", "http://127.0.0.1:7/_flycast/{app}/")).toBe(
			"http://127.0.0.1:7/_flycast/bk-a-1",
		)
	})
})
