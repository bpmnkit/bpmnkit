import { Bpmn } from "@bpmnkit/core"
import { afterEach, describe, expect, it, vi } from "vitest"
import { Engine } from "../src/engine.js"
import type { EngineOptions } from "../src/engine.js"
import { ProcessInstance } from "../src/instance.js"

// Long synchronous runs keep the vitest worker from answering its host; let it in between tests.
afterEach(async () => {
	vi.restoreAllMocks()
	await new Promise<void>((r) => setTimeout(r, 0))
})

function engineFor(body: string, options?: EngineOptions): Engine {
	const engine = new Engine(options)
	engine.deploy({
		bpmn: Bpmn.parse(`<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL"
  xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="Defs" targetNamespace="t">${body}</bpmn:definitions>`),
	})
	return engine
}

/** Every instance started from now on, those the engine starts itself included. */
function recordInstances(): ProcessInstance[] {
	const instances: ProcessInstance[] = []
	const start = ProcessInstance.prototype.start
	vi.spyOn(ProcessInstance.prototype, "start").mockImplementation(function (
		this: ProcessInstance,
		startEventId?: string,
	) {
		instances.push(this)
		start.call(this, startEventId)
	})
	return instances
}

const settled = (instance: ProcessInstance): Promise<void> =>
	vi.waitFor(() => expect(instance.state).not.toBe("active"), 10_000)

const flow = (id: string, source: string, target: string): string =>
	`<bpmn:sequenceFlow id="${id}" sourceRef="${source}" targetRef="${target}"/>`

const call = (id: string, processId: string, loop = ""): string =>
	`<bpmn:callActivity id="${id}"><bpmn:extensionElements><zeebe:calledElement processId="${processId}"/></bpmn:extensionElements>${loop}</bpmn:callActivity>`

const times = (n: number, sequential = false): string =>
	`<bpmn:multiInstanceLoopCharacteristics isSequential="${sequential}"><bpmn:loopCardinality>=${n}</bpmn:loopCardinality></bpmn:multiInstanceLoopCharacteristics>`

const twoSelfCalls = `<bpmn:process id="p" isExecutable="true">
  <bpmn:startEvent id="s"/>${call("a", "p")}${call("b", "p")}${flow("f1", "s", "a")}${flow("f2", "s", "b")}
</bpmn:process>`

const signalLoop = `<bpmn:signal id="S" name="S"/><bpmn:process id="p" isExecutable="true">
  <bpmn:startEvent id="s"><bpmn:signalEventDefinition signalRef="S"/></bpmn:startEvent>
  <bpmn:endEvent id="e"><bpmn:signalEventDefinition signalRef="S"/></bpmn:endEvent>${flow("f", "s", "e")}
</bpmn:process>`

const nestedLoops = (outer: number, inner: number, sequential: boolean): string =>
	`<bpmn:process id="p" isExecutable="true">
  <bpmn:startEvent id="s"/>
  <bpmn:subProcess id="sub">${times(outer, sequential)}
    <bpmn:startEvent id="s2"/><bpmn:task id="t">${times(inner)}</bpmn:task>${flow("f2", "s2", "t")}
  </bpmn:subProcess>${flow("f", "s", "sub")}
</bpmn:process>`

const leaf = '<bpmn:process id="leaf" isExecutable="true"><bpmn:startEvent id="ls"/></bpmn:process>'
const callsLeaf = (n: number): string => `${leaf}<bpmn:process id="p" isExecutable="true">
  <bpmn:startEvent id="s"/>${call("c", "leaf", times(n))}${flow("f", "s", "c")}
</bpmn:process>`

describe("maxProcessInstances", () => {
	it("fails a process that calls itself twice in parallel", async () => {
		const instances = recordInstances()
		const root = engineFor(twoSelfCalls, { maxProcessInstances: 50 }).start("p")
		await settled(root)
		expect(root.state).toBe("failed")
		expect(root.error).toContain("maxProcessInstances (50)")
		expect(instances).toHaveLength(50)
	})

	it("ends a process that a signal starts and that throws the same signal", async () => {
		const instances = recordInstances()
		engineFor(signalLoop, { maxProcessInstances: 50 }).start("p")
		await vi.waitFor(() => expect(instances.at(-1)?.state).toBe("failed"), 10_000)
		expect(instances).toHaveLength(50)
		expect(instances.at(-1)?.error).toContain("maxProcessInstances (50)")
	})

	it("lets timers run while a signal chain goes on", async () => {
		const instances = recordInstances()
		engineFor(signalLoop, { maxProcessInstances: 5_000 }).start("p")
		await new Promise<void>((r) => setTimeout(r, 0))
		expect(instances.length).toBeLessThan(5_000)
		await vi.waitFor(() => expect(instances.at(-1)?.state).toBe("failed"), 10_000)
		expect(instances).toHaveLength(5_000)
	})

	it("counts each started instance and its descendants on their own", async () => {
		const engine = engineFor(callsLeaf(4), { maxProcessInstances: 5 })
		for (let i = 0; i < 3; i++) {
			const root = engine.start("p")
			await settled(root)
			expect(root.state).toBe("completed")
		}
	})

	it("fails one instance past the limit, not at it", async () => {
		const root = engineFor(callsLeaf(5), { maxProcessInstances: 5 }).start("p")
		await settled(root)
		expect(root.error).toContain("maxProcessInstances (5)")
	})
})

describe("maxElementActivations", () => {
	it.each([true, false])("fails nested multi-instances (sequential outer: %s)", async (seq) => {
		const root = engineFor(nestedLoops(100, 100, seq), { maxElementActivations: 500 }).start("p")
		await settled(root)
		expect(root.state).toBe("failed")
		expect(root.error).toContain("maxElementActivations (500)")
	})

	it("starts no further iterations once the completion condition holds", async () => {
		// More iterations than start in one batch, so some are still to come when it holds.
		const loop =
			"<bpmn:multiInstanceLoopCharacteristics><bpmn:loopCardinality>=50000</bpmn:loopCardinality><bpmn:completionCondition>=numberOfCompletedInstances &gt;= 10</bpmn:completionCondition></bpmn:multiInstanceLoopCharacteristics>"
		const root = engineFor(
			`<bpmn:process id="p" isExecutable="true"><bpmn:startEvent id="s"/><bpmn:task id="t">${loop}</bpmn:task>${flow("f", "s", "t")}</bpmn:process>`,
			{ maxElementActivations: 10_000 },
		).start("p")
		await settled(root)
		expect(root.state).toBe("completed")
	})

	it("runs every iteration of a loop larger than one batch", async () => {
		let jobs = 0
		const engine = engineFor(
			`<bpmn:process id="p" isExecutable="true"><bpmn:startEvent id="s"/><bpmn:serviceTask id="t"><bpmn:extensionElements><zeebe:taskDefinition type="w"/></bpmn:extensionElements>${times(2_500)}</bpmn:serviceTask>${flow("f", "s", "t")}</bpmn:process>`,
		)
		engine.registerJobWorker("w", (job) => {
			jobs++
			job.complete()
		})
		const root = engine.start("p")
		await settled(root)
		expect(root.state).toBe("completed")
		expect(jobs).toBe(2_500)
	})

	it("counts the elements of called processes", async () => {
		// p enters s, c and 10 iterations of c; each called instance enters ls.
		const at = async (max: number): Promise<ProcessInstance> => {
			const root = engineFor(callsLeaf(10), { maxElementActivations: max }).start("p")
			await settled(root)
			return root
		}
		expect((await at(22)).state).toBe("completed")
		expect((await at(21)).error).toContain("maxElementActivations (21)")
	})

	it("leaves nested multi-instances below the default alone", async () => {
		const root = engineFor(nestedLoops(10, 100, true)).start("p")
		await settled(root)
		expect(root.state).toBe("completed")
	})
})
