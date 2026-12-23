// @vitest-environment happy-dom
import { BpmnCanvas } from "@bpmnkit/canvas"
import { Bpmn } from "@bpmnkit/core"
import { describe, expect, it } from "vitest"
import { createProcessRunnerPlugin } from "../../src/process-runner/index.js"

const XML = `<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL"
  xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="d" targetNamespace="x">
  <bpmn:process id="proc" isExecutable="true">
    <bpmn:startEvent id="s" />
    <bpmn:sequenceFlow id="f" sourceRef="s" targetRef="b" />
    <bpmn:businessRuleTask id="b"><bpmn:extensionElements>
      <zeebe:calledDecision decisionId="dec" resultVariable="validationErrors" />
    </bpmn:extensionElements></bpmn:businessRuleTask>
  </bpmn:process>
</bpmn:definitions>`

const DMN = `<definitions xmlns="https://www.omg.org/spec/DMN/20191111/MODEL/" id="x" name="x" namespace="x">
  <decision id="dec" name="d"><decisionTable id="dt">
    <input id="i"><inputExpression id="ie" typeRef="string"><text>&lt;b&gt;x&lt;/b&gt;</text></inputExpression></input>
    <output id="o" name="o" typeRef="string" />
  </decisionTable></decision>
</definitions>`

describe("process runner input hints", () => {
	it("shows a DMN input name containing markup as text", () => {
		const play = document.createElement("div")
		const runner = createProcessRunnerPlugin({
			engine: { deploy: () => {}, start: () => ({ onChange: () => () => {} }) },
			playContainer: play,
			getDefinitions: () => Bpmn.parse(XML),
			getValidationDmn: () => DMN,
		} as never)
		new BpmnCanvas({
			container: document.createElement("div"),
			xml: XML,
			fit: "none",
			plugins: [runner],
		})
		const chip = play.querySelector(".bpmnkit-runner-play-ivar-hint-chip")
		expect(chip?.textContent).toBe("<b>x</b>")
		expect(chip?.children).toHaveLength(0)
	})
})
