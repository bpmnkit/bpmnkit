#!/usr/bin/env node
import { lstatSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs"
import { basename, dirname, extname, isAbsolute, join, relative, resolve, sep } from "node:path"
import { parseArgs } from "node:util"
import { prerenderMarkdown } from "./prerender.js"
import type { DiagramTheme } from "./render.js"
import { renderBpmnBlock } from "./render.js"

const USAGE = `Usage: bpmnkit-md [options] <file.md | file.bpmn>...

Pre-renders BPMN diagrams to committed SVG files, for Markdown that no plugin
will ever process (GitHub READMEs).

  file.md     Every \`\`\`bpmn / \`\`\`bpmn-compact / \`\`\`bpmn-json / \`\`\`bpmnkit-text block becomes an image
              of the diagram plus its source, between bpmnkit-md markers.
              Re-running re-renders from the source; it is idempotent.
  file.bpmn   Written to file.svg next to it.

Options:
  --out-dir <dir>     where new SVGs go, relative to each .md file (default: diagrams)
  --theme <theme>     auto | light | dark (default: auto — follows the reader's scheme)
  --max-width <px>    largest width to draw a diagram at
  --check             write nothing; exit 1 if any file is out of date (for CI)
  -h, --help          show this help`

const THEMES: readonly DiagramTheme[] = ["auto", "light", "dark"]

function main(argv: string[]): number {
	const { values, positionals } = parseArgs({
		args: argv,
		allowPositionals: true,
		options: {
			"out-dir": { type: "string" },
			theme: { type: "string" },
			"max-width": { type: "string" },
			check: { type: "boolean" },
			help: { type: "boolean", short: "h" },
		},
	})
	if (values.help || positionals.length === 0) {
		console.log(USAGE)
		return values.help ? 0 : 1
	}
	const theme = (values.theme ?? "auto") as DiagramTheme
	if (!THEMES.includes(theme)) {
		console.error(`bpmnkit-md: --theme must be one of ${THEMES.join(", ")} (got "${values.theme}")`)
		return 1
	}
	const maxWidth = values["max-width"] === undefined ? undefined : Number(values["max-width"])
	if (maxWidth !== undefined && !(maxWidth > 0)) {
		console.error(
			`bpmnkit-md: --max-width must be a positive number (got "${values["max-width"]}")`,
		)
		return 1
	}

	/** Every file the run would write, with the content it would write. */
	const outputs = new Map<string, string>()
	for (const input of positionals) {
		const source = readFileSync(input, "utf8")
		try {
			if (extname(input) === ".bpmn") {
				const result = renderBpmnBlock(source, "bpmn", { theme, maxWidth, onError: "throw" })
				if (result.ok) {
					const name = `${basename(input, ".bpmn")}.svg`
					const path = join(dirname(input), name)
					if (!staysInside(path, realRoots([process.cwd(), dirname(input)]))) {
						throw new Error(
							`output path "${name}" is outside the working directory and the diagram's directory, or leads to a file that is not an .svg`,
						)
					}
					outputs.set(path, `${result.svg}\n`)
				}
				continue
			}
			const { markdown, files } = prerenderMarkdown(source, {
				theme,
				maxWidth,
				...(values["out-dir"] ? { outDir: values["out-dir"] } : {}),
			})
			outputs.set(input, markdown)
			const allowed = [process.cwd(), dirname(input)]
			// The option comes from whoever runs the command, unlike paths in the document.
			if (values["out-dir"]) allowed.push(join(dirname(input), values["out-dir"]))
			const roots = realRoots(allowed)
			for (const file of files) {
				const path = join(dirname(input), file.path)
				if (!staysInside(path, roots)) {
					throw new Error(
						`output path "${file.path}" is outside the working directory, the Markdown file's directory and --out-dir, or leads to a file that is not an .svg`,
					)
				}
				outputs.set(path, file.svg)
			}
		} catch (err) {
			console.error(`bpmnkit-md: ${input}: ${err instanceof Error ? err.message : String(err)}`)
			return 1
		}
	}

	const stale = [...outputs].filter(([path, content]) => read(path) !== content)
	if (values.check) {
		for (const [path] of stale) console.error(`bpmnkit-md: out of date: ${path}`)
		if (stale.length > 0) console.error("Run bpmnkit-md without --check to update.")
		return stale.length > 0 ? 1 : 0
	}
	for (const [path, content] of stale) {
		mkdirSync(dirname(resolve(path)), { recursive: true })
		writeFileSync(path, content)
		console.log(`bpmnkit-md: wrote ${path}`)
	}
	return 0
}

/**
 * Where writing `path` lands once links are followed: the nearest existing part is
 * resolved, the rest is still to be created.
 */
function realTarget(path: string): string | undefined {
	let existing = resolve(path)
	const missing: string[] = []
	while (!lstatSync(existing, { throwIfNoEntry: false })) {
		missing.unshift(basename(existing))
		existing = dirname(existing)
	}
	try {
		return join(realpathSync(existing), ...missing)
	} catch {
		return undefined // a link to nowhere: writing would create whatever it names
	}
}

function realRoots(dirs: string[]): string[] {
	return dirs.map(realTarget).filter((dir) => dir !== undefined)
}

/**
 * Whether writing `path` lands on an `.svg` inside one of `roots` (real paths). The name is
 * checked again here because a link called `a.svg` may point at any other file of the project.
 */
function staysInside(path: string, roots: string[]): boolean {
	const real = realTarget(path)
	if (real === undefined || extname(real).toLowerCase() !== ".svg") return false
	return roots.some((root) => {
		const rest = relative(root, real)
		return rest !== ".." && !rest.startsWith(`..${sep}`) && !isAbsolute(rest)
	})
}

function read(path: string): string | undefined {
	try {
		return readFileSync(path, "utf8")
	} catch {
		return undefined
	}
}

try {
	process.exitCode = main(process.argv.slice(2))
} catch (err) {
	console.error(`bpmnkit-md: ${err instanceof Error ? err.message : String(err)}`)
	process.exitCode = 1
}
