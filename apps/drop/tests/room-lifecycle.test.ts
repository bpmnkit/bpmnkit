/** A room lives as long as its drop: it learns which drop it is once, and goes when the drop does. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { Env } from "../src/env.js"
import { DocRoom, ROOM_PURGE_PATH } from "../src/room.js"
import worker from "../src/worker.js"
import { migratedDb, seedFile } from "./d1.js"
import { type FakeSocket, FakeState, stubWebSocketGlobals } from "./do-state.js"
import { SEEDED_FILE, SIMPLE_BPMN } from "./fixtures.js"

stubWebSocketGlobals()

let db: D1Database
let env: Env
let rooms: Map<string, { state: FakeState; room: DocRoom }>
let forwarded: Request[]
/** Rooms that cannot be reached. */
let down: Set<string>

function roomOf(id: string) {
	let entry = rooms.get(id)
	if (!entry) {
		const state = new FakeState()
		entry = { state, room: new DocRoom(state as unknown as DurableObjectState, env) }
		rooms.set(id, entry)
	}
	return entry
}

beforeEach(async () => {
	db = migratedDb()
	rooms = new Map()
	forwarded = []
	down = new Set()
	env = {
		DB: db,
		DROP_ADMIN_TOKEN: "adm",
		ROOM: {
			idFromName: (name: string) => name,
			get: (id: string) => ({
				fetch: async (input: string | Request, init?: RequestInit) => {
					const request = new Request(input, init)
					forwarded.push(request)
					if (down.has(id)) throw new Error("room down")
					return roomOf(id).room.fetch(request)
				},
			}),
		},
	} as unknown as Env
	await seed("share1")
})

afterEach(() => {
	vi.restoreAllMocks()
})

async function seed(shareId: string, expiresAt = Number.MAX_SAFE_INTEGER) {
	const hash = `hash-${shareId}`
	seedFile(db, { shareId, fileId: `file-${shareId}`, hash, body: SIMPLE_BPMN, expiresAt })
	await roomOf(shareId).state.storage.put("shareId", shareId)
}

const say = (id: string, ws: FakeSocket, message: unknown) =>
	roomOf(id).room.webSocketMessage(ws as unknown as WebSocket, JSON.stringify(message))

const claim = { type: "claim", filename: SEEDED_FILE }
const resync = { type: "resync", filename: SEEDED_FILE }
const op = {
	type: "op",
	seq: 1,
	op: { kind: "move", moves: [{ id: "task", dx: 10, dy: 0 }] },
}

/** A room someone is editing, with an op D1 has not seen. */
async function edited(id: string): Promise<FakeSocket> {
	const ws = roomOf(id).state.join("anna")
	await say(id, ws, claim)
	await say(id, ws, op)
	expect(ws.last("applied")).toBeDefined()
	return ws
}

const fetchWorker = (path: string, init?: RequestInit) =>
	(worker.fetch as (r: Request, e: Env) => Promise<Response>)(
		new Request(`https://bpmnkit.com${path}`, init),
		env,
	)

const remove = (id: string, query = "") =>
	fetchWorker(`/drop/api/admin/drops/${id}${query}`, {
		method: "DELETE",
		headers: { authorization: "Bearer adm" },
	})

async function cron() {
	const pending: Promise<unknown>[] = []
	await worker.scheduled({} as ScheduledController, env, {
		waitUntil: (p: Promise<unknown>) => pending.push(p),
	} as unknown as ExecutionContext)
	await Promise.all(pending)
}

describe("purging", () => {
	it.each(["", "?ban=1"])("deleting a drop empties and closes its room (%s)", async (query) => {
		const ws = await edited("share1")
		const res = await remove("share1", query)
		expect(await res.json()).toMatchObject({ ok: true, roomPurged: true })

		const { state } = roomOf("share1")
		expect(ws.closed).toBeDefined()
		expect(state.storage.keys()).toEqual([])
		expect(await state.alarm).toBeNull()

		for (const message of [resync, claim, op]) await say("share1", ws, message)
		expect(ws.count("rejected")).toBe(3)
		expect(ws.last("state")).toBeUndefined()
		expect(ws.count("applied")).toBe(1)
		expect(state.storage.keys()).toEqual([])
	})

	it("says when the room could not be purged, and purges it when asked again", async () => {
		vi.spyOn(console, "error").mockImplementation(() => {})
		await edited("share1")
		down.add("share1")
		expect(await (await remove("share1")).json()).toMatchObject({ ok: true, roomPurged: false })
		down.clear()
		expect((await remove("share1")).status).toBe(404)
		expect(roomOf("share1").state.storage.keys()).toEqual([])
	})

	it("expiry purges every expired drop's room, past one that fails", async () => {
		const error = vi.spyOn(console, "error").mockImplementation(() => {})
		for (const id of ["old1", "old2", "old3"]) {
			await seed(id)
			await edited(id)
			await db.prepare("UPDATE drops SET expires_at = 1 WHERE id = ?").bind(id).run()
		}
		await edited("share1")
		down.add("old1")
		await cron()

		expect(error).toHaveBeenCalled()
		expect(roomOf("old2").state.storage.keys()).toEqual([])
		expect(roomOf("old3").state.storage.keys()).toEqual([])
		expect(roomOf("share1").state.storage.keys()).not.toEqual([])
		const { results } = await db.prepare("SELECT id FROM drops").all()
		expect(results).toEqual([{ id: "share1" }])
	})

	it("leaves nothing behind when a save is under way", async () => {
		const ws = await edited("share1")
		const { room, state } = roomOf("share1")
		const releasing = say("share1", ws, { type: "release" })
		await room.fetch(new Request(`https://room${ROOM_PURGE_PATH}`, { method: "POST" }))
		await releasing.catch(() => {})
		expect(state.storage.keys()).toEqual([])
	})

	it("is not reachable through the public route", async () => {
		await edited("share1")
		const paths = [
			`/drop/api/presence/share1${ROOM_PURGE_PATH}`,
			`/drop/api/presence${ROOM_PURGE_PATH}`,
			`/drop/api/presence/share1?x=${ROOM_PURGE_PATH}`,
			ROOM_PURGE_PATH,
		]
		for (const path of paths) {
			expect((await fetchWorker(path, { method: "POST" })).ok).toBe(false)
		}
		expect(roomOf("share1").state.storage.keys()).not.toEqual([])
	})
})

describe("a room whose drop is gone or banned", () => {
	/** Makes the room's next look at the drop a fresh one. */
	const later = () => {
		const at = Date.now() + 60_000
		vi.spyOn(Date, "now").mockReturnValue(at)
	}

	it("refuses resync, claim and ops once the drop is gone, and keeps no copy", async () => {
		const ws = await edited("share1")
		await db.prepare("DELETE FROM file_content").run()
		await db.prepare("DELETE FROM files").run()
		await db.prepare("DELETE FROM drops").run()
		later()
		for (const message of [op, resync, claim]) {
			await say("share1", ws, message)
			expect(ws.last("rejected")).toMatchObject({ reason: "no-document" })
		}
		expect(ws.count("rejected")).toBe(3)
		expect(ws.count("applied")).toBe(1)
		expect(ws.last("state")).toBeUndefined()
		expect(roomOf("share1").state.storage.keys()).toEqual([])
	})

	it("refuses resync, claim and ops once the drop's content is banned", async () => {
		const ws = await edited("share1")
		await db.prepare("INSERT INTO banned_hashes VALUES ('hash-share1', 'test', 1)").run()
		later()
		for (const message of [op, resync, claim]) {
			await say("share1", ws, message)
			expect(ws.last("rejected")).toMatchObject({ reason: "banned" })
		}
		expect(ws.count("rejected")).toBe(3)
		expect(ws.count("applied")).toBe(1)
		expect(ws.last("state")).toBeUndefined()
	})
})

describe("which drop a room belongs to", () => {
	const upgrade = { headers: { Upgrade: "websocket" } }

	it("is told by the Worker, from the validated id alone", async () => {
		await seed("share2")
		for (const suffix of ["", "/", "?a=/other"]) {
			forwarded = []
			// The fake runtime has no sockets to upgrade to; what was forwarded is the point.
			await fetchWorker(`/drop/api/presence/share2${suffix}`, upgrade).catch(() => {})
			expect(forwarded).toHaveLength(1)
			const url = new URL(forwarded[0]?.url ?? "")
			expect(url.pathname + url.search).toBe("/drop/api/presence/share2")
			expect(forwarded[0]?.headers.get("Upgrade")).toBe("websocket")
		}
	})

	it.each(["", "a%20b", "other"])("is not changed by a connection naming %j", async (id) => {
		const { room, state } = roomOf("share1")
		const res = await room.fetch(new Request(`https://room/drop/api/presence/${id}`, upgrade))
		expect(res.status).toBe(400)
		expect(await state.storage.get("shareId")).toBe("share1")
		expect(await state.storage.get("pendingViews")).toBeUndefined()
	})
})
