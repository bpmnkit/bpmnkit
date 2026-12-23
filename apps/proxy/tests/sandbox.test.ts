import { describe, expect, it } from "vitest"
import { runSandboxed } from "../src/sandbox.js"

describe("runSandboxed", () => {
	it("returns value from sync code", async () => {
		expect(await runSandboxed("return 1 + 1", {})).toBe(2)
	})

	it("returns value from async code", async () => {
		expect(await runSandboxed("return await Promise.resolve('hi')", {})).toBe("hi")
	})

	it("injects serializable data as globals", async () => {
		expect(await runSandboxed("return spec.version", { data: { spec: { version: 42 } } })).toBe(42)
	})

	it("runs bootstrap before user code", async () => {
		expect(
			await runSandboxed("return greet('world')", {
				bootstrap: "function greet(n) { return 'hello ' + n }",
			}),
		).toBe("hello world")
	})

	it("times out on infinite loop", async () => {
		await expect(runSandboxed("while(true){}", {}, 100)).rejects.toThrow()
	})

	it("blocks access to process global", async () => {
		expect(await runSandboxed("return typeof process", {})).toBe("undefined")
	})

	it("calls host async function via ivm.Reference", async () => {
		const result = await runSandboxed(
			`const r = await __fn.apply(undefined, ['hello'], { result: { promise: true, copy: true } })
       return r`,
			{ functions: { __fn: async (arg: unknown) => String(arg).toUpperCase() } },
		)
		expect(result).toBe("HELLO")
	})

	it("propagates errors thrown by host functions", async () => {
		await expect(
			runSandboxed("await __fn.apply(undefined, [], { result: { promise: true, copy: true } })", {
				functions: {
					__fn: async () => {
						throw new Error("boom")
					},
				},
			}),
		).rejects.toThrow()
	})

	const SLOW = "await __slow.apply(undefined, [], { result: { promise: true, copy: true } })"
	const slow = (ms: number) => ({
		functions: { __slow: () => new Promise((r) => setTimeout(() => r("done"), ms)) },
	})

	it("stops CPU-bound code that runs after an await", async () => {
		await expect(runSandboxed("await null; while(true){}", {}, 100)).rejects.toThrow()
		await expect(runSandboxed(`${SLOW}; while(true){}`, slow(1), 100)).rejects.toThrow(/timed out/)
	}, 3000)

	it("does not count waiting for a host function as running", async () => {
		expect(await runSandboxed(`return ${SLOW}`, slow(400), 100)).toBe("done")
	})

	it("gives up on a promise that never settles at the wall limit", async () => {
		await expect(runSandboxed("await new Promise(() => {})", {}, 100, 200)).rejects.toThrow(
			/timed out/,
		)
	}, 3000)

	it("gives up on a slow host function at the wall limit without a stray rejection", async () => {
		await expect(runSandboxed(`return ${SLOW}`, slow(400), 100, 200)).rejects.toThrow(/timed out/)
		await new Promise((r) => setTimeout(r, 400))
	}, 3000)
})
