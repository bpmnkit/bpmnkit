// @vitest-environment node
import { readFileSync } from "node:fs"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { expect, it } from "vitest"
// @ts-expect-error plain .mjs script without types
import { build } from "../scripts/build.mjs"

it("drift: in-memory build equals checked-in assets, js <= 60 KB", async () => {
	const { js, css } = (await build()) as { js: string; css: string }
	const dir = resolve(dirname(fileURLToPath(import.meta.url)), "../../../crates/landkit/assets")
	expect(readFileSync(`${dir}/viewer.js`, "utf8")).toBe(js)
	expect(readFileSync(`${dir}/viewer.css`, "utf8")).toBe(css)
	expect(js.length).toBeLessThanOrEqual(60 * 1024)
	expect(css).not.toMatch(/box-shadow|linear-gradient|backdrop-filter/i)
})
