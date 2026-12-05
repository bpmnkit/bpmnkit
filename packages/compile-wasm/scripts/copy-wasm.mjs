// tsc does not copy the wasm-bindgen glue (.js) or the .wasm; dist needs them next to index.js.
import { cpSync } from "node:fs"
import { fileURLToPath } from "node:url"

cpSync(
	fileURLToPath(new URL("../src/generated", import.meta.url)),
	fileURLToPath(new URL("../dist/generated", import.meta.url)),
	{
		recursive: true,
	},
)
