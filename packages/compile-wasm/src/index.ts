import init, { check, generate, initSync } from "./generated/bpmnkit_codegen_wasm.js"

export interface DmnFile {
	name: string
	content: string
}

export interface Diag {
	elementId: string
	kind: "unsupported" | "invalid"
	msg: string
}

export interface GenFile {
	path: string
	content: string
}

export interface GenerateOptions {
	/** The process to compile when the BPMN has several executable ones. */
	process?: string
	/** Emit the `serve` HTTP command (phase 5 runtime feature). */
	http?: boolean
}

export type GenerateResult = { ok: true; files: GenFile[] } | { ok: false; diagnostics: Diag[] }

export interface Compiler {
	/** Diagnostics for the model; empty when it compiles. */
	check(bpmn: string, dmn?: DmnFile[], opts?: GenerateOptions): Diag[]
	/** The generated crate's files, or the diagnostics that stopped it. */
	generate(bpmn: string, dmn?: DmnFile[], opts?: GenerateOptions): GenerateResult
}

/** Where the wasm comes from: bytes or a compiled module (Node, tests), a URL/Response (browser). */
export type WasmSource = BufferSource | WebAssembly.Module | URL | string | Request | Response

let ready: Promise<Compiler> | undefined

function compiler(): Compiler {
	const args = (dmn: DmnFile[] | undefined, opts: GenerateOptions | undefined) =>
		[JSON.stringify(dmn ?? []), JSON.stringify(opts ?? {})] as const
	return {
		check: (bpmn, dmn, opts) => JSON.parse(check(bpmn, ...args(dmn, opts))) as Diag[],
		generate: (bpmn, dmn, opts) => JSON.parse(generate(bpmn, ...args(dmn, opts))) as GenerateResult,
	}
}

/**
 * Loads the module once (later calls return the same promise). Without `source` the .wasm is
 * resolved next to the glue file with `import.meta.url`, which bundlers (Vite) turn into an asset.
 */
export function loadCompiler(source?: WasmSource): Promise<Compiler> {
	ready ??= (async () => {
		if (
			source !== undefined &&
			(ArrayBuffer.isView(source) ||
				source instanceof ArrayBuffer ||
				source instanceof WebAssembly.Module)
		) {
			initSync({ module: source })
		} else {
			await init(source === undefined ? undefined : { module_or_path: source })
		}
		return compiler()
	})()
	ready.catch(() => {
		ready = undefined
	})
	return ready
}
