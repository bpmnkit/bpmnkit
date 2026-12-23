import type { BpmnDefinitions, BpmnProcess } from "@bpmnkit/core"
import { describe, expect, it } from "vitest"
import { Engine } from "../src/engine.js"
import type { ProcessEvent } from "../src/types.js"

type El = BpmnProcess["flowElements"][number]

function el(type: El["type"], id: string, incoming: string[], outgoing: string[]): El {
	return {
		type,
		id,
		incoming,
		outgoing,
		extensionElements: [],
		unknownAttributes: {},
		eventDefinitions: [],
	} as El
}

/** start → n manual tasks → end, as one sequential path. */
function chain(n: number): BpmnDefinitions {
	const ids = ["s", ...Array.from({ length: n }, (_, i) => `t${i}`), "e"]
	const flowElements = ids.map((id, i) => {
		const type: El["type"] =
			i === 0 ? "startEvent" : i === ids.length - 1 ? "endEvent" : "manualTask"
		return el(type, id, i === 0 ? [] : [`f${i - 1}`], i === ids.length - 1 ? [] : [`f${i}`])
	})
	const sequenceFlows = ids.slice(1).map((target, i) => ({
		id: `f${i}`,
		sourceRef: ids[i] as string,
		targetRef: target,
		extensionElements: [],
		unknownAttributes: {},
	}))
	const process: BpmnProcess = {
		id: "chain",
		isExecutable: true,
		extensionElements: [],
		flowElements,
		sequenceFlows,
		textAnnotations: [],
		associations: [],
		unknownAttributes: {},
	}
	return {
		id: "Definitions_1",
		targetNamespace: "http://bpmn.io/schema/bpmn",
		namespaces: {},
		unknownAttributes: {},
		errors: [],
		escalations: [],
		messages: [],
		signals: [],
		collaborations: [],
		processes: [process],
		diagrams: [],
	}
}

describe("long sequential paths", () => {
	// Regression: token propagation recursed once per element and overflowed the stack past ~700 elements.
	it("completes a 5 000-task chain in element order", async () => {
		const engine = new Engine()
		engine.deploy({ bpmn: chain(5000) })
		const instance = engine.start("chain")
		const events: ProcessEvent[] = []
		instance.onChange((e) => events.push(e))
		await new Promise<void>((r) => setTimeout(r, 0))

		expect(instance.state).toBe("completed")
		const entered = events.flatMap((e) => (e.type === "element:entered" ? [e.elementId] : []))
		expect(entered).toEqual(["s", ...Array.from({ length: 5000 }, (_, i) => `t${i}`), "e"])
	})
})
