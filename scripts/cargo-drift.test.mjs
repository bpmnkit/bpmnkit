import assert from "node:assert/strict"
import test from "node:test"
import { baseSha, enforce, flagged, parseReport } from "./cargo-drift.mjs"

test("flagged lists vulnerable and warned crates once, as cargo update specs", () => {
	const report = {
		vulnerabilities: { list: [{ package: { name: "url", version: "2.5.8" } }] },
		warnings: {
			yanked: [{ package: { name: "pin-project-lite", version: "0.2.17" } }],
			unsound: [{ package: { name: "url", version: "2.5.8" } }],
		},
	}
	assert.deepEqual(flagged(report), ["pin-project-lite@0.2.17", "url@2.5.8"])
	assert.deepEqual(flagged({ vulnerabilities: { list: [] }, warnings: {} }), [])
})

test("PR and push fail only when they changed the lockfile; unknown diff fails", () => {
	assert.equal(enforce({ event: "pull_request", lockChanged: false }), false)
	assert.equal(enforce({ event: "push", lockChanged: false }), false)
	assert.equal(enforce({ event: "pull_request", lockChanged: true }), true)
	assert.equal(enforce({ event: "pull_request", lockChanged: null }), true)
})

test("schedule, dispatch and local runs always fail on a finding", () => {
	for (const event of ["schedule", "workflow_dispatch", "merge_group", ""])
		assert.equal(enforce({ event, lockChanged: false }), true)
})

test("baseSha reads the PR base or the push's previous head, never a zero sha", () => {
	assert.equal(baseSha("pull_request", { pull_request: { base: { sha: "abc" } } }), "abc")
	assert.equal(baseSha("push", { before: "def" }), "def")
	assert.equal(baseSha("push", { before: "0000000000" }), null)
	assert.equal(baseSha("schedule", {}), null)
})

test("parseReport refuses a report that never loaded the advisory DB", () => {
	assert.throws(() => parseReport("", "fetch failed", "Cargo.lock"), /no report/)
	assert.throws(
		() => parseReport('{"vulnerabilities":{"list":[]},"warnings":{}}', "", "Cargo.lock"),
		/advisory database/,
	)
	const ok = parseReport('{"database":{"advisory-count":1},"warnings":{}}', "", "Cargo.lock")
	assert.deepEqual(flagged(ok), [])
})
