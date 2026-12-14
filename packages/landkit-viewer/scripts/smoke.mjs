// Playwright smoke (not part of `test`): export the `detailed` page, open it in Chromium,
// click a node, drill, switch lens, fail on console errors, write light/dark screenshots.
// usage: node scripts/smoke.mjs [outDir]
import { execFileSync } from "node:child_process"
import { mkdirSync } from "node:fs"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { chromium } from "playwright"

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..")
const out = resolve(process.argv[2] ?? `${repo}/target/landkit-smoke`)
mkdirSync(out, { recursive: true })
const page_ = `${out}/detailed.html`
execFileSync(
	"cargo",
	[
		"run",
		"-q",
		"-p",
		"landkit",
		"--bin",
		"landkit",
		"--",
		"--root",
		`${repo}/crates/landkit-core/tests/fixtures/detailed`,
		"export",
		"html",
		"-o",
		page_,
	],
	{ cwd: repo, stdio: "inherit" },
)

const browser = await chromium.launch()
const errors = []
let failed = false
for (const scheme of ["light", "dark"]) {
	const ctx = await browser.newContext({
		colorScheme: scheme,
		viewport: { width: 1280, height: 800 },
		deviceScaleFactor: 1,
	})
	const page = await ctx.newPage()
	page.on("console", (m) => m.type() === "error" && errors.push(`${scheme}: ${m.text()}`))
	page.on("pageerror", (e) => errors.push(`${scheme}: ${e.message}`))
	await page.goto(`file://${page_}`)
	await page.waitForSelector(".lk-node")
	await page.screenshot({ path: `${out}/index-${scheme}.png` })
	await page.click('.lk-node[data-id="commerce"]')
	await page.waitForSelector('.lk-node.lk-selected[data-id="commerce"]')
	await page.dblclick('.lk-node[data-id="commerce"]')
	await page.waitForSelector('svg.lk-view[data-view="commerce"]')
	await page.dblclick('.lk-node[data-id="commerce.shop"]')
	await page.waitForSelector('svg.lk-view[data-view="commerce.shop"]')
	await page.screenshot({ path: `${out}/shop-${scheme}.png` })
	await page.goto(`file://${page_}#view=index&lens=process:order-to-cash`)
	await page.reload()
	await page.waitForSelector(".lk-node")
	await page.screenshot({ path: `${out}/process-${scheme}.png` })
	await ctx.close()
}
await browser.close()
if (errors.length) {
	console.error(errors.join("\n"))
	failed = true
}
console.log(failed ? "smoke failed" : `smoke ok; screenshots in ${out}`)
process.exit(failed ? 1 : 0)
