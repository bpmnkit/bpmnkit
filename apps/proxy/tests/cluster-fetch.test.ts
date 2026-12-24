import { type Server, createServer } from "node:http"
import type { AddressInfo } from "node:net"
import { afterEach, describe, expect, it } from "vitest"
import { clusterFetch } from "../src/cluster-fetch.js"

let server: Server | undefined

async function listen(handler: Parameters<typeof createServer>[1]): Promise<string> {
	server = createServer(handler)
	await new Promise<void>((done) => server?.listen(0, "127.0.0.1", done))
	return `http://127.0.0.1:${(server.address() as AddressInfo).port}`
}

afterEach(() => {
	server?.closeAllConnections()
	server?.close()
	server = undefined
})

describe("clusterFetch", () => {
	it("gives up on a cluster that never answers", async () => {
		const url = await listen(() => {})
		await expect(clusterFetch(url, {}, 50)).rejects.toMatchObject({ name: "TimeoutError" })
	})

	it("gives up on a body that never ends", async () => {
		const url = await listen((_req, res) => {
			res.write("{")
		})
		const res = await clusterFetch(url, {}, 200)
		await expect(res.text()).rejects.toMatchObject({ name: "TimeoutError" })
	})

	it("passes the request through", async () => {
		const url = await listen((req, res) => {
			res.end(`${req.method} ${req.headers["x-a"]}`)
		})
		const res = await clusterFetch(url, { method: "POST", headers: { "x-a": "1" } })
		expect(await res.text()).toBe("POST 1")
	})
})
