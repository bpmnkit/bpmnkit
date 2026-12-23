import { beforeEach, describe, expect, it } from "vitest"
import type { Env } from "../src/env.js"
import {
	type AiLike,
	MAX_GENERATIONS_PER_HOUR,
	MAX_REVIEWS_PER_HOUR,
	getBudgetSpent,
	takeGenerateCall,
} from "../src/lib/ai.js"
import type { ReviewResult } from "../src/lib/review.js"
import { handleAiReview } from "../src/routes/ai-review.js"
import { DEMO_SHARE_ID } from "../src/shared/constants.js"
import { migratedDb, seedFile } from "./d1.js"
import { SIMPLE_BPMN } from "./fixtures.js"

const NOW = 1_752_000_000_000
const DEMO_FILE = "loan-approval.bpmn"

function makeAi(): AiLike & { calls: number } {
	return {
		calls: 0,
		async run() {
			this.calls++
			return {
				response: JSON.stringify({
					summary: "Solid happy path; tighten error handling.",
					suggestions: [
						{
							title: "Add a boundary timer",
							why: "The user task can wait forever.",
							severity: "warning",
							elementId: "fillForm",
						},
					],
				}),
			}
		},
	}
}

function makeEnv(over: Partial<Env>, ai: AiLike): Env {
	return {
		AI: ai,
		AI_MODEL: "test-model",
		AI_DAILY_BUDGET: "8000",
		DB: migratedDb(),
		...over,
	} as unknown as Env
}

const post = (code?: string) =>
	new Request("http://drop/x", {
		method: "POST",
		headers: code ? { "X-Drop-AI-Code": code } : {},
	})

let ai: AiLike & { calls: number }
beforeEach(() => {
	ai = makeAi()
})

describe("handleAiReview gate", () => {
	it("returns 404 when AI_PASSCODE is unset (feature off)", async () => {
		const env = makeEnv({ AI_PASSCODE: undefined }, ai)
		const res = await handleAiReview(post("x"), DEMO_SHARE_ID, DEMO_FILE, env, NOW)
		expect(res.status).toBe(404)
		expect(ai.calls).toBe(0)
	})

	it("rejects a wrong code with 401, then 429 after 5 failures", async () => {
		const env = makeEnv({ AI_PASSCODE: "sesame" }, ai)
		for (let i = 0; i < 5; i++) {
			const res = await handleAiReview(post("nope"), DEMO_SHARE_ID, DEMO_FILE, env, NOW)
			expect(res.status).toBe(401)
		}
		const blocked = await handleAiReview(post("nope"), DEMO_SHARE_ID, DEMO_FILE, env, NOW)
		expect(blocked.status).toBe(429)
		expect(ai.calls).toBe(0)
	})

	it("answers 429 past the limit whatever the code, until the next hour", async () => {
		const env = makeEnv({ AI_PASSCODE: "sesame" }, ai)
		for (let i = 0; i < 5; i++) {
			await handleAiReview(post("nope"), DEMO_SHARE_ID, DEMO_FILE, env, NOW)
		}
		const right = await handleAiReview(post("sesame"), DEMO_SHARE_ID, DEMO_FILE, env, NOW)
		expect(right.status).toBe(429)
		expect(ai.calls).toBe(0)
		const later = await handleAiReview(
			post("sesame"),
			DEMO_SHARE_ID,
			DEMO_FILE,
			env,
			NOW + 3_600_000,
		)
		expect(later.status).toBe(200)
	})
})

describe("handleAiReview happy path", () => {
	it("runs the model once on a cache miss, then serves the cache", async () => {
		const env = makeEnv({ AI_PASSCODE: "sesame" }, ai)
		const first = await handleAiReview(post("sesame"), DEMO_SHARE_ID, DEMO_FILE, env, NOW)
		expect(first.status).toBe(200)
		const r1 = (await first.json()) as ReviewResult
		expect(ai.calls).toBe(1)
		expect(r1.summary).toContain("happy path")
		expect(r1.suggestions.length).toBe(1)
		expect(r1.deterministic.length).toBeGreaterThan(0)
		expect(r1.cached).toBe(false)

		const second = await handleAiReview(post("sesame"), DEMO_SHARE_ID, DEMO_FILE, env, NOW)
		const r2 = (await second.json()) as ReviewResult
		expect(ai.calls).toBe(1) // no second model call
		expect(r2.cached).toBe(true)
		expect(r2.summary).toContain("happy path")
	})

	it("degrades to deterministic-only with a note when the budget is exhausted", async () => {
		const env = makeEnv({ AI_PASSCODE: "sesame", AI_DAILY_BUDGET: "0" }, ai)
		const res = await handleAiReview(post("sesame"), DEMO_SHARE_ID, DEMO_FILE, env, NOW)
		expect(res.status).toBe(200)
		const r = (await res.json()) as ReviewResult
		expect(ai.calls).toBe(0)
		expect(r.model).toBeNull()
		expect(r.note).toBeTruthy()
		expect(r.deterministic.length).toBeGreaterThan(0)
	})
})

describe("handleAiReview spending", () => {
	const DAY = new Date(NOW).toISOString().slice(0, 10)

	/** `n` drops with different content, so no review is served from the cache. */
	function seedDrops(env: Env, n: number): string[] {
		return Array.from({ length: n }, (_, i) => {
			const shareId = `share${i}`
			seedFile(env.DB, { shareId, fileId: `file${i}`, hash: `hash${i}`, body: SIMPLE_BPMN })
			return shareId
		})
	}

	const review = async (env: Env, shareId: string, ip: string) => {
		const request = new Request("http://drop/x", {
			method: "POST",
			headers: { "X-Drop-AI-Code": "sesame", "CF-Connecting-IP": ip },
		})
		const res = await handleAiReview(request, shareId, "order.bpmn", env, NOW)
		return (await res.json()) as ReviewResult
	}

	it("allows each address a few uncached reviews an hour, then automated checks only", async () => {
		const env = makeEnv({ AI_PASSCODE: "sesame" }, ai)
		const ids = seedDrops(env, 8)
		const results = await Promise.all(ids.map((id) => review(env, id, "198.51.100.7")))
		expect(ai.calls).toBe(MAX_REVIEWS_PER_HOUR)
		const refused = results.filter((r) => r.model === null)
		expect(refused).toHaveLength(8 - MAX_REVIEWS_PER_HOUR)
		for (const r of refused) expect(r.note).toContain("this hour")

		// A cached review is still served, and another address is not affected.
		const served = ids[results.findIndex((r) => r.model !== null)] as string
		expect((await review(env, served, "198.51.100.7")).cached).toBe(true)
		const open = ids[results.findIndex((r) => r.model === null)] as string
		expect((await review(env, open, "203.0.113.9")).model).toBe("test-model")
	})

	it("reserves the budget before the call, so parallel reviews cannot overrun it", async () => {
		const env = makeEnv({ AI_PASSCODE: "sesame" }, ai)
		const ids = seedDrops(env, 12)
		await env.DB.prepare("INSERT INTO ai_budget (day, spent) VALUES (?, 7999)").bind(DAY).run()
		await Promise.all(ids.map((id, i) => review(env, id, `198.51.100.${i}`)))
		expect(ai.calls).toBe(1)
	})

	it("settles to an estimate of what the call used", async () => {
		const env = makeEnv({ AI_PASSCODE: "sesame" }, ai)
		const [id] = seedDrops(env, 1)
		let during = 0
		const run = ai.run.bind(ai)
		ai.run = async (model, inputs) => {
			during = await getBudgetSpent(env.DB, DAY)
			return run(model, inputs)
		}
		await review(env, id as string, "198.51.100.7")
		const after = await getBudgetSpent(env.DB, DAY)
		expect(after).toBeGreaterThan(0)
		expect(during).toBeGreaterThan(after)
	})

	it.each([
		["an unparseable answer", async () => ({ response: "not json" })],
		[
			"a failed call",
			async () => {
				throw new Error("capacity")
			},
		],
	])("charges %s", async (_name, run) => {
		const env = makeEnv({ AI_PASSCODE: "sesame" }, { run })
		const [id] = seedDrops(env, 1)
		const result = await review(env, id as string, "198.51.100.7")
		expect(result.model).toBeNull()
		expect(result.note).toContain("unavailable")
		expect(await getBudgetSpent(env.DB, DAY)).toBeGreaterThan(0)
	})
})

describe("takeGenerateCall", () => {
	it("lets no more than the hourly allowance through, however many ask at once", async () => {
		const env = makeEnv({}, ai)
		const answers = await Promise.all(
			Array.from({ length: MAX_GENERATIONS_PER_HOUR + 20 }, () =>
				takeGenerateCall(post(), env, NOW),
			),
		)
		expect(answers.filter((a) => a === null)).toHaveLength(MAX_GENERATIONS_PER_HOUR)
	})
})
