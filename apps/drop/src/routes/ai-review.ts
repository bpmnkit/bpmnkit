import { Bpmn, compactify } from "@bpmnkit/core"
import type { Env } from "../env.js"
import {
	type AiLike,
	MAX_REVIEWS_PER_HOUR,
	checkAiPasscode,
	getCachedReview,
	putCachedReview,
	reserveBudget,
	reviewPrompt,
	reviewReservation,
	runLlmReview,
	settleBudget,
	takeReviewCall,
} from "../lib/ai.js"
import { getCurrentBody } from "../lib/db.js"
import { demoFileBody, isDemo } from "../lib/demo.js"
import { json } from "../lib/http.js"
import { type ReviewResult, deterministicSuggestions } from "../lib/review.js"

/**
 * POST /drop/api/ai-review/:shareId/:filename — closed-beta AI process review.
 *
 * Order (doc/drop-v2-spec.md §2.6): attempt limit → passcode gate → cache →
 * budget guard → hourly cap → model call. Feature is off (404) unless AI_PASSCODE is set.
 */
export async function handleAiReview(
	request: Request,
	shareId: string,
	filename: string,
	env: Env,
	now: number,
): Promise<Response> {
	if (env.AI_PASSCODE === undefined) return json({ error: "not found" }, { status: 404 })

	// The current state, not the upload: a review of a diagram the reader is not
	// looking at would be wrong, and the content-hash cache follows for free.
	const file = isDemo(shareId)
		? await demoFileBody(filename, "original")
		: await getCurrentBody(env.DB, shareId, filename, "original")
	if (!file) return json({ error: "not found" }, { status: 404 })
	if (file.kind !== "bpmn") {
		return json({ error: "AI review is only available for BPMN files" }, { status: 400 })
	}

	// Passcode gate — before the cache, because closed means closed.
	const denied = await checkAiPasscode(request, env, env.AI_PASSCODE, now)
	if (denied) return denied

	// Deterministic pass always runs — the feature degrades to it, never breaks.
	let deterministic: ReviewResult["deterministic"]
	try {
		deterministic = deterministicSuggestions(file.body)
	} catch {
		deterministic = []
	}

	// Cache hit → no neurons spent.
	const cached = await getCachedReview(env.DB, file.hash)
	if (cached) {
		return json({
			model: cached.model,
			summary: cached.summary,
			suggestions: cached.suggestions,
			deterministic,
			cached: true,
		} satisfies ReviewResult)
	}

	const checksOnly = (note: string) =>
		json({
			model: null,
			summary: null,
			suggestions: [],
			deterministic,
			cached: false,
			note,
		} satisfies ReviewResult)
	const UNAVAILABLE = "AI narrative is unavailable right now — showing automated checks."

	let prompt: string
	try {
		prompt = reviewPrompt(JSON.stringify(compactify(Bpmn.parse(file.body))), deterministic)
	} catch {
		return checksOnly(UNAVAILABLE)
	}

	// Daily neuron budget: reserved before the call, settled after it.
	const day = new Date(now).toISOString().slice(0, 10)
	const budget = Number.parseInt(env.AI_DAILY_BUDGET, 10) || 0
	const reserved = reviewReservation(prompt)
	if (!(await reserveBudget(env.DB, day, reserved, budget))) {
		return checksOnly("AI reviews are busy today — showing automated checks only.")
	}
	if (!(await takeReviewCall(request, env, now))) {
		await settleBudget(env.DB, day, reserved, 0)
		return checksOnly(
			`That was ${MAX_REVIEWS_PER_HOUR} AI reviews this hour — showing automated checks only.`,
		)
	}

	// Model call.
	const { review, neurons } = await runLlmReview(env.AI as unknown as AiLike, env.AI_MODEL, prompt)
	await settleBudget(env.DB, day, reserved, neurons)
	if (!review) return checksOnly(UNAVAILABLE)
	// The answer is paid for: a cache that cannot be written must not lose it.
	await putCachedReview(env.DB, file.hash, env.AI_MODEL, review, neurons, now).catch((err) =>
		console.error("review not cached", err),
	)
	return json({
		model: env.AI_MODEL,
		...review,
		deterministic,
		cached: false,
	} satisfies ReviewResult)
}
