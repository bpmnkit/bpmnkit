import { Hono } from "hono"
import { describe, expect, it } from "vitest"
import { localOnly } from "./access.js"

const app = new Hono()
app.use("*", localOnly)
app.get("/x", (c) => c.text("ok"))
app.post("/x", (c) => c.text("ok"))

async function status(headers: Record<string, string>, method = "GET"): Promise<number> {
	return (await app.request("/x", { method, headers })).status
}

const host = "localhost:3001"
const json = { host, "content-type": "application/json" }

describe("localOnly", () => {
	it.each(["localhost:3001", "127.0.0.1:3001", "[::1]:3001", "LOCALHOST.:3001"])(
		"answers Host %s",
		async (name) => {
			expect(await status({ host: name })).toBe(200)
		},
	)

	it.each(["example.com", "localhost.example.com:3001", "192.168.1.5:3001", ""])(
		"refuses Host %j",
		async (name) => {
			expect(await status({ host: name })).toBe(403)
		},
	)

	it("accepts a loopback Origin and refuses any other", async () => {
		expect(await status({ host, origin: "http://localhost:3000" })).toBe(200)
		expect(await status({ host, origin: "https://example.com" })).toBe(403)
		expect(await status({ host, origin: "null" })).toBe(403)
	})

	it("refuses cross-site browser requests", async () => {
		expect(await status({ host, "sec-fetch-site": "same-origin" })).toBe(200)
		expect(await status({ host, "sec-fetch-site": "cross-site" })).toBe(403)
		expect(await status({ host, "sec-fetch-site": "same-site" })).toBe(403)
		const origin = "http://localhost:3000"
		expect(await status({ host, origin, "sec-fetch-site": "cross-site" })).toBe(403)
	})

	it("sends no CORS headers", async () => {
		const res = await app.request("/x", { headers: { host, origin: "http://localhost:3000" } })
		expect(res.headers.get("access-control-allow-origin")).toBeNull()
	})

	it("requires JSON on POST", async () => {
		expect(await status(json, "POST")).toBe(200)
		expect(await status({ host, "content-type": "application/json; charset=utf-8" }, "POST")).toBe(
			200,
		)
		expect(await status({ host, "content-type": "text/plain" }, "POST")).toBe(415)
		expect(await status({ host }, "POST")).toBe(415)
	})
})
