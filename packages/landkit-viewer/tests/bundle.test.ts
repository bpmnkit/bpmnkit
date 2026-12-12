// @vitest-environment node
import { readFileSync } from "node:fs"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { expect, it } from "vitest"
// @ts-expect-error plain .mjs script without types
import { VERSION_FILE, build, esbuildVersion } from "../scripts/build.mjs"

it("esbuild matches the version the assets were built with", () => {
	const built = readFileSync(VERSION_FILE as string, "utf8").trim()
	expect(
		esbuildVersion,
		`checked-in assets were built with esbuild ${built} but ${esbuildVersion} is installed: run \`pnpm --filter @bpmnkit/landkit-viewer build\` and commit the result`,
	).toBe(built)
})

it("drift: in-memory build equals checked-in assets, js <= 60 KB", async () => {
	const { js, css } = (await build()) as { js: string; css: string }
	const dir = resolve(dirname(fileURLToPath(import.meta.url)), "../../../crates/landkit/assets")
	expect(readFileSync(`${dir}/viewer.js`, "utf8")).toBe(js)
	expect(readFileSync(`${dir}/viewer.css`, "utf8")).toBe(css)
	expect(js.length).toBeLessThanOrEqual(60 * 1024)
	expect(css).not.toMatch(/box-shadow|linear-gradient|backdrop-filter/i)
})
