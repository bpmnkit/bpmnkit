import { spawn } from "node:child_process"
import { join } from "node:path"
import { createInterface } from "node:readline"
import { fileURLToPath } from "node:url"
import { serve } from "@hono/node-server"
import { Hono } from "hono"
import { streamSSE } from "hono/streaming"
import type { Recording, TokenUsage } from "../shared/recording-types.js"
import { localOnly } from "./access.js"
import { executeCompactDsl } from "./compact-executor.js"
import { executeCompactJson } from "./compact-json-executor.js"
import {
	extractCompactBlock,
	extractJsonBlock,
	extractTsBlock,
	extractXmlBlock,
} from "./extractor.js"
import { executePlan } from "./plan-executor.js"
import { saveRecording } from "./recordings-store.js"
import { DEFAULT_SCENARIO_ID, SCENARIOS, getScenario } from "./scenarios.js"
import { executeSdkCode } from "./sdk-executor.js"
import { extractDeltaText, extractInitModel, extractResultUsage } from "./stream-parsers.js"
import {
	WITHOUT_SDK_SYSTEM_PROMPT,
	buildCompactJsonSystemPrompt,
	buildCompactSystemPrompt,
	buildPlanSystemPrompt,
	buildSdkSystemPrompt,
} from "./system-prompt.js"

const REPO_ROOT = join(fileURLToPath(import.meta.url), "../../../..")
const RECORDINGS_DIR = join(REPO_ROOT, "apps/demo/recordings")
const PORT = 3001

const SDK_SYSTEM_PROMPT = buildSdkSystemPrompt(REPO_ROOT)
const COMPACT_SYSTEM_PROMPT = buildCompactSystemPrompt(REPO_ROOT)
const COMPACT_JSON_SYSTEM_PROMPT = buildCompactJsonSystemPrompt(REPO_ROOT)
const PLAN_SYSTEM_PROMPT = buildPlanSystemPrompt(REPO_ROOT)
const MODEL = "claude-opus-4-8"

// Tools the harness exposes that the spawned `claude` subprocess must not be able to use —
// this is a demo generating text/code from a prompt, not an agent that should touch the filesystem
// or network. --allowedTools does not reliably block execution in non-interactive `-p` mode,
// so we deny everything explicitly instead.
const DISALLOWED_TOOLS = [
	"Task",
	"Bash",
	"CronCreate",
	"CronDelete",
	"CronList",
	"DesignSync",
	"Edit",
	"EnterWorktree",
	"ExitWorktree",
	"Glob",
	"Grep",
	"Monitor",
	"NotebookEdit",
	"PushNotification",
	"Read",
	"RemoteTrigger",
	"ReportFindings",
	"ScheduleWakeup",
	"SendMessage",
	"ShareOnboardingGuide",
	"Skill",
	"TaskCreate",
	"TaskGet",
	"TaskList",
	"TaskOutput",
	"TaskStop",
	"TaskUpdate",
	"ToolSearch",
	"WebFetch",
	"WebSearch",
	"Workflow",
	"Write",
].join(" ")

const app = new Hono()
app.use("*", localOnly)

app.get("/health", (c) => c.json({ status: "ok" }))

app.get("/scenarios", (c) => c.json(SCENARIOS))

app.get("/prompts", (c) =>
	c.json({
		withSdk: SDK_SYSTEM_PROMPT,
		withSdkCompact: COMPACT_SYSTEM_PROMPT,
		compactJson: COMPACT_JSON_SYSTEM_PROMPT,
		plan: PLAN_SYSTEM_PROMPT,
		withoutSdk: WITHOUT_SDK_SYSTEM_PROMPT,
	}),
)

app.post("/recordings", async (c) => {
	const body = (await c.req.json()) as Recording
	const result = saveRecording(RECORDINGS_DIR, body)
	if (result.status === "invalid") {
		return c.json({ error: "Recording name must contain at least one alphanumeric character" }, 400)
	}
	if (result.status === "conflict") {
		return c.json({ error: `A recording named "${result.slug}" already exists` }, 409)
	}
	return c.json({ slug: result.slug })
})

async function streamLlm(
	scenarioPrompt: string,
	systemPrompt: string,
	onChunk: (text: string) => Promise<void>,
): Promise<{ text: string; usage: TokenUsage | null; model: string }> {
	const child = spawn(
		"claude",
		[
			"-p",
			scenarioPrompt,
			"--model",
			MODEL,
			"--system-prompt",
			systemPrompt,
			"--safe-mode",
			"--output-format",
			"stream-json",
			"--include-partial-messages",
			"--verbose",
			"--disallowedTools",
			DISALLOWED_TOOLS,
		],
		{ cwd: REPO_ROOT },
	)

	let stderr = ""
	child.stderr.on("data", (data: Buffer) => {
		stderr += data.toString()
	})

	const spawnError = new Promise<never>((_, reject) => {
		child.on("error", (err) => {
			reject(new Error(`claude CLI not found or failed to start: ${err.message}`))
		})
	})

	let accumulated = ""
	let usage: TokenUsage | null = null
	let model = MODEL
	const readLines = async () => {
		const rl = createInterface({ input: child.stdout })
		for await (const line of rl) {
			if (!line.trim()) continue
			let parsed: unknown
			try {
				parsed = JSON.parse(line)
			} catch {
				continue
			}
			const text = extractDeltaText(parsed)
			if (text !== null) {
				accumulated += text
				await onChunk(text)
			}
			model = extractInitModel(parsed) ?? model
			const resultUsage = extractResultUsage(parsed)
			if (resultUsage !== null) {
				usage = resultUsage
			}
		}
	}

	await Promise.race([spawnError, readLines()])

	const exitCode = await new Promise<number | null>((resolve) => {
		child.on("close", (code) => resolve(code))
	})

	if (exitCode !== 0) {
		throw new Error(`claude CLI exited with code ${exitCode}${stderr ? `: ${stderr}` : ""}`)
	}

	return { text: accumulated, usage, model }
}

app.get("/stream/with-sdk", (c) => {
	const scenarioId = c.req.query("scenario") ?? DEFAULT_SCENARIO_ID
	const scenario = getScenario(scenarioId)
	if (!scenario) {
		return c.json({ error: `Unknown scenario "${scenarioId}"` }, 400)
	}
	return streamSSE(c, async (stream) => {
		let usage: TokenUsage | null = null
		let model = MODEL
		try {
			const result = await streamLlm(scenario.prompt, SDK_SYSTEM_PROMPT, async (text) => {
				await stream.writeSSE({ event: "chunk", data: JSON.stringify({ text }) })
			})
			usage = result.usage
			model = result.model
			await stream.writeSSE({ event: "done", data: "{}" })

			const tsCode = extractTsBlock(result.text)
			if (!tsCode) {
				await stream.writeSSE({
					event: "error",
					data: JSON.stringify({
						message: "No TypeScript code block found in LLM output",
						usage,
						model,
					}),
				})
				return
			}

			const xml = await executeSdkCode(tsCode, REPO_ROOT)
			await stream.writeSSE({ event: "bpmn", data: JSON.stringify({ xml, usage, model }) })
		} catch (err) {
			const message = err instanceof Error ? err.message : String(err)
			await stream.writeSSE({ event: "error", data: JSON.stringify({ message, usage, model }) })
		}
	})
})

app.get("/stream/with-sdk-compact", (c) => {
	const scenarioId = c.req.query("scenario") ?? DEFAULT_SCENARIO_ID
	const scenario = getScenario(scenarioId)
	if (!scenario) {
		return c.json({ error: `Unknown scenario "${scenarioId}"` }, 400)
	}
	return streamSSE(c, async (stream) => {
		let usage: TokenUsage | null = null
		let model = MODEL
		try {
			const result = await streamLlm(scenario.prompt, COMPACT_SYSTEM_PROMPT, async (text) => {
				await stream.writeSSE({ event: "chunk", data: JSON.stringify({ text }) })
			})
			usage = result.usage
			model = result.model
			await stream.writeSSE({ event: "done", data: "{}" })

			const dslText = extractCompactBlock(result.text)
			if (!dslText) {
				await stream.writeSSE({
					event: "error",
					data: JSON.stringify({
						message: "No compact notation block found in LLM output",
						usage,
						model,
					}),
				})
				return
			}

			const xml = executeCompactDsl(dslText)
			await stream.writeSSE({ event: "bpmn", data: JSON.stringify({ xml, usage, model }) })
		} catch (err) {
			const message = err instanceof Error ? err.message : String(err)
			await stream.writeSSE({ event: "error", data: JSON.stringify({ message, usage, model }) })
		}
	})
})

app.get("/stream/without-sdk", (c) => {
	const scenarioId = c.req.query("scenario") ?? DEFAULT_SCENARIO_ID
	const scenario = getScenario(scenarioId)
	if (!scenario) {
		return c.json({ error: `Unknown scenario "${scenarioId}"` }, 400)
	}
	return streamSSE(c, async (stream) => {
		let usage: TokenUsage | null = null
		let model = MODEL
		try {
			const result = await streamLlm(scenario.prompt, WITHOUT_SDK_SYSTEM_PROMPT, async (text) => {
				await stream.writeSSE({ event: "chunk", data: JSON.stringify({ text }) })
			})
			usage = result.usage
			model = result.model
			await stream.writeSSE({ event: "done", data: "{}" })

			const xml = extractXmlBlock(result.text)
			if (!xml) {
				await stream.writeSSE({
					event: "error",
					data: JSON.stringify({ message: "No BPMN XML found in LLM output", usage, model }),
				})
				return
			}
			await stream.writeSSE({ event: "bpmn", data: JSON.stringify({ xml, usage, model }) })
		} catch (err) {
			const message = err instanceof Error ? err.message : String(err)
			await stream.writeSSE({ event: "error", data: JSON.stringify({ message, usage, model }) })
		}
	})
})

/** The routes added in 2026-11: the model writes JSON, and a server-side step produces the XML. */
function jsonRoute(
	path: string,
	systemPrompt: string,
	run: (json: string) => string,
	what: string,
) {
	app.get(path, (c) => {
		const scenarioId = c.req.query("scenario") ?? DEFAULT_SCENARIO_ID
		const scenario = getScenario(scenarioId)
		if (!scenario) {
			return c.json({ error: `Unknown scenario "${scenarioId}"` }, 400)
		}
		return streamSSE(c, async (stream) => {
			let usage: TokenUsage | null = null
			let model = MODEL
			try {
				const result = await streamLlm(scenario.prompt, systemPrompt, async (text) => {
					await stream.writeSSE({ event: "chunk", data: JSON.stringify({ text }) })
				})
				usage = result.usage
				model = result.model
				await stream.writeSSE({ event: "done", data: "{}" })

				const json = extractJsonBlock(result.text)
				if (!json) {
					await stream.writeSSE({
						event: "error",
						data: JSON.stringify({ message: `No ${what} JSON found in LLM output`, usage, model }),
					})
					return
				}
				await stream.writeSSE({
					event: "bpmn",
					data: JSON.stringify({ xml: run(json), usage, model }),
				})
			} catch (err) {
				const message = err instanceof Error ? err.message : String(err)
				await stream.writeSSE({ event: "error", data: JSON.stringify({ message, usage, model }) })
			}
		})
	})
}

jsonRoute("/stream/compact-json", COMPACT_JSON_SYSTEM_PROMPT, executeCompactJson, "CompactDiagram")
jsonRoute("/stream/plan", PLAN_SYSTEM_PROMPT, executePlan, "ProcessPlan")

serve({ fetch: app.fetch, port: PORT, hostname: "127.0.0.1" }, () => {
	console.log(`Demo server running on http://127.0.0.1:${PORT}`)
})
