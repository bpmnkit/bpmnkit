import { type Server, request } from "node:http"
import type { AddressInfo } from "node:net"
import { afterAll, beforeAll, describe, expect, it } from "vitest"
import { createViewServer } from "./view.js"

let server: Server

beforeAll(async () => {
	server = createViewServer("<p>diagram</p>")
	await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve))
})
afterAll(() => new Promise((resolve) => server.close(resolve)))

function get(host: string): Promise<{ status: number | undefined; body: string }> {
	const { port } = server.address() as AddressInfo
	return new Promise((resolve, reject) => {
		request({ host: "127.0.0.1", port, headers: { host } }, (res) => {
			let body = ""
			res.on("data", (c: Buffer) => {
				body += c.toString()
			})
			res.on("end", () => resolve({ status: res.statusCode, body }))
		})
			.on("error", reject)
			.end()
	})
}

describe("the view server", () => {
	it("answers only requests that name a loopback host", async () => {
		for (const host of ["localhost:3044", "127.0.0.1:3044", "localhost"]) {
			expect(await get(host), host).toEqual({ status: 200, body: "<p>diagram</p>" })
		}
		for (const host of ["attacker.example:3044", "localhost.attacker.example"]) {
			const reply = await get(host)
			expect(reply.status, host).toBe(403)
			expect(reply.body).not.toContain("diagram")
		}
	})
})
