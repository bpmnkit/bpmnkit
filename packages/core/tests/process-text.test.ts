import { describe, expect, it } from "vitest"
import { resolveBpmnlintConfig } from "../src/bpmn/bpmnlint.js"
import { compactify, expand } from "../src/bpmn/compact.js"
import { Bpmn } from "../src/bpmn/index.js"
import { lintDiagram } from "../src/bpmn/lint.js"
import { writeProcessText } from "../src/bpmn/process-text-writer.js"
import {
	PROCESS_TEXT_GUIDE,
	createProcessTextStream,
	parseProcessText,
	splitMappings,
} from "../src/bpmn/process-text.js"

const EXAMPLE = PROCESS_TEXT_GUIDE.slice(
	PROCESS_TEXT_GUIDE.indexOf("Example:\n") + "Example:\n".length,
)

function elements(text: string) {
	return parseProcessText(text).diagram.processes[0]?.elements ?? []
}
function flows(text: string) {
	return parseProcessText(text).diagram.processes[0]?.flows ?? []
}

describe("parseProcessText", () => {
	it("reads the guide's own example without problems", () => {
		const { diagram, problems, fixes } = parseProcessText(EXAMPLE)
		expect(problems).toEqual([])
		// `pay` has two incoming branches; that join is the only thing added.
		expect(fixes).toEqual(['joined 2 flows into "pay" with xor gateway "pay_join"'])
		const process = diagram.processes[0]
		expect(process?.name).toBe("Expense approval")
		expect(process?.id).toBe("Expense_approval")
		expect(process?.elements.find((e) => e.id === "failed")).toMatchObject({
			type: "boundaryEvent",
			eventType: "error",
			attachedTo: "pay",
		})
		expect(process?.flows.find((f) => f.to === "review")).toMatchObject({
			name: "Yes",
			condition: "= amount > 1000",
		})
		expect(process?.flows.find((f) => f.to === "auto")).toMatchObject({
			name: "No",
			isDefault: true,
		})
		// And it is a diagram: expand, export, parse back.
		const xml = Bpmn.export(expand(diagram))
		expect(Bpmn.parse(xml).processes[0]?.flowElements).toHaveLength(process?.elements.length ?? -1)
	})

	it("declares a node once and refers to it by id afterwards", () => {
		const text = "a[start Begun] > b[user Do it]\nb > c[end Done]"
		expect(elements(text).map((e) => [e.id, e.type, e.name])).toEqual([
			["a", "startEvent", "Begun"],
			["b", "userTask", "Do it"],
			["c", "endEvent", "Done"],
		])
		expect(flows(text).map((f) => [f.id, f.from, f.to])).toEqual([
			["Flow_1", "a", "b"],
			["Flow_2", "b", "c"],
		])
	})

	it("accepts Mermaid arrows and ignores fences, comments and blank lines", () => {
		const text = "```\n// a comment\n\na[start] -> b[task] --> c[end]\n```"
		const { problems } = parseProcessText(text)
		expect(problems).toEqual([])
		expect(flows(text)).toHaveLength(2)
	})

	it("reads edge labels: label only, condition, default", () => {
		const text = [
			"s[start] > g[xor Ok?]",
			'g >(Yes: status = "ok" and count(items) > 0) a[end A]',
			"g >(Maybe) b[end B]",
			"g >(default) c[end C]",
		].join("\n")
		const [, yes, maybe, other] = flows(text)
		expect(yes).toMatchObject({ name: "Yes", condition: '= status = "ok" and count(items) > 0' })
		// A branch with a label and no condition gets one on the gateway's question.
		expect(maybe).toMatchObject({ name: "Maybe", condition: '= ok = "Maybe"' })
		expect(other).toMatchObject({ isDefault: true })
	})

	it("joins branches that meet at a task with the gateway type they were split by", () => {
		const text = [
			"s[start] > split[and] > a[task A] > done[end]",
			"split > b[task B] > done",
			"s2[start:message] > g[xor Ok?]",
			"g >(Yes: ok) c[task C] > done2[end]",
			"g >(No: default) d[task D] > done2",
		].join("\n")
		const { diagram, fixes } = parseProcessText(text)
		expect(fixes).toContain('joined 2 flows into "done" with and gateway "done_join"')
		expect(fixes).toContain('joined 2 flows into "done2" with xor gateway "done2_join"')
		const into = diagram.processes[0]?.flows.filter((f) => f.to === "done")
		expect(into?.map((f) => f.from)).toEqual(["done_join"])
	})

	it("gives a gateway that joins and splits a join of its own", () => {
		const text = [
			"s[start] > g[xor Ok?]",
			"g >(Yes: ok) a[task A] > again[xor Retry?]",
			"g >(No: default) b[task B] > again",
			"again >(Yes: retry) a",
			"again >(No: default) e[end Done]",
		].join("\n")
		const { diagram, fixes } = parseProcessText(text)
		expect(fixes).toContain('joined 2 flows into "again" with xor gateway "again_join"')
		const process = diagram.processes[0]
		const gateways = process?.elements.filter((e) => e.type === "exclusiveGateway") ?? []
		for (const gateway of gateways) {
			const ins = process?.flows.filter((f) => f.to === gateway.id).length ?? 0
			const outs = process?.flows.filter((f) => f.from === gateway.id).length ?? 0
			expect(ins > 1 && outs > 1, gateway.id).toBe(false)
		}
	})

	it("makes the one unconditioned branch of an xor its default", () => {
		const text = "s[start] > g[xor Big?]\ng >(Yes: size > 10) a[end]\ng >(No) b[end]"
		const { fixes } = parseProcessText(text)
		expect(fixes).toContain('made g > b the default branch of "g"')
		expect(flows(text).find((f) => f.to === "b")?.isDefault).toBe(true)
	})

	it("adds a missing start event and an end after every open path", () => {
		const { diagram, fixes } = parseProcessText("a[user A] > b[service B]")
		expect(fixes).toEqual([
			'added start event "start" before "a"',
			'added end event "b_end" after "b"',
		])
		expect(diagram.processes[0]?.elements.find((e) => e.id === "b")?.jobType).toBe("b")
	})

	it("reports what it leaves out, with the line", () => {
		const text = [
			"s[start] > a[task A] > ghost",
			"a[user Again]",
			"x[frobnicate Odd] > e[end:email Done]",
			"b[boundary:timer Late] > a",
			"e > s",
			"this is prose, not a path",
		].join("\n")
		const { problems } = parseProcessText(text)
		expect(problems).toEqual([
			{ line: 1, message: '"ghost" is never declared; added as a task' },
			{ line: 2, message: '"a" is already declared on line 1; ignored "user Again"' },
			{ line: 3, message: 'unknown kind "frobnicate" for "x"; used task' },
			{ line: 3, message: 'unknown trigger "email" for "e"; read as part of the name' },
			{ line: 4, message: 'boundary "b" has no on=<task id>; left out' },
			{ line: 4, message: '"b" was left out; flow b > a left out' },
			{ line: 5, message: "an end event has no outgoing flow; flow e > s left out" },
			{ line: 6, message: 'expected ">" at "is prose, not a path"' },
		])
	})

	// Each line below is from a recorded model answer in the Drop benchmark.
	it("reads the kind a model leaves out, from the id", () => {
		const els = elements("start[order placed] > review[Check it] > done[Order shipped]")
		expect(els.map((e) => [e.id, e.type, e.name])).toEqual([
			["start", "startEvent", "order placed"],
			["review", "task", "Check it"],
			["done", "endEvent", "Order shipped"],
		])
	})

	it("reads a name written where the trigger goes", () => {
		const els = elements("start[start:order received] > end[end:success Charge completed]")
		expect(els.map((e) => [e.type, e.name, e.eventType])).toEqual([
			["startEvent", "order received", undefined],
			["endEvent", "success Charge completed", undefined],
		])
	})

	it("accepts the synonyms models use for a kind, without a problem", () => {
		const text = [
			"s[start] > p[parallel] > w[event:message Report received] > d[decision Check credit] > e[end]",
			"p > h[human Review report] > e",
		].join("\n")
		const { problems } = parseProcessText(text)
		expect(problems).toEqual([])
		const types = new Map(elements(text).map((e) => [e.id, e.type]))
		expect([...["p", "w", "d", "h"].map((id) => types.get(id))]).toEqual([
			"parallelGateway",
			"intermediateCatchEvent",
			"businessRuleTask",
			"userTask",
		])
		expect(elements(text).find((e) => e.id === "w")?.eventType).toBe("message")
	})

	it("keeps a condition written in prose as the branch label, not as FEEL", () => {
		// glm-4.7-flash, golden prompt 12.
		const text = [
			"s[start] > check[xor Eligible?]",
			"check >(Yes: applicant is eligible) review[user Review application] > a[end]",
			"check >(No: applicant not eligible) reject[user Reject application] > b[end]",
			"s2[start:message] > g[xor Big?]",
			"g >(Yes: amount > 1000) big[end]",
			"g >(No: amount is small) small[end]",
		].join("\n")
		const { problems } = parseProcessText(text)
		expect(problems).toEqual([
			{
				line: 2,
				message: 'condition "applicant is eligible" is not FEEL; kept as the branch label',
			},
			{
				line: 3,
				message: 'condition "applicant not eligible" is not FEEL; kept as the branch label',
			},
			{ line: 6, message: 'condition "amount is small" is not FEEL; kept as the branch label' },
		])
		const byTarget = new Map(flows(text).map((f) => [f.to, f]))
		// The prose stays the label; the condition asks the gateway's question of a variable.
		expect(byTarget.get("review")).toMatchObject({
			name: "Yes: applicant is eligible",
			condition: "= eligible = true",
		})
		expect(byTarget.get("reject")).toMatchObject({ isDefault: true })
		// With its FEEL sibling kept, the prose branch becomes the default.
		expect(byTarget.get("big")).toMatchObject({ condition: "= amount > 1000" })
		expect(byTarget.get("small")).toMatchObject({ name: "No: amount is small", isDefault: true })
	})

	it("keeps a condition that is FEEL", () => {
		const text =
			's[start] > g[xor Ok?]\ng >(Yes: status = "ok" and count(items) > 0) a[end]\ng >(No) b[end]'
		expect(parseProcessText(text).problems).toEqual([])
	})

	it("declares a node written with a space before its bracket", () => {
		// glm-4.7-flash, golden prompt 01.
		const text = "s[start] > notify[service Notify ops] > done-end [end Done]"
		expect(parseProcessText(text).problems).toEqual([])
		expect(elements(text).find((e) => e.id === "done-end")).toMatchObject({
			type: "endEvent",
			name: "Done",
		})
	})

	it("gives a rule task a decision id from its name, or decision=, so it deploys", () => {
		const els = elements(
			"s[start] > credit[rule Check credit] > score[rule 2nd score | decision=score-v2] > x[rule] > e[end]",
		)
		expect(els.find((e) => e.id === "credit")?.decisionId).toBe("check-credit")
		expect(els.find((e) => e.id === "score")?.decisionId).toBe("score-v2")
		expect(els.find((e) => e.id === "x")?.decisionId).toBe("x")
	})

	it("adds an id that is used but never declared as a task named from it", () => {
		// glm-4.7-flash, golden prompt 02: \`pay\` is only ever referenced.
		const text = [
			"start[start Expense submitted] > check[xor Amount over 1000?]",
			"check >(Yes: amount > 1000) review[user Review expense] > pay",
			"check >(No: default) auto[manual Approve] > pay",
			"failed[boundary:error Payment failed | on=pay] > notice[end:error Failure notified]",
			"pay > done[end Expense paid]",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		expect(problems).toEqual([{ line: 2, message: '"pay" is never declared; added as a task' }])
		const els = diagram.processes[0]?.elements ?? []
		expect(els.find((e) => e.id === "pay")).toMatchObject({ type: "task", name: "Pay" })
		expect(els.find((e) => e.id === "failed")).toMatchObject({ attachedTo: "pay" })
		expect(flows(text).some((f) => f.from === "pay" && f.to === "done")).toBe(true)
	})

	it("makes a reused id a new node, and restating a node keeps it", () => {
		// glm-4.7-flash, golden prompts 08 and 12.
		const text = [
			"s[start] > task[task Record offer] > and[and] > task[task Order laptop] > j[and]",
			"and > task[task Grant access] > j",
			"j > check[xor Ok?]",
			"check >(Yes: ok) done[end Approved]",
			"check >(No: default) done[end Rejected]",
			"check >(Yes: ok) done[end Approved]",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		const els = diagram.processes[0]?.elements ?? []
		expect(els.filter((e) => e.type === "task").map((e) => [e.id, e.name])).toEqual([
			["task", "Record offer"],
			["task_2", "Order laptop"],
			["task_3", "Grant access"],
		])
		expect(els.filter((e) => e.type === "endEvent").map((e) => [e.id, e.name])).toEqual([
			["done", "Approved"],
			["done_2", "Rejected"],
		])
		expect(problems.map((p) => p.message)).toContain(
			'"task" on line 1 is a different node; this one is "task_2"',
		)
		// Restated exactly, a node is the same node, without a problem.
		expect(parseProcessText("s[start] > a[task A]\na[task A] > e[end]").problems).toEqual([])
	})

	it("attaches a boundary that reuses its host's id to that host", () => {
		// gemma-4, golden prompt 02.
		const text = [
			"s[start] > pay[service Process payment] > done[end Paid]",
			"pay[boundary:error Payment failed | on=pay] > failed[end:error Failure notified]",
		].join("\n")
		const els = elements(text)
		expect(els.find((e) => e.id === "pay_2")).toMatchObject({
			type: "boundaryEvent",
			attachedTo: "pay",
		})
		expect(flows(text).some((f) => f.from === "pay_2" && f.to === "failed")).toBe(true)
	})

	it("keeps the earlier node when a line starts by restating it differently", () => {
		// glm-4.7-flash, golden prompt 01: the model revised \`validate\` into a gateway.
		const text = [
			"start[start Order created] > validate[user Validate order]",
			"validate[xor Failed validation?] > notify[service Notify ops] > done[end Done]",
		].join("\n")
		const els = elements(text)
		expect(els.find((e) => e.id === "validate")?.type).toBe("userTask")
		expect(els.some((e) => e.id === "validate_2")).toBe(false)
		expect(flows(text).some((f) => f.from === "validate" && f.to === "notify")).toBe(true)
	})

	it("ignores a restatement whose kind is not a kind", () => {
		// gemma-4, golden prompts 10 and 13.
		const text =
			"s[start] > and[and] > t[task T] > e[end]\nand > u[task U] > e\nand[kind and]\ns[id=s kind=start]"
		const { diagram, problems } = parseProcessText(text)
		const ids = diagram.processes[0]?.elements.map((e) => e.id)
		expect(ids).toEqual(expect.arrayContaining(["s", "and", "t", "e", "u"]))
		expect(ids).not.toContain("and_2")
		expect(ids).not.toContain("s_2")
		expect(problems.map((p) => p.line)).toEqual([3, 4])
	})

	it("accepts a second arrow after an edge label", () => {
		const text = "s[start] > g[xor Ok?]\ng >(No: default) > b[task B] > e[end]\ng >(Yes: ok) e"
		expect(parseProcessText(text).problems).toEqual([])
		expect(flows(text).find((f) => f.to === "b")).toMatchObject({ from: "g", isDefault: true })
	})

	it("keeps only one default per gateway, and none off a parallel gateway", () => {
		const text = [
			"s[start] > g[xor]",
			"g >(default) a[end]",
			"g >(default) b[end]",
			"s2[start:message] > p[and]",
			"p >(default) c[end]",
			"p > d[end]",
		].join("\n")
		const { problems } = parseProcessText(text)
		expect(problems.map((p) => p.line)).toEqual([3, 5])
		expect(flows(text).filter((f) => f.isDefault)).toHaveLength(1)
	})

	it("reads non-interrupting boundaries and job types", () => {
		const text =
			"s[start] > t[service Poll | job=report.poll] > e[end]\nw[boundary:timer Late | on=t, nonint] > f[end]"
		const els = elements(text)
		expect(els.find((e) => e.id === "t")?.jobType).toBe("report.poll")
		expect(els.find((e) => e.id === "w")).toMatchObject({ attachedTo: "t", interrupting: false })
	})

	it("never draws a node that is not on a path from the start (KYC, Drop)", () => {
		// A describe-to-diagram answer for "Generate a KYC process for a bank": the
		// boundary names a host never declared, and the decision has one branch.
		const text = [
			"# KYC process",
			"start[start:kyc Start KYC] > collect[user Collect data] > verify[rule Verify data] > enrich[service Enrich customer profile] > status[xor Status approved?]",
			"status > done[end]",
			"gov[boundary:error Governance check failed | on=governance] > cancel[end:error KYC cancelled]",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		const process = diagram.processes[0]
		expect(process?.elements.map((e) => e.id)).toEqual([
			"start",
			"collect",
			"verify",
			"enrich",
			"done",
		])
		expect(process?.elements[0]?.name).toBe("Start KYC")
		expect(process?.flows.map((f) => [f.from, f.to])).toEqual([
			["start", "collect"],
			["collect", "verify"],
			["verify", "enrich"],
			["enrich", "done"],
		])
		expect(problems.map((p) => p.message)).toEqual([
			'unknown trigger "kyc" for "start"; ignored, the name already says it',
			'"status" has only one branch; gateway removed',
			'boundary "gov" is on "governance", which is never declared; left out',
			'"gov" was left out; flow gov > cancel left out',
			'"cancel" is not connected to a start event; left out',
		])
	})

	it("continues a path that stops short with the fragment written after it", () => {
		// glm-4.7-flash, golden prompt 13: the arrow into the gateway is missing.
		const text = [
			"s[start Order received] > pick[task Pick items] > label[task Print label]",
			"gw[xor Ready?] > dispatch[service Dispatch package] > done[end Order fulfilled]",
			"t[catch:timer Too late] > late[task Chase]",
		].join("\n")
		const { diagram, fixes, problems } = parseProcessText(text)
		expect(fixes).toContain('connected "label" to "gw", which nothing led to')
		// A loose event is not guessed at.
		expect(problems.map((p) => p.message)).toContain(
			'"t" is not connected to a start event; left out',
		)
		const ids = diagram.processes[0]?.elements.map((e) => e.id)
		expect(ids).toContain("dispatch")
		expect(ids).not.toContain("late")
	})

	it("connects a start event left on its own to the first path", () => {
		const { fixes } = parseProcessText("s[start Begun]\na[task A] > e[end Done]")
		expect(fixes).toEqual(['connected start event "s" to "a"'])
	})

	it("splits the flows out of a task with a gateway: xor when labelled, else and", () => {
		const text = [
			"s[start] > review[user Review claim]",
			"review >(Approved) pay[task Pay] > e[end Paid]",
			"review >(Rejected) e2[end Rejected]",
			"s2[start:message Update] > both[task Record update]",
			"both > a[task A] > e3[end Done]",
			"both > b[task B] > e3",
		].join("\n")
		const { diagram } = parseProcessText(text)
		const els = new Map(diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("review_split")).toMatchObject({
			type: "exclusiveGateway",
			name: "Review claim outcome?",
		})
		expect(els.get("both_split")?.type).toBe("parallelGateway")
		expect(els.get("e3_join")?.type).toBe("parallelGateway")
		const out = flows(text).filter((f) => f.from === "review_split")
		expect(out.map((f) => [f.to, f.condition, f.isDefault])).toEqual([
			["pay", '= reviewClaimOutcome = "Approved"', undefined],
			["e2", undefined, true],
		])
	})

	it("gives a decision a default and every other branch a condition", () => {
		const text = [
			"s[start] > g[xor Order valid?]",
			"g >(Yes: order is valid) a[end Accepted]",
			"g >(No: order is not valid) b[end Refused]",
			"s2[start:message] > h[xor Size?]",
			"h >(Big: size > 10) c[end Big]",
			"h >(Small: size <= 10) d[end Small]",
			"s3[start:timer] > p[and] > x[task X] > e[end Done]",
			"p >(Yes: ok) y[task Y] > e",
		].join("\n")
		const byTarget = new Map(flows(text).map((f) => [f.to, f]))
		expect(byTarget.get("a")).toMatchObject({ condition: "= orderValid = true" })
		expect(byTarget.get("b")).toMatchObject({ isDefault: true })
		expect(byTarget.get("b")?.condition).toBeUndefined()
		// Every branch had a condition: the last becomes the default.
		expect(byTarget.get("c")).toMatchObject({ condition: "= size > 10" })
		expect(byTarget.get("d")).toMatchObject({ isDefault: true })
		expect(byTarget.get("d")?.condition).toBeUndefined()
		// A parallel split decides nothing: no condition, no label.
		expect(byTarget.get("y")?.condition).toBeUndefined()
		expect(byTarget.get("y")?.name).toBeUndefined()
	})

	it("names what the model left unnamed", () => {
		const els = elements(
			"s[start] > check_order[task] > g[xor]\ng >(Yes: ok) e[end]\ng >(No: default) e2[end]",
		)
		expect(els.map((e) => e.name)).toEqual(["S", "Check order", "G?", "E", "E2"])
	})

	it("makes an event gateway that waits for one event a catch event", () => {
		// gpt-oss-20b, golden prompt 05.
		const text =
			"start[start Order placed] > wait[eventgw Payment confirmed] > ship[task Ship order] > end[end Order shipped]"
		const { diagram, problems } = parseProcessText(text)
		expect(diagram.processes[0]?.elements.find((e) => e.id === "wait")).toMatchObject({
			type: "intermediateCatchEvent",
			eventType: "message",
		})
		expect(problems.map((p) => p.message)).toEqual([
			'"wait" waits for only one event; made it a message catch event',
		])
		// Before a catch event it is only a detour, and goes.
		const detour = "s[start] > g[eventgw] > w[catch:timer 5 minutes] > e[end Done]"
		expect(elements(detour).map((e) => e.id)).toEqual(["s", "w", "e"])
	})

	it("leads a branch drawn into a boundary event to the boundary's handler", () => {
		// glm-4.7-flash, golden prompt 01.
		const text = [
			"start[start Order received] > check[xor Order valid?]",
			"check >(Yes: default) ship[service Ship order] > done[end Order shipped]",
			"check >(No: order invalid) fail[boundary:error Validation failed | on=ship] > notify[send Notify #ops on Slack] > sent[end Notification sent]",
		].join("\n")
		const { diagram } = parseProcessText(text)
		const process = diagram.processes[0]
		// The decision keeps both branches…
		expect(process?.flows.filter((f) => f.from === "check").map((f) => f.to)).toEqual([
			"ship",
			"notify_join",
		])
		// …and the boundary still leads to the same handler.
		expect(process?.elements.find((e) => e.id === "fail")).toMatchObject({ attachedTo: "ship" })
		expect(process?.flows.find((f) => f.from === "fail")?.to).toBe("notify_join")
	})

	describe("a boundary leads only to its handling; the work goes on from the task", () => {
		const from = (text: string, id: string) =>
			flows(text)
				.filter((f) => f.from === id)
				.map((f) => f.to)

		it("moves the work written through the boundary onto the task", () => {
			// The drop draft for "read github issues …, count the open ones, post the number to slack".
			const text = [
				"start[start Start] > read[service Read github issues] > err[boundary:error API error | on=read] > handle[task Handle failure] > fail[end API error]",
				"err > calc[task Calculate count of open issues] > post[service Post the number to slack] > done[end Done]",
			].join("\n")
			const { fixes } = parseProcessText(text)
			expect(from(text, "read")).toEqual(["calc"])
			expect(from(text, "err")).toEqual(["handle"])
			expect(elements(text).some((e) => e.type === "parallelGateway")).toBe(false)
			expect(fixes).toContain(`moved err > calc onto "read": a boundary leads only to its handling`)
		})

		it("keeps the way out named for the handling, written second", () => {
			const text = [
				"start[start Start] > read[service Read issues]",
				"err[boundary:error API error | on=read] > calc[task Count issues] > done[end Done]",
				"err > alert[send Alert the team] > failed[end Failed]",
			].join("\n")
			expect(from(text, "read")).toEqual(["calc"])
			expect(from(text, "err")).toEqual(["alert"])
		})

		it("replaces the bare end the task led to", () => {
			const text = [
				"start[start Start] > read[service Read issues] > completed[end]",
				"err[boundary:error API error | on=read] > handle[task Handle failure] > failed[end Failed]",
				"err > calc[task Count issues] > done[end Done]",
			].join("\n")
			expect(from(text, "read")).toEqual(["calc"])
			expect(elements(text).map((e) => e.id)).not.toContain("completed")
		})

		it("leaves a boundary whose ways out all handle it", () => {
			const text = [
				"start[start Start] > pay[service Pay] > done[end Done]",
				"err[boundary:error Payment failed | on=pay] > notify[send Notify customer] > a[end Notified]",
				"err > log[task Log the failure] > b[end Logged]",
			].join("\n")
			expect(from(text, "pay")).toEqual(["done"])
			expect(elements(text).find((e) => e.id === "err_split")?.type).toBe("parallelGateway")
		})
	})

	it("reads a FEEL expression into a script task", () => {
		const text =
			'start[start Start] > calc[task Count open issues | result=openIssues feel=count(issues[state = "open"])] > done[end Done]'
		const { diagram, problems } = parseProcessText(text)
		expect(problems).toEqual([])
		const calc = diagram.processes[0]?.elements.find((e) => e.id === "calc")
		expect(calc).toMatchObject({
			type: "scriptTask",
			script: '= count(issues[state = "open"])',
			resultVariable: "openIssues",
		})
		const xml = Bpmn.export(expand(diagram))
		expect(xml).toContain(
			'<zeebe:script expression="= count(issues[state = &quot;open&quot;])" resultVariable="openIssues"',
		)
		expect(
			compactify(Bpmn.parse(xml)).processes[0]?.elements.find((e) => e.id === "calc"),
		).toMatchObject({
			script: '= count(issues[state = "open"])',
			resultVariable: "openIssues",
		})
	})

	it("keeps one blank start event", () => {
		// gemma-4, golden prompt 12: a legend of the ids after the diagram.
		const text = [
			"start[start Application received] > check[task Check] > done[end Done]",
			"id[start start]",
			"id[check rule]",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		const starts = diagram.processes[0]?.elements.filter((e) => e.type === "startEvent")
		expect(starts?.map((e) => e.id)).toEqual(["start"])
		expect(problems.map((p) => p.message)).toContain('"id" is a second blank start event; left out')
	})

	it("never loops without a way out", () => {
		// glm-4.7-flash, golden prompt 15: a node restated after an arrow is a flow to itself.
		const text =
			"s[start] > poll[task Poll] > wait[catch:timer 2 minutes] > wait[catch:timer 2 minutes]"
		const { diagram, problems } = parseProcessText(text)
		expect(diagram.processes[0]?.flows.some((f) => f.from === f.to)).toBe(false)
		expect(problems.map((p) => p.message)).toContain(
			"a flow cannot lead back to where it starts; flow wait > wait left out",
		)
		// A loop whose only way out was never written gets one at its decision.
		const loop = "s[start] > a[task Try] > g[xor Done?]\ng >(No: default) a"
		const { fixes } = parseProcessText(loop)
		expect(fixes).toContain('added an exit from the loop at "g" to end event "g_end"')
		expect(flows(loop).find((f) => f.to === "g_end")).toMatchObject({ from: "g" })
	})

	it("drops the flows back when parallel branches loop into their own split", () => {
		// glm-4.7-flash, golden prompt 08.
		const text = [
			"start[start Offer signed] > account[task Create account] > and[and Parallel tasks]",
			"and >(item1) it[task Set up IT] > and",
			"and >(item2) facilities[task Set up facilities] > and",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		const process = diagram.processes[0]
		expect(problems.map((p) => p.message)).toContain(
			"flow it > and loops with no way out; left out",
		)
		// Every node now reaches an end event.
		for (const id of ["it", "facilities"]) {
			const next = process?.flows.find((f) => f.from === id)?.to ?? ""
			expect(process?.elements.find((e) => e.id === next)?.type).toBe("endEvent")
		}
	})

	it("makes waits that leave the same task a race, with an event gateway", () => {
		// glm-4.7-flash, golden prompt 15.
		const text = [
			"start[start Poll started] > poll[send Poll external system]",
			"poll > timeout[catch:timer 0:PT5M] > fail[end Poll failed]",
			"poll > get[receive Report from external system] > done[end Poll successful]",
		].join("\n")
		const { diagram, fixes } = parseProcessText(text)
		const els = new Map(diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(fixes).toContain('split the flows out of "poll" with event gateway "poll_split"')
		expect(els.get("poll_split")?.type).toBe("eventBasedGateway")
		expect(els.get("get")).toMatchObject({ type: "intermediateCatchEvent", eventType: "message" })
		expect(els.get("timeout")).toMatchObject({ eventType: "timer" })
	})

	it("gives a catch or boundary event written without a trigger a message trigger", () => {
		// gpt-oss-20b, golden prompt 05: `wait[catch Payment confirmed]`.
		const text = [
			"s[start Order placed] > wait[catch Payment confirmed] > ship[task Ship order] > e[end Shipped]",
			"cancel[boundary Order cancelled | on=ship] > c[end Cancelled]",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		const els = new Map(diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("wait")).toMatchObject({ type: "intermediateCatchEvent", eventType: "message" })
		expect(els.get("cancel")).toMatchObject({ type: "boundaryEvent", eventType: "message" })
		expect(problems.map((p) => p.message)).toEqual([
			'"wait" waits for nothing in particular; made it a message event',
			'"cancel" waits for nothing in particular; made it a message event',
		])
	})

	it("makes a catch event named for a call it makes a service task", () => {
		// glm-4.7-flash, golden prompt 24.
		const text =
			"s[start Upload received] > queue[event catch Send to SQS] > wait[catch Reply received] > e[end Done]"
		const { diagram, problems } = parseProcessText(text)
		const els = new Map(diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("queue")).toMatchObject({ type: "serviceTask", name: "Send to SQS" })
		expect(els.get("wait")).toMatchObject({ type: "intermediateCatchEvent", eventType: "message" })
		expect(problems.map((p) => p.message)).toEqual([
			'"queue" is named for a call it makes, "Send to SQS"; made it a service task',
			'"wait" waits for nothing in particular; made it a message event',
		])
	})

	it("closes a bracket left open where the name ends", () => {
		// glm-4.7-flash, golden prompts 16 and 26.
		const text = [
			"start[start HR) > fetch[service Fetch issues] > done[end Done]",
			"fetch > page[service Create page] > end[end Page created",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		const els = new Map(diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("start")).toMatchObject({ type: "startEvent", name: "HR" })
		expect(els.get("end")).toMatchObject({ type: "endEvent", name: "Page created" })
		expect(problems.map((p) => p.message)).toEqual([
			'"start[" is not closed; closed it where its name ends',
			'"end[" is not closed; closed it where its name ends',
		])
	})

	it("reads an id declared again after an arrow, with a name of several words, as a new node", () => {
		// glm-4.7-flash, golden prompt 20.
		const text =
			"s[start New ticket] > send[task Summarise ticket] > send[post Slack message to #support] > e[end Done]"
		const { diagram } = parseProcessText(text)
		expect(diagram.processes[0]?.elements.map((e) => e.id)).toEqual(["s", "send", "send_2", "e"])
		expect(diagram.processes[0]?.flows.map((f) => `${f.from}>${f.to}`)).toContain("send>send_2")
	})

	it("reads numbers written as ids, a line starting with an arrow, and a space before a label", () => {
		// glm-4.7-flash, golden prompts 27, 26 and 12.
		const numbers = parseProcessText(
			"s[start Go] > 1[service List runs] > 2[xor Any?]\n2 >(Yes: n > 0) 3[service Post list] > e[end Done]\n2 > (No: default) e",
		)
		expect(numbers.diagram.processes[0]?.elements.map((e) => e.id)).toEqual(
			expect.arrayContaining(["s", "n1", "n2", "n3", "e"]),
		)
		// A numbered list is prose, not ids
		const list = parseProcessText("1. s[start Go] > e[end Done]")
		expect(list.diagram.processes[0]?.elements.map((e) => e.id)).not.toContain("n1")
		expect(list.problems[0]?.message).toMatch(/^expected a node id/)
		expect(numbers.problems.map((p) => p.message)).toEqual([
			'"1" is not an id; read as "n1"',
			'"2" is not an id; read as "n2"',
			'"2" is not an id; read as "n2"',
			'"3" is not an id; read as "n3"',
			'"2" is not an id; read as "n2"',
		])
		expect(
			numbers.diagram.processes[0]?.flows.find((f) => f.from === "n2" && f.isDefault),
		).toMatchObject({
			isDefault: true,
		})
		const wrapped = parseProcessText("s[start Go] > write[service Write page]\n> stop[end Done]")
		expect(wrapped.diagram.processes[0]?.flows.map((f) => `${f.from}>${f.to}`)).toEqual([
			"s>write",
			"write>stop",
		])
		expect(wrapped.problems.map((p) => p.message)).toEqual([
			'the line starts with ">"; read it as continuing "write"',
		])
	})

	it("reads a kind and a name without brackets after an arrow, not at the start of a line", () => {
		// glm-4.7-flash, golden prompt 21.
		const r = parseProcessText(
			"s[start Lead] > gs[service Append row] > xor Notify sales?\nxor >(Yes: isNew) t[send Notify] > end Lead added\nxor >(No: default) end",
		)
		const els = new Map(r.diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("xor")).toMatchObject({ type: "exclusiveGateway", name: "Notify sales?" })
		expect(els.get("end")).toMatchObject({ type: "endEvent", name: "Lead added" })
		expect(r.problems.map((p) => p.message)).toContain(
			'"xor …" has no brackets; read it as declaring "xor"',
		)
		// At the start of a line, it stays prose
		expect(parseProcessText("end of the answer").problems[0]?.message).toMatch(/^expected ">"/)
	})

	it("makes a pass-through and node named like a step a task, and removes pass-throughs a removal leaves", () => {
		// glm-4.7-flash, golden prompt 13
		const text = [
			"s[start Order] > a[and] > b[and Pack into box] > c[service Ship] > e[end Done]",
			"a > h[xor Wait?] > b",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		const els = new Map(diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("b")).toMatchObject({ type: "task", name: "Pack into box" })
		expect(els.has("a")).toBe(false)
		expect(problems.map((p) => p.message)).toContain(
			'"b" is a gateway with one way in and out, named like a step; made it a task',
		)
	})

	it("reads a step named for each or every item as run per item, but not every day", () => {
		// glm-4.7-flash, golden prompt 06
		const r = parseProcessText(
			"s[start Go] > mail[service Send email to each stakeholder] > report[service Report sales every day] > e[end Done]",
		)
		const els = new Map(r.diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("mail")?.multiInstance).toEqual({
			collection: "=stakeholders",
			element: "stakeholder",
		})
		expect(els.get("report")?.multiInstance).toBeUndefined()
		expect(r.fixes).toContain('"mail" runs once per stakeholder, over the list "stakeholders"')
	})

	it("splits the unlabelled outcomes of a DMN decision with an xor", () => {
		// glm-4.7-flash, golden prompt 12
		const r = parseProcessText(
			"s[start Go] > decide[rule Credit check]\ndecide > ok[user Approve loan] > e[end Approved]\ndecide > no[user Reject loan] > f[end Rejected]",
		)
		const split = r.diagram.processes[0]?.elements.find((e) => e.id === "decide_split")
		expect(split?.type).toBe("exclusiveGateway")
	})

	it("runs a row of steps between two and nodes in parallel", () => {
		// glm-4.7-flash, golden prompt 13
		const r = parseProcessText(
			"s[start Order] > fork[and Start work] > pick[service Pick items] > pack[service Pack box] > label[service Print label] > joined[and Ready] > ship[send Dispatch] > e[end Done]",
		)
		const flows = r.diagram.processes[0]?.flows.map((f) => `${f.from}>${f.to}`) ?? []
		for (const step of ["pick", "pack", "label"]) {
			expect(flows).toContain(`fork>${step}`)
			expect(flows).toContain(`${step}>joined`)
		}
		expect(flows).not.toContain("pick>pack")
	})

	it("makes a catch event on a task a boundary, and a gateway with each= a task run per item", () => {
		// glm-4.7-flash, golden prompts 15 and 06
		const r = parseProcessText(
			[
				"s[start Go] > poll[service Poll system] > late[catch:timer | on=poll after=PT5M] > flag[user Flag for follow-up] > e[end Done]",
				"s > every[and Process every recipient | each=recipients] > poll",
			].join("\n"),
		)
		const els = new Map(r.diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("late")).toMatchObject({ type: "boundaryEvent", attachedTo: "poll" })
		expect(r.diagram.processes[0]?.flows.some((f) => f.from === "poll" && f.to === "late")).toBe(
			false,
		)
		expect(els.get("every")).toMatchObject({
			type: "task",
			multiInstance: { collection: "=recipients" },
		})
		// On anything but a task, a catch event stays one
		const start = parseProcessText(
			"s[start Order placed] > w[catch:message Paid | on=s] > ship[service Ship] > e[end Done]",
		)
		expect(start.diagram.processes[0]?.elements.find((x) => x.id === "w")?.type).toBe(
			"intermediateCatchEvent",
		)
	})

	it("puts a boundary without on= on the one task drawn into it", () => {
		// glm-4.7-flash, golden prompt 06
		const r = parseProcessText(
			"s[start Go] > send[service Send email] > ok[end Sent]\nsend > wait[boundary:timer Wait 60s] > done[end Dropped]",
		)
		const wait = r.diagram.processes[0]?.elements.find((e) => e.id === "wait")
		expect(wait).toMatchObject({ attachedTo: "send", timerDuration: "PT60S" })
		expect(r.fixes).toContain('put boundary "wait" on "send", the task drawn into it')
		expect(r.problems).toEqual([])
	})

	it("makes an event with after= a timer, and reads a lower-case ISO duration", () => {
		// glm-4.7-flash, change case 02
		const r = parseProcessText(
			"s[start Go] > pay[service Process payment] > e[end Done]\ndelay[boundary:error Timeout | on=pay after=p1d] > t[end Payment timed out]",
		)
		const delay = r.diagram.processes[0]?.elements.find((e) => e.id === "delay")
		expect(delay).toMatchObject({ eventType: "timer", timerDuration: "P1D", attachedTo: "pay" })
		expect(r.problems.map((p) => p.message)).toEqual([
			'"delay" waits p1d, which only a timer does; made it a timer event',
		])
	})

	it("reads each= as a step run once per item, and a timer's duration from after= or its name", () => {
		// glm-4.7-flash, golden prompts 06 and 15
		const text = [
			"s[start Go] > mail[send Email stakeholder | each=stakeholders] > poll[service Poll report] > e[end Done]",
			"late[boundary:timer No reply in 5 minutes on=poll] > flag[user Flag for follow-up] > f[end Flagged]",
			"mail > wait[catch:timer Cool down | after=2h] > e",
		].join("\n")
		const { diagram, problems } = parseProcessText(text)
		expect(problems).toEqual([])
		const els = new Map(diagram.processes[0]?.elements.map((e) => [e.id, e]))
		expect(els.get("mail")?.multiInstance).toEqual({
			collection: "=stakeholders",
			element: "stakeholder",
		})
		expect(els.get("late")).toMatchObject({ attachedTo: "poll", timerDuration: "PT5M" })
		expect(els.get("wait")?.timerDuration).toBe("PT2H")

		const defs = expand(diagram)
		const xml = Bpmn.export(defs)
		expect(xml).toContain('inputCollection="=stakeholders" inputElement="stakeholder"')
		expect(xml).toContain("<bpmn:timeDuration>PT5M</bpmn:timeDuration>")
		const back = compactify(Bpmn.parse(xml)).processes[0]?.elements
		expect(back?.find((e) => e.id === "mail")?.multiInstance?.collection).toBe("=stakeholders")
		expect(back?.find((e) => e.id === "late")?.timerDuration).toBe("PT5M")
	})

	it("reads an id written with spaces before its bracket as one id", () => {
		// glm-4.7-flash, golden prompt 17.
		const text =
			"s[start Refund requested] > call back[service Stripe refund] > e[end Refunded]\ncall_back > e"
		const { diagram, problems } = parseProcessText(text)
		expect(diagram.processes[0]?.elements.map((e) => e.id)).toEqual(["s", "call_back", "e"])
		expect(problems.map((p) => p.message)).toContain(
			'"call back" is not an id; read as "call_back"',
		)
	})

	it("makes a link event in a path a plain event", () => {
		// glm-4.7-flash, golden prompt 11.
		const text =
			"s[start Order] > got[event:link Address received] > ship[service Ship order] > e[end Shipped]"
		const { diagram, problems } = parseProcessText(text)
		const got = diagram.processes[0]?.elements.find((e) => e.id === "got")
		expect(got).toMatchObject({ type: "intermediateThrowEvent", name: "Address received" })
		expect(got?.eventType).toBeUndefined()
		expect(problems.map((p) => p.message)).toEqual([
			'"got" cannot be a link event here; made it a plain event',
		])
	})

	it("keeps the rules lintDiagram checks, whatever the model wrote", () => {
		const recommended = resolveBpmnlintConfig({ extends: "bpmnlint:recommended" })
		const answers = [
			EXAMPLE,
			"start[start:kyc Start KYC] > collect[user Collect data] > status[xor Status approved?]\nstatus > done[end]\ngov[boundary:error Failed | on=governance] > cancel[end:error Cancelled]",
			"s[start] > a[task A] > b[task B]\na > c[task C]\nb > m[xor Merge?]\nc > m\nm >(ok) d[task D]\nm > a",
			"x[task X] > y[xor Y?]\ny >(Yes: prose here) z[end]\ny >(No: more prose) z",
			"s[start Go]\nt[catch:timer Wait] > u[task U]\nv[user V] > w",
		]
		for (const answer of answers) {
			// Lint rules are under test; a timer without a time is a deploy error, not a lint one.
			const defs = expand(parseProcessText(answer).diagram, { validate: false })
			const findings = lintDiagram(defs, { bpmnlint: recommended }).diagnostics.filter(
				(d) => d.category === "flow" || d.category === "naming" || d.category === "feel",
			)
			expect(
				findings.filter((d) => d.severity !== "info").map((d) => `${d.id}: ${d.message}`),
				answer,
			).toEqual([])
		}
	})

	it("reads a path wrapped onto the next line after its arrow (glm, edit 10)", () => {
		const text = [
			"s[start Go] > a[user Fix issue] >",
			"",
			"r[xor Reproducible?]",
			"r >(Yes: default) e[end Done]",
			"r >(No: reproduced = false)",
			"a",
		].join("\n")
		const { problems } = parseProcessText(text)
		expect(problems).toEqual([])
		expect(flows(text).map((f) => `${f.from}>${f.to}`)).toEqual(
			expect.arrayContaining(["a>r", "r>e", "r>a_join"]),
		)
	})

	it("reads a last line that ends in an arrow without it", () => {
		const { problems } = parseProcessText("s[start Go] > a[task A] > e[end Done] >")
		expect(problems).toEqual([
			{ line: 1, message: 'the line ends with ">" and nothing follows; read without it' },
		])
		expect(elements("s[start Go] > a[task A] > e[end Done] >").map((e) => e.id)).toEqual([
			"s",
			"a",
			"e",
		])
	})

	it("ignores a note after the last node of a line (glm, edit 10)", () => {
		const text =
			"s[start Go] > r[xor Reproducible?]      (ADDED)\nr >(Yes: ok) e[end Done]\nr >(No) x[end Dropped]"
		const { problems } = parseProcessText(text)
		expect(problems).toEqual([{ line: 1, message: 'ignored the note "(ADDED)"' }])
		expect(elements(text).find((e) => e.id === "r")?.type).toBe("exclusiveGateway")
	})

	it("reads a second bar in the attributes as a separator (glm, edit 02)", () => {
		const text =
			"s[start Go] > pay[service Pay] > e[end Done]\nt[boundary:timer Late | on=pay | nonint] > l[end Late]"
		expect(parseProcessText(text).problems).toEqual([])
		expect(elements(text).find((e) => e.id === "t")).toMatchObject({
			attachedTo: "pay",
			interrupting: false,
		})
	})

	it("makes a gateway kind used as an id, never declared, that gateway (glm, edit 05)", () => {
		const text =
			"s[start Go] > pick[user Pick] > and\nand > pack[user Pack] > dispatch[user Dispatch]\nand > label[service Label] > dispatch\ndispatch > e[end Done]"
		const and = elements(text).find((e) => e.id === "and")
		expect(and?.type).toBe("parallelGateway")
		expect(and?.name).toBeUndefined()
	})

	it("never produces a diagram expand rejects", () => {
		const nasty = [
			"Flow_1[start] > Process_1[task] > start[task]",
			"start > start_end[end]",
			"Process_1 > Process_1",
			"# 123 title",
		].join("\n")
		const { diagram } = parseProcessText(nasty)
		expect(() => expand(diagram)).not.toThrow()
	})
})

describe("parseProcessText questions", () => {
	const questions = (text: string) => parseProcessText(text).questions

	it("asks nothing about the guide's own example", () => {
		expect(questions(EXAMPLE)).toEqual([])
	})

	it("asks what decides a branch whose condition it made up", () => {
		const [q, ...rest] = questions(
			"s[start Go] > ok[xor Status approved?]\nok >(Yes: it is fine) a[task Ship]\nok >(No) b[task Cancel]",
		)
		expect(rest).toEqual([])
		expect(q).toEqual({
			elementId: "ok",
			text: '"Status approved?" decides on "statusApproved", a variable the diagram made up. What data decides it?',
			options: [],
			draft: 'At "Status approved?", decide on ',
		})
	})

	it("asks about a default it had to pick, offering the other branches", () => {
		const [q] = questions(
			's[start Go] > c[xor Channel?]\nc >(Mail: channel = "mail") m[task Send letter]\nc >(Phone: channel = "phone") p[task Call]',
		)
		expect(q?.text).toBe(
			'When no condition at "Channel?" holds, it takes "Phone". Is that the right fallback?',
		)
		expect(q?.options).toEqual([
			{ label: "Mail", change: 'At "Channel?", make "Mail" the default branch.' },
		])
	})

	it("does not ask about a default that reads as otherwise", () => {
		expect(
			questions("s[start Go] > c[xor Big?]\nc >(Yes: amount > 5) a[task A]\nc >(No) b[task B]"),
		).toEqual([])
	})

	it("asks whether branches it split in parallel are meant to run together", () => {
		const [q] = questions(
			"s[start Go] > a[task Pack]\na > b[task Print label]\na > c[task Invoice]",
		)
		expect(q?.text).toBe(
			'After "Pack", "Print label" and "Invoice" run at the same time. Is that right?',
		)
		expect(q?.options.map((o) => o.label)).toEqual(["Only one of them", "One after the other"])
		expect(q?.options[0]?.change).toBe(
			'After "Pack", only one of "Print label" and "Invoice" happens: decide which with an xor gateway.',
		)
	})

	it("asks what happens otherwise at a question answered one way only", () => {
		const [q] = questions("s[start Go] > ok[xor In stock?] > ship[task Ship] > e[end Done]")
		expect(q).toMatchObject({
			elementId: "ok",
			text: '"In stock?" had only one way to go, so it was removed. What happens otherwise?',
			draft: 'At "In stock?", otherwise ',
		})
	})

	it("asks where a task it left out belongs", () => {
		const [q] = questions(
			"s[start Go] > a[task A] > e[end Done]\nt[catch:timer Wait] > x[task Remind]",
		)
		expect(q).toMatchObject({ elementId: "x", draft: 'Put "Remind" after ' })
	})

	it("asks when a loop it had to end should end", () => {
		const q = questions("s[start Go] > a[task Try] > r[xor Retry?]\nr >(Yes) a").find(
			(x) => x.elementId === "r",
		)
		expect(q?.draft).toBe('Leave the loop at "Retry?" when ')
	})

	it("asks what an event written without a trigger waits for", () => {
		const [q] = questions("s[start Go] > w[catch Payment in] > e[end Done]")
		expect(q?.options.map((o) => o.label)).toEqual(["A timer", "A signal", "Nothing"])
		expect(q?.options[0]?.change).toBe('"Payment in" waits for a timer, not a message.')
	})

	it("asks the same at the end of a stream", () => {
		const stream = createProcessTextStream()
		stream.push("s[start Go] > a[task Pack]\na > b[task Print]\na > c[task Bill]\n")
		expect(stream.end().questions).toHaveLength(1)
	})
})

describe("createProcessTextStream", () => {
	it("draws each finished line and leaves the unfinished one for later", () => {
		const stream = createProcessTextStream()
		expect(stream.push("# Order\ns[start Placed] > a[user Che")).toBeNull()
		const first = stream.push("ck order] > b[end Done]\nb")
		expect(first?.processes[0]?.flowElements.map((e) => e.id)).toEqual(["s", "a", "b"])
		// The trailing "b" is an unterminated line: nothing new yet.
		expect(stream.push("")).toBeNull()
		const result = stream.end()
		expect(result.problems).toEqual([])
		expect(result.diagram.processes[0]?.name).toBe("Order")
	})

	it("waits for a node that is referenced before it is declared", () => {
		const stream = createProcessTextStream()
		const frame = stream.push("s[start] > g[xor Ok?]\ng >(Yes: ok) later\n")
		expect(frame?.processes[0]?.sequenceFlows).toHaveLength(1)
		stream.push("later[end Done]\n")
		expect(stream.end().diagram.processes[0]?.flows.map((f) => f.to)).toContain("later")
	})

	it("produces the same result as parseProcessText", () => {
		const stream = createProcessTextStream()
		for (const ch of EXAMPLE) stream.push(ch)
		expect(stream.end()).toEqual(parseProcessText(EXAMPLE))
	})
})

describe("forms, mappings and platform version", () => {
	const CHAT =
		"start[start Task received | form=ai-agent-chat-initial-request] > fb[user User Feedback | form=ai-agent-chat-user-feedback in.responseText=agent.responseText] > e[end Done]"

	function xmlOf(text: string): string {
		return Bpmn.export(expand(parseProcessText(text).diagram))
	}

	it("reads form= and in. into formId and inputs, with no problems", () => {
		const { diagram, problems } = parseProcessText(CHAT)
		expect(problems).toEqual([])
		const [start, fb] = diagram.processes[0]?.elements ?? []
		expect(start?.formId).toBe("ai-agent-chat-initial-request")
		expect(fb?.formId).toBe("ai-agent-chat-user-feedback")
		expect(fb?.inputs).toEqual({ responseText: "=agent.responseText" })
	})

	it("expands to form definitions, zeebe:userTask on the user task, and the input", () => {
		const xml = xmlOf(CHAT)
		expect(xml).toContain('<zeebe:formDefinition formId="ai-agent-chat-initial-request"')
		expect(xml).toContain('<zeebe:formDefinition formId="ai-agent-chat-user-feedback"')
		expect(xml).toContain('<zeebe:input source="=agent.responseText" target="responseText"')
		expect(xml.match(/<zeebe:userTask/g)).toHaveLength(1)
		expect(xml).not.toMatch(/<bpmn:startEvent[^>]*>\s*<bpmn:extensionElements>\s*<zeebe:userTask/)
	})

	it("emits no zeebe:userTask for a user task without a form", () => {
		expect(xmlOf("start[start A] > u[user B] > e[end C]")).not.toContain("zeebe:userTask")
	})

	it("reads out. into outputs", () => {
		const { diagram, problems } = parseProcessText(
			"s[start A] > u[user B | form=f out.approved=decision.ok] > e[end C]",
		)
		expect(problems).toEqual([])
		expect(diagram.processes[0]?.elements[1]?.outputs).toEqual({ approved: "=decision.ok" })
		expect(xmlOf("s[start A] > u[user B | form=f out.approved=decision.ok] > e[end C]")).toContain(
			'<zeebe:output source="=decision.ok" target="approved"',
		)
	})

	it("takes a mapping value up to the next attribute, spaces and = included", () => {
		const text =
			'a[start A] > t[service T | job=work in.x=if a = 1 then "y" else "z" in.n=count(items) result=r] > e[end E]'
		const { diagram, problems } = parseProcessText(text)
		expect(problems).toEqual([])
		const t = diagram.processes[0]?.elements[1]
		expect(t?.inputs).toEqual({
			x: '=if a = 1 then "y" else "z"',
			n: "=count(items)",
		})
		expect(t?.resultVariable).toBe("r")
		expect(t?.jobType).toBe("work")
	})

	it("keeps feel= and mapping values from swallowing each other", () => {
		const { diagram, problems } = parseProcessText(
			"a[start A] > s[script S | in.list=items result=n feel=count(items[state = 1])] > e[end E]",
		)
		expect(problems).toEqual([])
		const s = diagram.processes[0]?.elements[1]
		expect(s?.inputs).toEqual({ list: "=items" })
		expect(s?.script).toBe("= count(items[state = 1])")
		expect(s?.resultVariable).toBe("n")
	})

	it("reads an unspaced = in a mapping value as the next attribute (documented)", () => {
		const { problems } = parseProcessText(
			"a[start A] > t[task T | in.x=if a=1 then 2 else 3] > e[end E]",
		)
		expect(problems.map((p) => p.message).join()).toContain('unknown attribute "a=1"')
	})

	it("reads retries, task headers and user task assignment", () => {
		const { problems, diagram } = parseProcessText(
			"a[start A] > t[service T | job=x retries=3 header.region=eu] > u[user U | assignee=alice groups=ops;qa due=P2D priority=80] > e[end E]",
		)
		expect(problems).toEqual([])
		const xml = Bpmn.export(expand(diagram, { validate: false }))
		expect(xml).toContain('retries="3"')
		expect(xml).toContain('key="region" value="eu"')
		expect(xml).toContain('assignee="alice"')
		expect(xml).toContain('candidateGroups="ops,qa"')
		expect(xml).toContain('dueDate="P2D"')
		expect(xml).toContain('priority="80"')
		const bad = parseProcessText(
			"a[start A] > t[task T | retries=3] > u[service U | assignee=x] > e[end E]",
		)
		expect(bad.problems.map((p) => p.message)).toEqual([
			expect.stringContaining("retries= takes a service or send task"),
			expect.stringContaining("assignee= takes a user task"),
		])
	})

	it("suggests the fix for a doubled =", () => {
		const { problems } = parseProcessText(
			"a[start A] > c[catch:message C | msg=m key==orderId] > e[end E]",
		)
		expect(problems[0]?.message).toContain("did you mean key=orderId")
	})

	it("ignores form= on a kind that cannot have one", () => {
		const { problems, diagram } = parseProcessText("a[start A] > t[service T | form=f] > e[end E]")
		expect(problems.map((p) => p.message).join()).toContain("form=")
		expect(diagram.processes[0]?.elements[1]?.formId).toBeUndefined()
	})

	it("reports a mapping value that is not FEEL, and keeps it", () => {
		const { problems, diagram } = parseProcessText("a[start A] > t[task T | in.x=)(] > e[end E]")
		expect(problems.map((p) => p.message).join()).toContain("in.x")
		expect(diagram.processes[0]?.elements[1]?.inputs?.x).toBe("=)(")
	})

	it("reads the platform version from the header", () => {
		const { diagram, problems } = parseProcessText("# Chat | camunda=8.10\na[start A] > e[end E]")
		expect(problems).toEqual([])
		expect(diagram.processes[0]?.name).toBe("Chat")
		expect(diagram.executionPlatformVersion).toBe("8.10.0")
		const defs = expand(diagram)
		expect(defs.unknownAttributes["modeler:executionPlatform"]).toBe("Camunda Cloud")
		expect(defs.unknownAttributes["modeler:executionPlatformVersion"]).toBe("8.10.0")
		const xml = Bpmn.export(defs)
		expect(xml).toContain('modeler:executionPlatformVersion="8.10.0"')
		expect(xml).toContain("xmlns:modeler=")
	})

	it("marks a diagram without a platform version as Camunda 8 only when gated", () => {
		const { diagram } = parseProcessText("# Chat\na[start A] > e[end E]")
		expect(diagram.executionPlatformVersion).toBeUndefined()
		expect(expand(diagram).unknownAttributes).toEqual({
			"modeler:executionPlatform": "Camunda Cloud",
		})
		expect(Object.keys(expand(diagram, { validate: false }).unknownAttributes)).toEqual([])
	})

	it("reports an unreadable platform version", () => {
		const { problems, diagram } = parseProcessText("# Chat | camunda=latest\na[start A] > e[end E]")
		expect(problems.map((p) => p.message).join()).toContain("camunda=latest")
		expect(diagram.executionPlatformVersion).toBeUndefined()
		expect(diagram.processes[0]?.name).toBe("Chat")
	})

	it("teaches the syntax in one guide line each, and the example still parses", () => {
		expect(PROCESS_TEXT_GUIDE).toContain("form=<form id>")
		expect(PROCESS_TEXT_GUIDE).toContain("in.<name>=<FEEL>")
		expect(PROCESS_TEXT_GUIDE).toContain("| camunda=8.10")
	})
})

describe("ad-hoc sub-processes and notes", () => {
	const BAKEOFF = `# AI Agent Chat With Tools | camunda=8.10
start[start Task to perform received] > run[xor Run agent] > agent[adhoc AI Agent] > fb[user User Feedback] > done[xor User satisfied?]
done >(Yes: userSatisfied) fin[end User satisfied]
done >(No: default) run
users[service Find sample users | inside=agent]
recipes[service Search recipes | inside=agent]
joke[service Get a safe joke | inside=agent]
products[service List sample technology products | inside=agent]
note start: Triggered when a user submits a task for the AI agent.
note agent: This is your agent running certain tasks to reach the goal it was given
note joke: Each task you add represents a capability your agent will have.`

	it("reads adhoc, inside= and note lines without problems", () => {
		const { diagram, problems } = parseProcessText(BAKEOFF)
		expect(problems).toEqual([])
		const process = diagram.processes[0]
		const agent = process?.elements.find((el) => el.id === "agent")
		expect(agent?.type).toBe("adHocSubProcess")
		expect(agent?.children?.elements.map((el) => el.id)).toEqual([
			"users",
			"recipes",
			"joke",
			"products",
		])
		expect(agent?.children?.flows).toEqual([])
		// The children live in the container only, not beside it
		expect(process?.elements.map((el) => el.id)).not.toContain("users")
		expect(process?.notes?.map((n) => n.elementId)).toEqual(["start", "agent", "joke"])
	})

	it("lets the container have flows in and out of the main path", () => {
		const { diagram } = parseProcessText(BAKEOFF)
		const flows = diagram.processes[0]?.flows.map((f) => `${f.from}>${f.to}`)
		expect(flows).toContain("run>agent")
		expect(flows).toContain("agent>fb")
	})

	it("expands to an ad-hoc sub-process of four flowless tools and three associations", () => {
		const defs = expand(parseProcessText(BAKEOFF).diagram)
		const process = defs.processes[0]
		const agent = process?.flowElements.find((el) => el.id === "agent")
		expect(agent?.type).toBe("adHocSubProcess")
		if (agent?.type !== "adHocSubProcess") return
		expect(agent.flowElements.map((el) => el.id)).toEqual(["users", "recipes", "joke", "products"])
		expect(
			agent.flowElements.every((el) => el.incoming.length === 0 && el.outgoing.length === 0),
		).toBe(true)
		expect(agent.sequenceFlows).toEqual([])
		expect(process?.textAnnotations).toHaveLength(3)
		expect(process?.associations.map((a) => a.sourceRef)).toEqual(["start", "agent", "joke"])
		const xml = Bpmn.export(defs)
		expect(xml.match(/<bpmn:association /g)).toHaveLength(3)
		expect(xml.match(/<bpmn:textAnnotation /g)).toHaveLength(3)
		expect(Bpmn.parse(xml).processes[0]?.textAnnotations).toHaveLength(3)
	})

	it("lays the tools out as a grid inside the container, and the notes clear of every shape", () => {
		const defs = expand(parseProcessText(BAKEOFF).diagram)
		const bounds = new Map(
			(defs.diagrams[0]?.plane.shapes ?? []).map((s) => [s.bpmnElement, s.bounds] as const),
		)
		const get = (id: string) => {
			const b = bounds.get(id)
			expect(b, id).toBeDefined()
			return b as NonNullable<typeof b>
		}
		const overlaps = (a: ReturnType<typeof get>, b: ReturnType<typeof get>) =>
			a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
		const tools = ["users", "recipes", "joke", "products"]
		const container = get("agent")
		for (const id of tools) {
			const b = get(id)
			expect(b.x, id).toBeGreaterThanOrEqual(container.x)
			expect(b.y, id).toBeGreaterThanOrEqual(container.y)
			expect(b.x + b.width, id).toBeLessThanOrEqual(container.x + container.width)
			expect(b.y + b.height, id).toBeLessThanOrEqual(container.y + container.height)
		}
		// A landscape 2x2 grid, read row by row
		expect(new Set(tools.map((id) => get(id).x)).size).toBe(2)
		expect(new Set(tools.map((id) => get(id).y)).size).toBe(2)
		expect(container.width).toBeGreaterThanOrEqual(container.height)
		for (let i = 0; i < tools.length; i++) {
			for (let j = i + 1; j < tools.length; j++) {
				expect(overlaps(get(tools[i] as string), get(tools[j] as string))).toBe(false)
			}
		}
		// Every annotation is drawn, apart from the other shapes, and its association is routed
		const plane = defs.diagrams[0]?.plane
		const annotations = (defs.processes[0]?.textAnnotations ?? []).map((a) => a.id)
		expect(annotations).toHaveLength(3)
		for (const id of annotations) {
			for (const [other, b] of bounds) {
				if (other === id || other === "agent") continue
				expect(overlaps(get(id), b), `${id} overlaps ${other}`).toBe(false)
			}
		}
		for (const assoc of defs.processes[0]?.associations ?? []) {
			expect(plane?.edges.some((e) => e.bpmnElement === assoc.id)).toBe(true)
		}
		// Nothing is drawn at a negative coordinate
		for (const b of bounds.values()) {
			expect(b.x).toBeGreaterThanOrEqual(0)
			expect(b.y).toBeGreaterThanOrEqual(0)
		}
	})

	it("reads the children before or after their container alike", () => {
		const text = "box[adhoc Box]\nt[service T | inside=box]\ns[start S] > box > e[end E]"
		const { diagram, problems } = parseProcessText(text)
		expect(problems).toEqual([])
		expect(
			diagram.processes[0]?.elements.find((el) => el.id === "box")?.children?.elements,
		).toHaveLength(1)
		const reordered = parseProcessText(
			"s[start S] > box[adhoc Box] > e[end E]\nt[service T | inside=box]",
		)
		const byId = (d: typeof diagram) =>
			[...(d.processes[0]?.elements ?? [])].sort((a, b) => a.id.localeCompare(b.id))
		expect(byId(reordered.diagram)).toEqual(byId(diagram))
	})

	it("reports an inside= naming a task, and leaves the node at the top level", () => {
		const { diagram, problems } = parseProcessText(
			"s[start S] > x[service X | inside=pay] > pay[task Pay] > e[end E]",
		)
		expect(problems.map((p) => p.message).join()).toMatch(/inside=pay.*not an ad-hoc/)
		const elements = diagram.processes[0]?.elements ?? []
		expect(elements.map((el) => el.id)).toContain("x")
		expect(elements.find((el) => el.id === "pay")?.children).toBeUndefined()
	})

	it("reports an inside= naming nothing, and leaves the node at the top level", () => {
		const { diagram, problems } = parseProcessText(
			"s[start S] > x[service X | inside=ghost] > e[end E]",
		)
		expect(problems.map((p) => p.message).join()).toMatch(/inside=ghost.*never declared/)
		expect(diagram.processes[0]?.elements.map((el) => el.id)).toContain("x")
	})

	it("reports a child that has flows, and keeps it inside without them", () => {
		const { diagram, problems } = parseProcessText(
			"s[start S] > box[adhoc Box] > e[end E]\nt[service T | inside=box]\ns > t",
		)
		expect(problems.map((p) => p.message).join()).toMatch(/"t" is inside "box".*flow s > t/)
		const process = diagram.processes[0]
		expect(process?.elements.find((el) => el.id === "box")?.children?.elements[0]?.id).toBe("t")
		expect(process?.flows.map((f) => `${f.from}>${f.to}`)).toEqual(["s>box", "box>e"])
	})

	it("reports a child inside a child, an event or a gateway", () => {
		const nested = parseProcessText(
			"s[start S] > a[adhoc A] > e[end E]\nb[adhoc B | inside=a]\nt[task T | inside=b]",
		)
		expect(nested.problems.map((p) => p.message).join()).toMatch(/inside=a on "b"/)
		const event = parseProcessText(
			"s[start S] > a[adhoc A] > e[end E]\nm[catch:timer Wait | inside=a]",
		)
		expect(event.problems.map((p) => p.message).join()).toMatch(/"m".*task/)
	})

	it("reports a note that names nothing", () => {
		const { diagram, problems } = parseProcessText(
			"s[start S] > e[end E]\nnote ghost: Nobody is here",
		)
		expect(problems.map((p) => p.message).join()).toMatch(/note ghost.*names no node/)
		expect(diagram.processes[0]?.notes).toBeUndefined()
	})

	it("reports a note with no text", () => {
		const { diagram, problems } = parseProcessText("s[start S] > e[end E]\nnote s:")
		expect(problems.map((p) => p.message).join()).toMatch(/note s.*no text/)
		expect(diagram.processes[0]?.notes).toBeUndefined()
	})

	it("keeps a note's text whole, arrows and brackets included", () => {
		const { diagram, problems } = parseProcessText(
			"s[start S] > e[end E]\nnote s: a > b [see c]: done >",
		)
		expect(problems).toEqual([])
		expect(diagram.processes[0]?.notes).toEqual([{ elementId: "s", text: "a > b [see c]: done >" }])
	})

	it("numbers several notes on one element", () => {
		const defs = expand(parseProcessText("s[start S] > e[end E]\nnote s: One\nnote s: Two").diagram)
		const ids = defs.processes[0]?.textAnnotations.map((a) => a.id)
		expect(new Set(ids).size).toBe(2)
		expect(defs.processes[0]?.textAnnotations.map((a) => a.text)).toEqual(["One", "Two"])
	})

	it("writes a note on an element inside a container as part of the process", () => {
		const defs = expand(
			parseProcessText(
				"s[start S] > box[adhoc Box] > e[end E]\nt[service T | inside=box]\nnote t: Tool",
			).diagram,
		)
		expect(defs.processes[0]?.associations.map((a) => a.sourceRef)).toEqual(["t"])
		const shapes = defs.diagrams[0]?.plane.shapes ?? []
		expect(shapes.some((s) => s.bpmnElement === defs.processes[0]?.textAnnotations[0]?.id)).toBe(
			true,
		)
	})

	it("changes nothing for a text without the new syntax", () => {
		const { diagram } = parseProcessText(EXAMPLE)
		expect(diagram.processes[0]).not.toHaveProperty("notes")
		expect(JSON.stringify(diagram)).not.toContain("children")
		expect(Bpmn.export(expand(diagram))).not.toContain("textAnnotation")
	})

	it("streams to the same result as reading the whole text", () => {
		const stream = createProcessTextStream()
		let frames = 0
		for (let i = 0; i < BAKEOFF.length; i += 17) {
			if (stream.push(BAKEOFF.slice(i, i + 17)) !== null) frames++
		}
		expect(frames).toBeGreaterThan(0)
		expect(stream.end()).toEqual(parseProcessText(BAKEOFF))
	})

	it("teaches the syntax in one guide line, and the example still parses", () => {
		const lines = PROCESS_TEXT_GUIDE.split("\n").filter((line) => line.startsWith("Ad-hoc:"))
		expect(lines).toHaveLength(1)
		expect(PROCESS_TEXT_GUIDE).toContain("note <id>:")
		expect(PROCESS_TEXT_GUIDE).toContain("adhoc")
		expect(parseProcessText(EXAMPLE).problems).toEqual([])
	})

	it("lists adhoc among the kinds, and its example parses to an agent with a documented tool and a note", () => {
		const kinds = PROCESS_TEXT_GUIDE.split("\n").find((line) => line.startsWith("Kinds:"))
		expect(kinds).toMatch(/\badhoc\b/)
		const start = PROCESS_TEXT_GUIDE.indexOf("Ad-hoc example:\n")
		expect(start).toBeGreaterThan(-1)
		const block = PROCESS_TEXT_GUIDE.slice(
			start + "Ad-hoc example:\n".length,
			PROCESS_TEXT_GUIDE.indexOf("Rules:"),
		)
		const { diagram, problems } = parseProcessText(`# Agent\n${block}`)
		expect(problems).toEqual([])
		const process = diagram.processes[0]
		const agent = process?.elements.find((el) => el.type === "adHocSubProcess")
		expect(agent?.children?.elements[0]).toMatchObject({ type: "serviceTask" })
		expect(agent?.children?.elements[0]?.documentation).toBeTruthy()
		expect(process?.notes).toHaveLength(1)
	})
})

describe("with lines for tools inside an ad-hoc sub-process", () => {
	it("keeps a with line for an inside= tool, and reports one for a missing node", () => {
		const parsed = parseProcessText(`start[start Go] > agent[adhoc AI Agent] > done[end Done]
joke[service Get a safe joke | inside=agent]
with joke: http GET https://v2.jokeapi.dev/joke/Any
with ghost: http GET https://x.example`)
		expect(parsed.connectors.map((c) => c.elementId)).toEqual(["joke"])
		expect(parsed.problems.map((p) => p.message)).toEqual([
			'"with ghost:" names no node of the diagram; ignored',
		])
	})
})

describe("Phase C final review: mappings, titles, inside= and doc", () => {
	it("does not let a mapping value absorb a following bar or comma", () => {
		const bar = parseProcessText("s[start S] > u[user U | in.a=x | form=f] > e[end E]")
		expect(bar.diagram.processes[0]?.elements[1]).toMatchObject({
			inputs: { a: "=x" },
			formId: "f",
		})
		const comma = parseProcessText("s[start S] > u[user U | in.a=x, out.b=y] > e[end E]")
		expect(comma.diagram.processes[0]?.elements[1]).toMatchObject({
			inputs: { a: "=x" },
			outputs: { b: "=y" },
		})
		expect(splitMappings("in.a=x | form=f").mappings[0]?.value).toBe("x")
	})

	it("keeps a title tail that is not an attribute list as part of the name", () => {
		expect(
			parseProcessText("# Order | Payment flow\ns[start S] > e[end E]").diagram.processes[0]?.name,
		).toBe("Order | Payment flow")
		const real = parseProcessText("# Order | camunda=8.10\ns[start S] > e[end E]")
		expect(real.diagram.processes[0]?.name).toBe("Order")
		expect(real.diagram.executionPlatformVersion).toBe("8.10.0")
		const unknown = parseProcessText("# Order | colour=red\ns[start S] > e[end E]")
		expect(unknown.diagram.processes[0]?.name).toBe("Order | colour=red")
	})

	it("resolves an unknown inside= to the only ad-hoc container, and says so", () => {
		const r = parseProcessText(
			"s[start S] > agent[adhoc A] > e[end E]\nt[service T | inside=agnet]",
		)
		expect(
			r.diagram.processes[0]?.elements
				.find((e) => e.id === "agent")
				?.children?.elements.map((e) => e.id),
		).toEqual(["t"])
		expect(r.problems.map((p) => p.message).join()).not.toMatch(/stays at the top level/)
		expect(r.fixes.join()).toMatch(/inside=agnet.*"agent"/)
		expect(r.questions.map((q) => q.text).join()).toMatch(/agnet.*"A"/)
	})

	it("says the truth when inside= names nothing and no single container fits", () => {
		const r = parseProcessText("s[start S] > e[end E]\nt[service T | inside=agnet]")
		const text = r.problems.map((p) => p.message).join()
		expect(text).toMatch(/never declared/)
		expect(text).not.toMatch(/stays at the top level/)
		expect(text).toMatch(/left out/)
	})

	it("reads doc lines onto top-level and inside nodes, and writes them back", () => {
		const text = [
			"s[start S] > agent[adhoc A] > e[end E]",
			"t[service T | inside=agent]",
			"doc t: Searches the recipe catalogue.",
			"doc s: Starts it",
		].join("\n")
		const r = parseProcessText(text)
		expect(r.problems).toEqual([])
		const els = r.diagram.processes[0]?.elements ?? []
		expect(els.find((e) => e.id === "s")?.documentation).toBe("Starts it")
		expect(els.find((e) => e.id === "agent")?.children?.elements[0]?.documentation).toBe(
			"Searches the recipe catalogue.",
		)
		const defs = Bpmn.parse(Bpmn.export(expand(r.diagram)))
		const { text: back } = writeProcessText(defs)
		expect(back).toMatch(/^doc \w+: Searches the recipe catalogue\.$/m)
		expect(back).toMatch(/^doc \w+: Starts it$/m)
		const again = parseProcessText(back)
		expect(again.problems).toEqual([])
	})

	it("reports a doc that names nothing or has no text", () => {
		const a = parseProcessText("s[start S] > e[end E]\ndoc ghost: Nobody")
		expect(a.problems.map((p) => p.message).join()).toMatch(/doc ghost.*names no node/)
		const b = parseProcessText("s[start S] > e[end E]\ndoc s:")
		expect(b.problems.map((p) => p.message).join()).toMatch(/doc s.*no text/)
	})

	it("teaches doc in one guide line", () => {
		expect(PROCESS_TEXT_GUIDE.split("\n").filter((l) => l.includes("doc <id>:"))).toHaveLength(1)
	})
})

describe("title line performance", () => {
	it("handles a long repeated attribute key quickly", () => {
		const text = `# T | ${"camunda=".repeat(26)} x\nstart > task A > end\n`
		const start = performance.now()
		parseProcessText(text)
		expect(performance.now() - start).toBeLessThan(200)
	}, 30_000)
})
