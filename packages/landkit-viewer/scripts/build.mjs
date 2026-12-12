// Bundles the viewer: dist/viewer.min.js + dist/viewer.css, copied to crates/landkit/assets/.
// `build()` is pure (no writes) so the drift test can compare it with the checked-in assets.
import { mkdirSync, writeFileSync } from "node:fs"
import { fileURLToPath } from "node:url"
import { build as esbuild, version as esbuildVersion, transform } from "esbuild"

const root = fileURLToPath(new URL("../", import.meta.url))
// Sidecar (not a comment in viewer.js, which would change the embedded HTML) so the drift test can
// tell an esbuild upgrade from a real source change.
export const VERSION_FILE = `${root}esbuild-version.txt`
export { esbuildVersion }
const assets = fileURLToPath(new URL("../../../crates/landkit/assets/", import.meta.url))

export async function build() {
	const out = await esbuild({
		entryPoints: [`${root}src/index.ts`],
		bundle: true,
		minify: true,
		format: "iife",
		target: "es2022",
		write: false,
		legalComments: "none",
	})
	const js = out.outputFiles[0].text
	const { UI_TOKENS_CSS } = await import("@bpmnkit/ui")
	const style = await esbuild({
		entryPoints: [`${root}src/style.ts`],
		bundle: true,
		format: "esm",
		write: false,
	})
	const { CHROME_CSS } = await import(
		`data:text/javascript;base64,${Buffer.from(style.outputFiles[0].text).toString("base64")}`
	)
	const css = (await transform(`${UI_TOKENS_CSS}\n${CHROME_CSS}`, { loader: "css", minify: true }))
		.code
	return { js, css }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	const { js, css } = await build()
	writeFileSync(VERSION_FILE, `${esbuildVersion}\n`)
	mkdirSync(`${root}dist`, { recursive: true })
	mkdirSync(assets, { recursive: true })
	for (const dir of [`${root}dist/`, assets]) {
		writeFileSync(`${dir}viewer${dir === assets ? "" : ".min"}.js`, js)
		writeFileSync(`${dir}viewer.css`, css)
	}
	console.log(`viewer.js ${js.length} B, viewer.css ${css.length} B`)
}
