import { describe, expect, it, vi } from "vitest"
import {
	createAutosave,
	importErrorMessage,
	nextUntitledName,
	typeFromFileName,
	validateContent,
} from "../src/lib/model-io.js"

describe("typeFromFileName", () => {
	it("maps known extensions", () => {
		expect(typeFromFileName("a.bpmn")).toBe("bpmn")
		expect(typeFromFileName("a.DMN")).toBe("dmn")
		expect(typeFromFileName("a.form")).toBe("form")
		expect(typeFromFileName("a.md")).toBe("md")
	})
	it("rejects unknown or missing extensions", () => {
		expect(typeFromFileName("a.exe")).toBeNull()
		expect(typeFromFileName("noext")).toBeNull()
	})
})

describe("validateContent", () => {
	it("accepts valid bpmn and rejects bad xml", () => {
		const ok = `<?xml version="1.0"?><definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" targetNamespace="urn:t"><process id="p"/></definitions>`
		expect(validateContent("bpmn", ok)).toBeNull()
		expect(validateContent("bpmn", "not xml at all")).toEqual(expect.any(String))
	})
	it("validates form json", () => {
		expect(validateContent("form", "{}")).toBeNull()
		expect(validateContent("form", "{oops")).toEqual(expect.any(String))
	})
	it("does not validate md", () => {
		expect(validateContent("md", "# hi")).toBeNull()
	})
})

it("importErrorMessage keeps first line", () => {
	expect(importErrorMessage("x.bpmn", "line 3: bad\nstack")).toBe("x.bpmn: line 3: bad")
})

describe("nextUntitledName", () => {
	it("starts at 1 and skips used numbers", () => {
		expect(nextUntitledName([])).toBe("Untitled 1")
		expect(nextUntitledName(["Untitled 1", "untitled 2", "Other"])).toBe("Untitled 3")
		expect(nextUntitledName(["Untitled 2"])).toBe("Untitled 1")
	})
})

describe("createAutosave", () => {
	it("flush saves immediately only while pending", () => {
		vi.useFakeTimers()
		const save = vi.fn()
		const a = createAutosave(save, 2000)
		a.flush()
		expect(save).not.toHaveBeenCalled()
		a.schedule()
		expect(a.pending).toBe(true)
		a.flush()
		expect(save).toHaveBeenCalledTimes(1)
		expect(a.pending).toBe(false)
		vi.advanceTimersByTime(5000)
		expect(save).toHaveBeenCalledTimes(1)
		vi.useRealTimers()
	})
	it("debounces and cancel drops the save", () => {
		vi.useFakeTimers()
		const save = vi.fn()
		const a = createAutosave(save, 2000)
		a.schedule()
		vi.advanceTimersByTime(1500)
		a.schedule()
		vi.advanceTimersByTime(1500)
		expect(save).not.toHaveBeenCalled()
		vi.advanceTimersByTime(600)
		expect(save).toHaveBeenCalledTimes(1)
		a.schedule()
		a.cancel()
		vi.advanceTimersByTime(5000)
		expect(save).toHaveBeenCalledTimes(1)
		vi.useRealTimers()
	})
})
