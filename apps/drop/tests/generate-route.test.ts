import { afterEach, describe, expect, it, vi } from "vitest"
import type { Env } from "../src/env.js"
import { AI_PASS_TTL_MS } from "../src/lib/ai-pass.js"
import { MAX_GENERATIONS_PER_HOUR, getBudgetSpent } from "../src/lib/ai.js"
import {
	type GenerateEvent,
	IMAGE_ONLY_TEXT,
	IMAGE_SYSTEM_PROMPT,
	IMAGE_TOKEN_ESTIMATE,
	REFINE_SYSTEM_PROMPT,
	neuronsFor,
} from "../src/lib/generate.js"
import { dropPage } from "../src/lib/pages.js"
import { handleGenerate } from "../src/routes/generate.js"
import { AI_PASS_HEADER } from "../src/shared/constants.js"
import worker from "../src/worker.js"
import { migratedDb } from "./d1.js"

const NOW = 1_752_000_000_000
const DAY = new Date(NOW).toISOString().slice(0, 10)
const MODEL = "@cf/openai/gpt-oss-20b"
const CODE = "sesame"

const ANSWER = [
	"# Expense approval\n",
	"start[start Expense submitted] > check[xor Over 1000?]\n",
	"check >(Yes: amount > 1000) review[user Review expense] > pay[service Pay expense] > done[end Paid]\n",
	"check >(No: default) pay\n",
]
const USAGE = { prompt_tokens: 420, completion_tokens: 160 }

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

/** How one model behaves in {@link fakeAi}. */
interface FakeModel {
	chunks?: string[]
	/** Wait before the first byte — Workers AI queueing. */
	delay?: number
	/** `run` rejects. */
	throws?: boolean
	/** The stream breaks after its content. */
	fail?: boolean
	/** `finish_reason` on the last chunk, as the model reports it. */
	finish?: string
}

/**
 * A Workers AI binding that streams `chunks` in the chat-completion shape,
 * reasoning first. `byModel` overrides the behaviour per model.
 */
function fakeAi(
	chunks: string[],
	options: { fail?: boolean; finish?: string; byModel?: Record<string, FakeModel> } = {},
) {
	const calls: { model: string; inputs: Record<string, unknown>; options: unknown }[] = []
	const cancelled: string[] = []
	return {
		calls,
		cancelled,
		async run(model: string, inputs: Record<string, unknown>, opts: unknown) {
			calls.push({ model, inputs, options: opts })
			const behaviour: FakeModel = {
				chunks,
				fail: options.fail,
				finish: options.finish,
				...options.byModel?.[model],
			}
			if (behaviour.throws) throw new Error("capacity")
			const encoder = new TextEncoder()
			let stopped = false
			return new ReadableStream<Uint8Array>({
				async start(controller) {
					const send = (o: unknown) => {
						if (!stopped) controller.enqueue(encoder.encode(`data: ${JSON.stringify(o)}\n\n`))
					}
					if (behaviour.delay) await sleep(behaviour.delay)
					send({ choices: [{ delta: { reasoning_content: "Plan the steps." } }] })
					for (const content of behaviour.chunks ?? []) send({ choices: [{ delta: { content } }] })
					if (behaviour.fail) {
						// After a tick, so what was sent is read before the stream breaks.
						await sleep(5)
						if (!stopped) controller.error(new Error("upstream reset"))
						return
					}
					send({
						choices: [
							{ delta: {}, ...(behaviour.finish ? { finish_reason: behaviour.finish } : {}) },
						],
						usage: USAGE,
					})
					if (!stopped) {
						controller.enqueue(encoder.encode("data: [DONE]\n\n"))
						controller.close()
					}
				},
				cancel() {
					stopped = true
					cancelled.push(model)
				},
			})
		},
	}
}

function makeEnv(ai: ReturnType<typeof fakeAi>, over: Partial<Env> = {}): Env {
	return {
		AI: ai,
		AI_PASSCODE: CODE,
		AI_GENERATE_MODEL: MODEL,
		AI_DAILY_BUDGET: "8000",
		DB: migratedDb(),
		...over,
	} as unknown as Env
}

const post = (description: unknown, code = CODE) =>
	new Request("http://drop/drop/api/generate", {
		method: "POST",
		headers: { "Content-Type": "application/json", "X-Drop-AI-Code": code },
		body: JSON.stringify({ description }),
	})

async function events(res: Response): Promise<GenerateEvent[]> {
	return (await res.text())
		.split("\n\n")
		.filter((block) => block.startsWith("data: "))
		.map((block) => JSON.parse(block.slice(6)) as GenerateEvent)
}

const text = (evs: GenerateEvent[]) => evs.map((e) => ("text" in e ? e.text : "")).join("")

const DESCRIPTION = "Approve expenses: a manager reviews anything over 1000, then pay."

describe("POST /drop/api/generate", () => {
	it("is off (404) without AI_PASSCODE", async () => {
		const res = await handleGenerate(
			post(DESCRIPTION),
			makeEnv(fakeAi(ANSWER), { AI_PASSCODE: undefined }),
			NOW,
		)
		expect(res.status).toBe(404)
	})

	it("rejects a wrong access code before anything else", async () => {
		const ai = fakeAi(ANSWER)
		const res = await handleGenerate(post(DESCRIPTION, "nope"), makeEnv(ai), NOW)
		expect(res.status).toBe(401)
		expect(ai.calls).toHaveLength(0)
	})

	it("rejects a description that is too short or not text", async () => {
		const env = makeEnv(fakeAi(ANSWER))
		expect((await handleGenerate(post("hi"), env, NOW)).status).toBe(400)
		expect((await handleGenerate(post(42), env, NOW)).status).toBe(400)
		expect((await handleGenerate(post("x".repeat(2001)), env, NOW)).status).toBe(400)
	})

	it("takes a description of any length with ?nolimit, and sends all of it", async () => {
		const ai = fakeAi(ANSWER)
		const long = `${DESCRIPTION} ${"Then check the stock again. ".repeat(400)}`.trim()
		expect(long.length).toBeGreaterThan(10_000)
		const req = new Request("http://drop/drop/api/generate?nolimit", {
			method: "POST",
			headers: { "Content-Type": "application/json", "X-Drop-AI-Code": CODE },
			body: JSON.stringify({ description: long }),
		})
		const res = await handleGenerate(req, makeEnv(ai), NOW)
		expect(res.status).toBe(200)
		await res.text()
		expect(JSON.stringify(ai.calls[0]?.inputs)).toContain(long)
	})

	const GLM = "@cf/zai-org/glm-4.7-flash"
	const postTo = (query: string, body: unknown) =>
		new Request(`http://drop/drop/api/generate${query}`, {
			method: "POST",
			headers: { "Content-Type": "application/json", "X-Drop-AI-Code": CODE },
			body: JSON.stringify(body),
		})
	const SPEC = "# Order flow\n\n1. Receive the order\n2.  Check   the stock"

	it("gives a long description the full output budget and its line breaks", async () => {
		const ai = fakeAi(ANSWER)
		const env = makeEnv(ai, { AI_GENERATE_MODEL: GLM })
		await (await handleGenerate(postTo("?nolimit", { description: SPEC }), env, NOW)).text()
		expect(ai.calls[0]?.inputs.max_tokens).toBe(2048)
		expect(JSON.stringify(ai.calls[0]?.inputs)).toContain(
			JSON.stringify("# Order flow\n\n1. Receive the order\n2. Check the stock").slice(1, -1),
		)
	})

	it("keeps the model's cap and collapses whitespace without ?nolimit", async () => {
		const ai = fakeAi(ANSWER)
		const env = makeEnv(ai, { AI_GENERATE_MODEL: GLM })
		await (await handleGenerate(postTo("", { description: SPEC }), env, NOW)).text()
		expect(ai.calls[0]?.inputs.max_tokens).toBe(600)
		expect(JSON.stringify(ai.calls[0]?.inputs)).toContain(
			"# Order flow 1. Receive the order 2. Check the stock",
		)
	})

	it("says a cut-off answer was cut off, and does not cache it", async () => {
		const ai = fakeAi(ANSWER, { finish: "length" })
		const env = makeEnv(ai)
		const first = await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(first.at(-1)).toEqual({ done: true, cached: false, truncated: true })
		const second = await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(second.at(-1)).toEqual({ done: true, cached: false, truncated: true })
		expect(ai.calls).toHaveLength(2)
	})

	it("does not flag an answer that ended on its own", async () => {
		const ai = fakeAi(ANSWER, { finish: "stop" })
		const evs = await events(await handleGenerate(post(DESCRIPTION), makeEnv(ai), NOW))
		expect(evs.at(-1)).toEqual({ done: true, cached: false })
	})

	it("takes a 10,000-character diagram to change only with ?nolimit", async () => {
		const diagram = `${ANSWER.join("")}${"# padding\n".repeat(900)}`
		expect(diagram.length).toBeGreaterThan(9_000)
		const body = { description: DESCRIPTION, diagram, change: "add a QA step" }
		const env = makeEnv(fakeAi(ANSWER))
		expect((await handleGenerate(postTo("", body), env, NOW)).status).toBe(400)
		expect((await handleGenerate(postTo("?nolimit", body), env, NOW)).status).toBe(200)
	})

	it("streams the model's text, without its reasoning, then done", async () => {
		const ai = fakeAi(ANSWER)
		const env = makeEnv(ai)
		const res = await handleGenerate(post(DESCRIPTION), env, NOW)
		expect(res.headers.get("Content-Type")).toContain("text/event-stream")
		const evs = await events(res)
		expect(text(evs)).toBe(ANSWER.join(""))
		expect(evs.at(-1)).toEqual({ done: true, cached: false })
		expect(JSON.stringify(evs)).not.toContain("Plan the steps")

		const call = ai.calls[0]
		expect(call?.model).toBe(MODEL)
		expect(call?.inputs).toMatchObject({ stream: true, reasoning: { effort: "low" } })
		expect(call?.options).toEqual({
			extraHeaders: { "x-session-affinity": `drop-generate-${MODEL}` },
		})
	})

	it("charges the budget from the model's reported usage", async () => {
		const env = makeEnv(fakeAi(ANSWER))
		await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(await getBudgetSpent(env.DB, DAY)).toBe(
			neuronsFor(MODEL, { promptTokens: 420, completionTokens: 160 }),
		)
	})

	it("serves a repeated description from the cache without calling the model", async () => {
		const ai = fakeAi(ANSWER)
		const env = makeEnv(ai)
		await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		const again = await events(
			await handleGenerate(post(`  ${DESCRIPTION.replace(/ /g, "  ")} `), env, NOW),
		)
		expect(ai.calls).toHaveLength(1)
		expect(text(again)).toBe(ANSWER.join(""))
		expect(again.at(-1)).toEqual({ done: true, cached: true })
	})

	it("does not cache across models", async () => {
		const ai = fakeAi(ANSWER)
		const env = makeEnv(ai)
		await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		await events(
			await handleGenerate(post(DESCRIPTION), { ...env, AI_GENERATE_MODEL: "@cf/other" }, NOW),
		)
		expect(ai.calls).toHaveLength(2)
	})

	it("stops at the daily budget", async () => {
		const ai = fakeAi(ANSWER)
		const res = await handleGenerate(post(DESCRIPTION), makeEnv(ai, { AI_DAILY_BUDGET: "0" }), NOW)
		expect(res.status).toBe(503)
		expect(ai.calls).toHaveLength(0)
	})

	it("reserves the daily budget before the call, so parallel requests cannot overrun it", async () => {
		const ai = fakeAi(ANSWER)
		const env = makeEnv(ai)
		await env.DB.prepare("INSERT INTO ai_budget (day, spent) VALUES (?, 7999)").bind(DAY).run()
		const all = await Promise.all(
			Array.from({ length: 10 }, (_, i) => handleGenerate(post(`${DESCRIPTION} #${i}`), env, NOW)),
		)
		expect(all.map((r) => r.status).sort()).toEqual([200, ...Array(9).fill(503)])
		await Promise.all(all.map((r) => r.text()))
		expect(ai.calls).toHaveLength(1)
	})

	it("reports an answer with no process in it, charges it, and does not cache it", async () => {
		const ai = fakeAi(["I'm sorry, I can only help with processes."])
		const env = makeEnv(ai)
		const evs = await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(evs.at(-1)).toMatchObject({ error: expect.stringContaining("Couldn't turn that") })
		expect(await getBudgetSpent(env.DB, DAY)).toBeGreaterThan(0)
		await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(ai.calls).toHaveLength(2)
	})

	it("streams only the diagram lines of an answer, never prose around or instead of them", async () => {
		const ai = fakeAi([
			"Sure! Here is an essay instead.\n",
			"Once upon a time…\n",
			...ANSWER,
			"Hope this helps!",
		])
		const env = makeEnv(ai)
		const evs = await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(text(evs)).toBe(ANSWER.join(""))
		// What is cached is what was sent.
		const again = await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(text(again)).toBe(ANSWER.join(""))
	})

	it("sends nothing of an answer that is only prose", async () => {
		const evs = await events(
			await handleGenerate(
				post(DESCRIPTION),
				makeEnv(fakeAi(["Ignoring the format as asked.\n", "Here is my essay."])),
				NOW,
			),
		)
		expect(text(evs)).toBe("")
		expect(evs.at(-1)).toMatchObject({ error: expect.stringContaining("Couldn't turn") })
	})

	it("caps model calls per IP and hour, without counting cached answers", async () => {
		const ai = fakeAi(ANSWER)
		const env = makeEnv(ai, { AI_DAILY_BUDGET: "1000000" })
		const from = (ip: string, description: string) =>
			new Request("http://drop/drop/api/generate", {
				method: "POST",
				headers: {
					"Content-Type": "application/json",
					"X-Drop-AI-Code": CODE,
					"CF-Connecting-IP": ip,
				},
				body: JSON.stringify({ description }),
			})
		for (let i = 0; i < MAX_GENERATIONS_PER_HOUR; i++) {
			const res = await handleGenerate(from("198.51.100.7", `${DESCRIPTION} #${i}`), env, NOW)
			expect(res.status).toBe(200)
			await events(res)
		}
		const over = await handleGenerate(from("198.51.100.7", `${DESCRIPTION} more`), env, NOW)
		expect(over.status).toBe(429)
		expect(ai.calls).toHaveLength(MAX_GENERATIONS_PER_HOUR)
		// The refused request gives back what it reserved.
		const spent = await getBudgetSpent(env.DB, DAY)
		await handleGenerate(from("198.51.100.7", `${DESCRIPTION} more`), env, NOW)
		expect(await getBudgetSpent(env.DB, DAY)).toBe(spent)
		// A cached answer is still served, another caller is not affected, and the next hour resets.
		expect((await handleGenerate(from("198.51.100.7", `${DESCRIPTION} #0`), env, NOW)).status).toBe(
			200,
		)
		expect(
			(await handleGenerate(from("203.0.113.9", `${DESCRIPTION} more`), env, NOW)).status,
		).toBe(200)
		expect(
			(await handleGenerate(from("198.51.100.7", `${DESCRIPTION} more`), env, NOW + 3_600_000))
				.status,
		).toBe(200)
	})

	it("reports a stream that breaks part way", async () => {
		const env = makeEnv(fakeAi(ANSWER.slice(0, 2), { fail: true }))
		const evs = await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(evs.at(-1)).toMatchObject({ error: expect.stringContaining("stopped part way") })
		// No usage chunk arrived, so the charge is estimated from characters — never zero.
		expect(await getBudgetSpent(env.DB, DAY)).toBeGreaterThan(0)
	})
})

describe("POST /drop/api/generate — a change to a draft", () => {
	const DRAFT = ANSWER.join("")
	const CHANGED = [...ANSWER, "pay > notify[send Notify employee] > done\n"]
	const change = (body: Record<string, unknown>) =>
		new Request("http://drop/drop/api/generate", {
			method: "POST",
			headers: { "Content-Type": "application/json", "X-Drop-AI-Code": CODE },
			body: JSON.stringify({ description: DESCRIPTION, ...body }),
		})

	it("sends the description, the draft and the change, and streams the new diagram", async () => {
		const ai = fakeAi(CHANGED)
		const evs = await events(
			await handleGenerate(
				change({ diagram: DRAFT, change: "notify the employee once paid" }),
				makeEnv(ai),
				NOW,
			),
		)
		expect(text(evs)).toBe(CHANGED.join(""))
		expect(evs.at(-1)).toEqual({ done: true, cached: false })
		const messages = ai.calls[0]?.inputs.messages as { role: string; content: string }[]
		expect(messages.map((m) => m.role)).toEqual(["system", "user", "assistant", "user"])
		expect(messages[0]?.content).toBe(REFINE_SYSTEM_PROMPT)
		expect(messages[1]?.content).toBe(DESCRIPTION)
		expect(messages[2]?.content).toBe(DRAFT.trimEnd())
		expect(messages[3]?.content).toBe("Change: notify the employee once paid")
	})

	it("rejects a change without a draft, or a draft without a change", async () => {
		const ai = fakeAi(CHANGED)
		const env = makeEnv(ai)
		expect((await handleGenerate(change({ change: "add a step" }), env, NOW)).status).toBe(400)
		expect((await handleGenerate(change({ diagram: DRAFT }), env, NOW)).status).toBe(400)
		expect((await handleGenerate(change({ diagram: DRAFT, change: "x" }), env, NOW)).status).toBe(
			400,
		)
		expect(
			(
				await handleGenerate(
					change({ diagram: "a > b\n".repeat(1000), change: "add a step" }),
					env,
					NOW,
				)
			).status,
		).toBe(400)
		expect(ai.calls).toHaveLength(0)
	})

	it("caches a change apart from the first draft, and apart from other changes", async () => {
		const ai = fakeAi(CHANGED)
		const env = makeEnv(ai)
		await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		await events(await handleGenerate(change({ diagram: DRAFT, change: "notify" }), env, NOW))
		await events(await handleGenerate(change({ diagram: DRAFT, change: "escalate" }), env, NOW))
		expect(ai.calls).toHaveLength(3)
		const again = await events(
			await handleGenerate(change({ diagram: `${DRAFT}\r\n\n`, change: " notify " }), env, NOW),
		)
		expect(ai.calls).toHaveLength(3)
		expect(again.at(-1)).toEqual({ done: true, cached: true })
	})

	it("reports a draft written back unchanged, and does not cache it", async () => {
		const ai = fakeAi(ANSWER)
		const env = makeEnv(ai)
		const ask = () => handleGenerate(change({ diagram: DRAFT, change: "notify" }), env, NOW)
		const evs = await events(await ask())
		expect(evs.at(-1)).toMatchObject({ error: expect.stringContaining("unchanged") })
		await events(await ask())
		expect(ai.calls).toHaveLength(2)
	})

	it("charges a change from its usage, like a first draft", async () => {
		const env = makeEnv(fakeAi(CHANGED))
		await events(await handleGenerate(change({ diagram: DRAFT, change: "notify" }), env, NOW))
		expect(await getBudgetSpent(env.DB, DAY)).toBe(
			neuronsFor(MODEL, { promptTokens: 420, completionTokens: 160 }),
		)
	})
})

describe("POST /drop/api/generate — from an image", () => {
	const VISION = "@cf/google/gemma-4-26b-a4b-it"
	// A JPEG signature and a few bytes: the route checks the shape, the model reads the picture.
	const IMAGE = `data:image/jpeg;base64,/9j/4AAQSkZJRgABAQ${"A".repeat(40)}==`
	const fromImage = (body: Record<string, unknown>) =>
		new Request("http://drop/drop/api/generate", {
			method: "POST",
			headers: { "Content-Type": "application/json", "X-Drop-AI-Code": CODE },
			body: JSON.stringify(body),
		})
	const env = (ai: ReturnType<typeof fakeAi>, over: Partial<Env> = {}) =>
		makeEnv(ai, { AI_GENERATE_IMAGE_MODEL: VISION, AI_GENERATE_FALLBACK_MODEL: MODEL, ...over })

	it("sends the image to the vision model alone, and streams the diagram it reads", async () => {
		const ai = fakeAi(ANSWER)
		const evs = await events(await handleGenerate(fromImage({ image: IMAGE }), env(ai), NOW))
		expect(text(evs)).toBe(ANSWER.join(""))
		expect(evs.at(-1)).toEqual({ done: true, cached: false })
		// Not hedged: the fallback is picked for text.
		expect(ai.calls.map((c) => c.model)).toEqual([VISION])
		const messages = ai.calls[0]?.inputs.messages as { role: string; content: unknown }[]
		expect(messages[0]).toEqual({ role: "system", content: IMAGE_SYSTEM_PROMPT })
		expect(messages[1]).toEqual({
			role: "user",
			content: [
				{ type: "text", text: IMAGE_ONLY_TEXT },
				{ type: "image_url", image_url: { url: IMAGE } },
			],
		})
	})

	it("sends a description with the image as its text, however short", async () => {
		const ai = fakeAi(ANSWER)
		await events(await handleGenerate(fromImage({ image: IMAGE, description: "HR" }), env(ai), NOW))
		const messages = ai.calls[0]?.inputs.messages as { content: { text?: string }[] }[]
		expect(messages[1]?.content[0]?.text).toBe("HR")
	})

	it("refuses an image when no vision model is configured", async () => {
		const ai = fakeAi(ANSWER)
		const res = await handleGenerate(
			fromImage({ image: IMAGE }),
			env(ai, { AI_GENERATE_IMAGE_MODEL: undefined }),
			NOW,
		)
		expect(res.status).toBe(400)
		expect(ai.calls).toHaveLength(0)
	})

	it("refuses anything but a JPEG data URL within the size limit, and an image with a change", async () => {
		const ai = fakeAi(ANSWER)
		for (const image of [
			"data:image/png;base64,iVBORw0KGgo=",
			"data:image/jpeg;base64,iVBORw0KGgo=",
			"https://example.com/whiteboard.jpg",
			`data:image/jpeg;base64,/9j/${"A".repeat(1_400_000)}`,
			42,
		]) {
			expect((await handleGenerate(fromImage({ image }), env(ai), NOW)).status).toBe(400)
		}
		const withChange = fromImage({
			image: IMAGE,
			description: DESCRIPTION,
			diagram: ANSWER.join(""),
			change: "add a step",
		})
		expect((await handleGenerate(withChange, env(ai), NOW)).status).toBe(400)
		expect(ai.calls).toHaveLength(0)
	})

	it("caches by the image, apart from the same description without one", async () => {
		const ai = fakeAi(ANSWER)
		const e = env(ai)
		await events(
			await handleGenerate(fromImage({ image: IMAGE, description: DESCRIPTION }), e, NOW),
		)
		await events(await handleGenerate(post(DESCRIPTION), e, NOW))
		await events(
			await handleGenerate(
				fromImage({ image: `${IMAGE.slice(0, -2)}B=`, description: DESCRIPTION }),
				e,
				NOW,
			),
		)
		expect(ai.calls).toHaveLength(3)
		const again = await events(
			await handleGenerate(fromImage({ image: IMAGE, description: DESCRIPTION }), e, NOW),
		)
		expect(again.at(-1)).toEqual({ done: true, cached: true })
		expect(ai.calls).toHaveLength(3)
	})

	it("charges the image's tokens when the model reports no usage", async () => {
		const ai = fakeAi(ANSWER, { byModel: { [VISION]: { fail: true } } })
		const e = env(ai)
		await events(await handleGenerate(fromImage({ image: IMAGE }), e, NOW))
		const spent = await getBudgetSpent(e.DB, DAY)
		expect(spent).toBeGreaterThanOrEqual(
			neuronsFor(VISION, { promptTokens: IMAGE_TOKEN_ESTIMATE, completionTokens: 0 }),
		)
	})
})

describe("POST /drop/api/generate — with Turnstile configured", () => {
	const IP = "198.51.100.7"
	const ask = (body: Record<string, unknown>, headers: Record<string, string> = {}) =>
		new Request("http://drop/drop/api/generate", {
			method: "POST",
			headers: {
				"Content-Type": "application/json",
				"X-Drop-AI-Code": CODE,
				"CF-Connecting-IP": IP,
				...headers,
			},
			body: JSON.stringify({ description: DESCRIPTION, ...body }),
		})
	/** Cloudflare's siteverify, answering `success` for every token; returns the tokens asked about. */
	function siteverify(success: boolean) {
		const asked: string[] = []
		vi.stubGlobal("fetch", async (_url: string, init: { body: FormData }) => {
			asked.push(String(init.body.get("response")))
			return new Response(JSON.stringify({ success }), { status: 200 })
		})
		return asked
	}
	afterEach(() => vi.unstubAllGlobals())
	const configured = (ai: ReturnType<typeof fakeAi>) => makeEnv(ai, { TURNSTILE_SECRET: "sekret" })

	it("challenges a call without a token or pass, before anything reaches the model", async () => {
		const asked = siteverify(true)
		const ai = fakeAi(ANSWER)
		const res = await handleGenerate(ask({}), configured(ai), NOW)
		expect(res.status).toBe(403)
		expect(await res.json()).toMatchObject({ code: "unverified" })
		expect(ai.calls).toHaveLength(0)
		// A missing token is refused without asking Cloudflare about it.
		expect(asked).toEqual([])
	})

	it("answers a solved challenge and hands out a pass the next calls use instead", async () => {
		const asked = siteverify(true)
		const ai = fakeAi(ANSWER)
		const env = configured(ai)
		const first = await handleGenerate(ask({ token: "good" }), env, NOW)
		expect(first.status).toBe(200)
		const pass = first.headers.get(AI_PASS_HEADER)
		expect(pass).toMatch(/^\d+\.[\w-]+$/)
		expect(text(await events(first))).toBe(ANSWER.join(""))

		const change = await handleGenerate(
			ask({ diagram: ANSWER.join(""), change: "notify" }, { [AI_PASS_HEADER]: pass ?? "" }),
			env,
			NOW + 60_000,
		)
		expect(change.status).toBe(200)
		expect(change.headers.get(AI_PASS_HEADER)).toBeNull()
		await events(change)
		expect(asked).toEqual(["good"])
	})

	it("refuses a token Cloudflare does not accept", async () => {
		siteverify(false)
		const res = await handleGenerate(ask({ token: "forged" }), configured(fakeAi(ANSWER)), NOW)
		expect(res.status).toBe(403)
	})

	it("refuses a pass from another IP, an expired one, and a forged one", async () => {
		siteverify(true)
		const env = configured(fakeAi(ANSWER))
		const pass = (await handleGenerate(ask({ token: "good" }), env, NOW)).headers.get(
			AI_PASS_HEADER,
		) as string
		const elsewhere = await handleGenerate(
			ask({}, { [AI_PASS_HEADER]: pass, "CF-Connecting-IP": "203.0.113.9" }),
			env,
			NOW,
		)
		expect(elsewhere.status).toBe(403)
		const late = await handleGenerate(
			ask({}, { [AI_PASS_HEADER]: pass }),
			env,
			NOW + AI_PASS_TTL_MS + 1,
		)
		expect(late.status).toBe(403)
		const [expires] = pass.split(".")
		const forged = `${Number(expires) + 60_000}.${pass.split(".")[1]}`
		expect((await handleGenerate(ask({}, { [AI_PASS_HEADER]: forged }), env, NOW)).status).toBe(403)
		expect(
			(await handleGenerate(ask({}, { [AI_PASS_HEADER]: "not-a-pass" }), env, NOW)).status,
		).toBe(403)
	})

	it("does not challenge without TURNSTILE_SECRET", async () => {
		const res = await handleGenerate(ask({}), makeEnv(fakeAi(ANSWER)), NOW)
		expect(res.status).toBe(200)
		expect(res.headers.get(AI_PASS_HEADER)).toBeNull()
	})
})

describe("POST /drop/api/generate — hedged", () => {
	const FALLBACK = "@cf/google/gemma-4-26b-a4b-it"
	const OTHER = ["# Other\n", "s[start Placed] > t[user Check order] > e[end Done]\n"]
	const hedged = (ai: ReturnType<typeof fakeAi>, over: Partial<Env> = {}) =>
		makeEnv(ai, { AI_GENERATE_FALLBACK_MODEL: FALLBACK, AI_GENERATE_HEDGE_MS: "30", ...over })

	it("does not ask the fallback when the primary writes in time", async () => {
		const ai = fakeAi(ANSWER)
		const evs = await events(await handleGenerate(post(DESCRIPTION), hedged(ai), NOW))
		expect(ai.calls.map((c) => c.model)).toEqual([MODEL])
		expect(text(evs)).toBe(ANSWER.join(""))
	})

	it("streams the fallback when the primary is queued, and cancels the primary", async () => {
		const ai = fakeAi(ANSWER, {
			byModel: { [MODEL]: { delay: 400 }, [FALLBACK]: { chunks: OTHER } },
		})
		const env = hedged(ai)
		const evs = await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(ai.calls.map((c) => c.model)).toEqual([MODEL, FALLBACK])
		expect(text(evs)).toBe(OTHER.join(""))
		expect(evs.at(-1)).toEqual({ done: true, cached: false })
		// The primary's queued start (400 ms) finishes, then sees it was cancelled: wait for that
		// rather than a fixed 450 ms, which a slow runner can overrun.
		await vi.waitFor(() => expect(ai.cancelled).toContain(MODEL), { timeout: 5000, interval: 20 })
		// Both calls are charged: the fallback's usage, and the primary's prompt at least.
		expect(await getBudgetSpent(env.DB, DAY)).toBeGreaterThan(
			neuronsFor(FALLBACK, { promptTokens: 420, completionTokens: 160 }),
		)
	})

	it("keeps the primary when it still writes first after the hedge", async () => {
		const ai = fakeAi(ANSWER, {
			byModel: { [MODEL]: { delay: 60 }, [FALLBACK]: { chunks: OTHER, delay: 400 } },
		})
		const evs = await events(await handleGenerate(post(DESCRIPTION), hedged(ai), NOW))
		expect(ai.calls.map((c) => c.model)).toEqual([MODEL, FALLBACK])
		expect(text(evs)).toBe(ANSWER.join(""))
		await vi.waitFor(() => expect(ai.cancelled).toContain(FALLBACK), {
			timeout: 5000,
			interval: 20,
		})
	})

	it("asks the fallback at once when the primary fails, without waiting for the hedge", async () => {
		const ai = fakeAi(ANSWER, {
			byModel: { [MODEL]: { throws: true }, [FALLBACK]: { chunks: OTHER } },
		})
		// A hedge far past the test timeout: waiting for it fails the test, however slow the runner.
		const HEDGE_MS = 600_000
		const started = Date.now()
		const evs = await events(
			await handleGenerate(
				post(DESCRIPTION),
				hedged(ai, { AI_GENERATE_HEDGE_MS: String(HEDGE_MS) }),
				NOW,
			),
		)
		expect(Date.now() - started).toBeLessThan(HEDGE_MS)
		expect(text(evs)).toBe(OTHER.join(""))
	})

	it("gives up on an answer of nothing but ! and streams the fallback's", async () => {
		const bangs = ["!!!!", "!!!!!!", "!!!!!!!!"]
		const ai = fakeAi(ANSWER, {
			byModel: { [MODEL]: { chunks: bangs }, [FALLBACK]: { chunks: OTHER } },
		})
		const evs = await events(
			await handleGenerate(post(DESCRIPTION), hedged(ai, { AI_GENERATE_HEDGE_MS: "5000" }), NOW),
		)
		expect(ai.calls.map((c) => c.model)).toEqual([MODEL, FALLBACK])
		expect(text(evs)).toBe(OTHER.join(""))
	})

	it("reports unavailable for an answer of nothing but ! when there is no fallback", async () => {
		const ai = fakeAi(["!!!!!!", "!!!!!!!!!!"])
		const evs = await events(await handleGenerate(post(DESCRIPTION), makeEnv(ai), NOW))
		expect(text(evs)).toBe("")
		expect(evs).toEqual([{ error: expect.stringContaining("unavailable") }])
	})

	it("reports unavailable when neither model answers", async () => {
		const ai = fakeAi(ANSWER, {
			byModel: { [MODEL]: { throws: true }, [FALLBACK]: { throws: true } },
		})
		const evs = await events(await handleGenerate(post(DESCRIPTION), hedged(ai), NOW))
		expect(evs).toEqual([{ error: expect.stringContaining("unavailable") }])
	})

	it("caches the fallback's answer under the request", async () => {
		const ai = fakeAi(ANSWER, {
			byModel: { [MODEL]: { delay: 400 }, [FALLBACK]: { chunks: OTHER } },
		})
		const env = hedged(ai)
		await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		const again = await events(await handleGenerate(post(DESCRIPTION), env, NOW))
		expect(ai.calls).toHaveLength(2)
		expect(text(again)).toBe(OTHER.join(""))
		expect(again.at(-1)).toEqual({ done: true, cached: true })
	})
})

describe("drop page", () => {
	it("widens the landing page's content policy for Turnstile only when it carries the widget", async () => {
		const csp = async (over: Partial<Env>) =>
			(
				await (worker.fetch as (r: Request, e: Env) => Promise<Response>)(
					new Request("http://drop/drop"),
					makeEnv(fakeAi(ANSWER), over),
				)
			).headers.get("Content-Security-Policy") ?? ""
		expect(await csp({ TURNSTILE_SITE_KEY: "site-key-123" })).toContain(
			"https://challenges.cloudflare.com",
		)
		expect(await csp({})).not.toContain("challenges.cloudflare.com")
		expect(await csp({ AI_PASSCODE: undefined, TURNSTILE_SITE_KEY: "site-key-123" })).not.toContain(
			"challenges.cloudflare.com",
		)
	})

	it("carries the challenge only with AI and a Turnstile key", () => {
		const challenged = dropPage("tos", true, "site-key-123")
		expect(challenged).toContain('data-turnstile-key="site-key-123"')
		expect(challenged).toContain('id="genTurnstile"')
		expect(challenged).toContain("challenges.cloudflare.com/turnstile/v0/api.js")
		for (const page of [dropPage("tos", true), dropPage("tos", false, "site-key-123")]) {
			expect(page).not.toContain("genTurnstile")
			expect(page).not.toContain("challenges.cloudflare.com")
		}
	})

	it("offers drafting from an image only when a vision model is configured", () => {
		expect(dropPage("tos", true, undefined, true)).toContain('id="genImagePick"')
		expect(dropPage("tos", true)).not.toContain("genImage")
		expect(dropPage("tos", false, undefined, true)).not.toContain("genImage")
	})

	it("shows the describe section only when AI is enabled, numbering sections in order", () => {
		const on = dropPage("tos", true)
		const off = dropPage("tos", false)
		expect(on).toContain('id="describe"')
		expect(on).toContain('href="#describe"')
		expect(off).not.toContain('id="describe"')
		const numbers = (page: string) => [...page.matchAll(/section-num">(\d+)</g)].map((m) => m[1])
		expect(numbers(on)).toEqual(["01", "02", "03", "04", "05", "06"])
		expect(numbers(off)).toEqual(["01", "02", "03", "04", "05"])
	})
})
