import { Bpmn, Dmn } from "@bpmnkit/core"

export type ImportType = "bpmn" | "dmn" | "form" | "md"

const EXT_TYPES: Record<string, ImportType> = {
	bpmn: "bpmn",
	dmn: "dmn",
	form: "form",
	json: "form",
	md: "md",
}

/** Unknown extensions are rejected (null) instead of silently becoming a "form". */
export function typeFromFileName(fileName: string): ImportType | null {
	const ext = fileName.includes(".") ? fileName.split(".").pop()?.toLowerCase() : undefined
	return ext ? (EXT_TYPES[ext] ?? null) : null
}

/** Returns an error message, or null when `content` parses for `type`. */
export function validateContent(type: ImportType, content: string): string | null {
	try {
		if (type === "bpmn") Bpmn.parse(content)
		else if (type === "dmn") Dmn.parse(content)
		else if (type === "form") JSON.parse(content)
		return null
	} catch (err) {
		return err instanceof Error ? err.message : String(err)
	}
}

/** `name: msg` — the first line of a parse error, for a per-file toast. */
export function importErrorMessage(fileName: string, message: string): string {
	return `${fileName}: ${message.split("\n")[0]}`
}

/** `Untitled N` with the smallest N not already used (case-insensitive). */
export function nextUntitledName(existing: readonly string[]): string {
	const used = new Set(existing.map((n) => n.trim().toLowerCase()))
	let n = 1
	while (used.has(`untitled ${n}`)) n++
	return `Untitled ${n}`
}

/**
 * Debounced save that can be flushed. `flush` runs the save now if one is
 * pending, so leaving the page does not drop the last <2 s of edits.
 */
export function createAutosave(save: () => void | Promise<void>, delayMs = 2000) {
	let timer: ReturnType<typeof setTimeout> | null = null
	return {
		schedule() {
			if (timer) clearTimeout(timer)
			timer = setTimeout(() => {
				timer = null
				void save()
			}, delayMs)
		},
		flush() {
			if (!timer) return
			clearTimeout(timer)
			timer = null
			void save()
		},
		cancel() {
			if (timer) clearTimeout(timer)
			timer = null
		},
		get pending() {
			return timer !== null
		},
	}
}
