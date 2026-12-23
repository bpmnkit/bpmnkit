import { mkdtempSync, readFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import type { Command } from "@bpmnkit/cli-sdk"
import { describe, expect, it } from "vitest"
import { incidentsCommand } from "../src/commands/incidents.js"
import { slaCommand } from "../src/commands/sla.js"
import { badge } from "../src/report.js"

const MARKUP = '"><b>x</b>'

async function reportOf(command: Command, flags: Record<string, unknown>): Promise<string> {
	const out = join(mkdtempSync(join(tmpdir(), "casen-report-")), "r.html")
	const search = async () => ({ items: [{ processInstanceKey: MARKUP, state: MARKUP }] })
	await command.run({
		flags: { ...flags, out },
		output: { ok() {} },
		getClient: async () => ({
			incident: { searchIncidents: search },
			processInstance: { searchProcessInstances: search },
		}),
	} as never)
	return readFileSync(out, "utf8")
}

describe("HTML reports", () => {
	it("leaves a normal badge as it is", () => {
		expect(badge("ACTIVE", "active")).toBe('<span class="badge badge-active">ACTIVE</span>')
	})

	it("escapes the text and class of a badge", () => {
		expect(badge(MARKUP, MARKUP)).not.toContain("<b>")
	})

	it.each([
		["incidents", incidentsCommand, {}],
		["sla", slaCommand, { threshold: 5 }],
	] as const)("escapes keys and states in the %s report", async (_name, command, flags) => {
		const html = await reportOf(command, flags)
		expect(html).toContain("&lt;b&gt;x&lt;/b&gt;")
		expect(html.toLowerCase()).not.toContain("<b>")
	})
})
