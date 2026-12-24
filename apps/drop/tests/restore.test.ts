/** Restoring an earlier state: who may, and what it leaves in the version log. */
import { sha256Hex } from "@bpmnkit/core"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { Env } from "../src/env.js"
import { getCurrentBody } from "../src/lib/db.js"
import { appendMilestone, listVersions, setCurrent } from "../src/lib/versions.js"
import worker from "../src/worker.js"
import { migratedDb, seedFile } from "./d1.js"
import { SEEDED_FILE, SIMPLE_BPMN } from "./fixtures.js"

const NOW = 1_800_000_000_000

let db: D1Database
let env: Env
let file: ReturnType<typeof seedFile>

beforeEach(async () => {
	db = migratedDb()
	env = { DB: db } as unknown as Env
	file = seedFile(db, { body: SIMPLE_BPMN, hash: await sha256Hex(SIMPLE_BPMN), now: NOW })
})

afterEach(() => {
	vi.unstubAllGlobals()
})

const named = (name: string) => SIMPLE_BPMN.replace("Do Work", name)

/** Saves `body` as the current state, with a milestone unless told not to. */
async function save(body: string, session: string, milestone = true) {
	const contentHash = await sha256Hex(body)
	const { fileId, shareId } = file
	const json = "{}"
	await setCurrent(db, { fileId, shareId, body, json, contentHash, expiresAt: NOW + 1, now: NOW })
	if (!milestone) return
	await appendMilestone(db, {
		fileId,
		body,
		contentHash,
		semanticHash: contentHash,
		sessionId: session,
		now: NOW,
	})
}

const restore = (seq: number, body?: unknown) =>
	(worker.fetch as (r: Request, e: Env) => Promise<Response>)(
		new Request(`https://bpmnkit.com/drop/${file.shareId}/restore/${SEEDED_FILE}/${seq}`, {
			method: "POST",
			...(body !== undefined ? { body: JSON.stringify(body) } : {}),
		}),
		env,
	)

const current = async () =>
	(await getCurrentBody(db, file.shareId, SEEDED_FILE, "original"))?.body ?? ""

const seqs = async () =>
	(await listVersions(db, file.fileId, { createdAt: 0, bytes: 0, contentHash: "" })).map(
		(v) => v.seq,
	)

describe("the version log", () => {
	it("adds no milestone for a state it already keeps", async () => {
		await save(named("One"), "s1")
		await save(named("Two"), "s2")
		for (const seq of [1, 0, 2, 1, 0, 0, 2]) expect((await restore(seq)).status).toBe(200)
		expect(await current()).toBe(named("Two"))
		expect(await seqs()).toEqual([2, 1, 0])
	})

	it("keeps a state it does not have yet before replacing it", async () => {
		await save(named("One"), "s1")
		await save(named("Unkept"), "s1", false)
		expect((await restore(0)).status).toBe(200)
		expect(await current()).toBe(SIMPLE_BPMN)
		expect(await seqs()).toEqual([2, 1, 0])
		expect((await restore(2)).status).toBe(200)
		expect(await current()).toBe(named("Unkept"))
	})
})

describe("the challenge", () => {
	beforeEach(async () => {
		env = { DB: db, TURNSTILE_SECRET: "secret" } as unknown as Env
		await save(named("One"), "s1")
		vi.stubGlobal("fetch", async (_url: string, init: { body: FormData }) =>
			Response.json({ success: init.body.get("response") === "human" }),
		)
	})

	it("refuses a restore without an accepted token, and changes nothing", async () => {
		expect((await restore(0)).status).toBe(403)
		expect((await restore(0, { token: "nope" })).status).toBe(403)
		expect(await current()).toBe(named("One"))
		expect(await seqs()).toEqual([1, 0])
	})

	it("restores with one", async () => {
		expect((await restore(0, { token: "human" })).status).toBe(200)
		expect(await current()).toBe(SIMPLE_BPMN)
	})
})
