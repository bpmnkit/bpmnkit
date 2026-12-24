/**
 * Command templates for the CLI worker.
 *
 * A `{{placeholder}}` never becomes shell text: `bindCommand` puts its value in
 * an environment variable and leaves a quoted-as-needed reference to it in the
 * command. `assertAllowedCommands` checks a template against an allowlist.
 */

/** The value of a placeholder key, or `undefined` to leave the placeholder as it is. */
export type Resolve = (key: string) => string | undefined

const PLACEHOLDER = /\{\{([\w.]+)\}\}/y

function stickyMatch(re: RegExp, text: string, at: number): RegExpExecArray | null {
	re.lastIndex = at
	return re.exec(text)
}

// ── Binding ───────────────────────────────────────────────────────────────────

/** What encloses the current position. Single quotes and comments are consumed whole. */
type Context = "command" | "double" | "paren" | "tick" | "arith" | "arith-paren"

interface HereDoc {
	delimiter: string
	stripTabs: boolean
	quoted: boolean
}

const HEREDOC = /<<(-?)[ \t]*(?:'([\w.-]+)'|"([\w.-]+)"|\\([\w.-]+)|([\w.-]+))/y

export function bindCommand(
	template: string,
	resolve: Resolve,
): { command: string; env: Record<string, string> } {
	const env: Record<string, string> = {}
	const names = new Map<string, string>()

	function reference(key: string): string | undefined {
		const value = resolve(key)
		if (value === undefined) return undefined
		let name = names.get(key)
		if (name === undefined) {
			name = `BPMNKIT_V${names.size}`
			names.set(key, name)
			env[name] = value
		}
		return `\${${name}}`
	}
	const replaceAll = (text: string, wrap: (ref: string) => string): string =>
		text.replace(/\{\{([\w.]+)\}\}/g, (match, key: string) => {
			const ref = reference(key)
			return ref === undefined ? match : wrap(ref)
		})

	let out = ""
	let i = 0
	const stack: Context[] = ["command"]
	let pending: HereDoc[] = []

	/** Copies the bodies of the here-documents announced on the line just ended. */
	function copyHereDocs(): void {
		for (const doc of pending) {
			while (i < template.length) {
				const newline = template.indexOf("\n", i)
				const end = newline === -1 ? template.length : newline + 1
				const line = template.slice(i, end)
				i = end
				const text = line.replace(/\n$/, "")
				if ((doc.stripTabs ? text.replace(/^\t+/, "") : text) === doc.delimiter) {
					out += line
					break
				}
				// A quoted delimiter is emitted unquoted so references expand; escaping
				// keeps the rest of the body literal, as the quotes did.
				out += replaceAll(doc.quoted ? line.replace(/[\\$`]/g, "\\$&") : line, (ref) => ref)
			}
		}
		pending = []
	}

	while (i < template.length) {
		const context = stack[stack.length - 1] ?? "command"
		const arithmetic = context === "arith" || context === "arith-paren"
		const char = template[i] as string

		const placeholder = stickyMatch(PLACEHOLDER, template, i)
		if (placeholder) {
			const key = placeholder[1] as string
			const ref = reference(key)
			// Some shells evaluate the text of an expanded variable in arithmetic.
			if (ref !== undefined && arithmetic && !/^\s*[-+]?\d+\s*$/.test(resolve(key) ?? "")) {
				throw new Error(`CLI command uses {{${key}}} in arithmetic, so it must be an integer`)
			}
			out += ref ?? placeholder[0]
			i += placeholder[0].length
			continue
		}

		if (char === "\\") {
			const next = stickyMatch(PLACEHOLDER, template, i + 1)
			if (next && resolve(next[1] as string) !== undefined) {
				// The backslash must not escape the `$` of the reference that follows.
				if (context === "double") out += "\\\\"
				i++
				continue
			}
			out += template.slice(i, i + 2)
			i += 2
			continue
		}
		if (char === "$") {
			const next = stickyMatch(PLACEHOLDER, template, i + 1)
			if (next && resolve(next[1] as string) !== undefined) {
				// A literal dollar sign: `$${…}` would read as `$$`, the process id.
				out += "\\$"
				i++
				continue
			}
		}
		if (char === "`") {
			if (context === "tick") stack.pop()
			else stack.push("tick")
			out += char
			i++
			continue
		}
		if (template.startsWith("$((", i)) {
			stack.push("arith")
			out += "$(("
			i += 3
			continue
		}
		if (template.startsWith("$(", i)) {
			stack.push("paren")
			out += "$("
			i += 2
			continue
		}
		if (char === '"') {
			if (context === "double") stack.pop()
			else stack.push("double")
			out += char
			i++
			continue
		}
		if (context === "double") {
			out += char
			i++
			continue
		}
		if (char === "(") {
			if (!arithmetic && template[i + 1] === "(") {
				stack.push("arith")
				out += "(("
				i += 2
				continue
			}
			stack.push(arithmetic ? "arith-paren" : "paren")
		} else if (char === ")") {
			if (context === "arith" && template[i + 1] === ")") {
				out += char
				i++
			}
			if (context !== "command" && context !== "tick") stack.pop()
		} else if (char === "'") {
			const close = template.indexOf("'", i + 1)
			const end = close === -1 ? template.length : close + 1
			out += replaceAll(template.slice(i, end), (ref) => `'"${ref}"'`)
			i = end
			continue
		} else if (
			char === "#" &&
			!arithmetic &&
			(i === 0 || /[ \t\n;|&()]/.test(template[i - 1] ?? ""))
		) {
			const newline = template.indexOf("\n", i)
			const end = newline === -1 ? template.length : newline
			out += template.slice(i, end)
			i = end
			continue
		} else if (template.startsWith("<<<", i)) {
			out += "<<<"
			i += 3
			continue
		} else if (char === "<" && !arithmetic) {
			const doc = stickyMatch(HEREDOC, template, i)
			if (doc) {
				const quotedDelimiter = doc[2] ?? doc[3] ?? doc[4]
				const delimiter = quotedDelimiter ?? (doc[5] as string)
				pending.push({
					delimiter,
					stripTabs: doc[1] === "-",
					quoted: quotedDelimiter !== undefined,
				})
				out += `<<${doc[1]}${delimiter}`
				i += doc[0].length
				continue
			}
		} else if (char === "\n" && pending.length > 0) {
			out += char
			i++
			copyHereDocs()
			continue
		}
		out += char
		i++
	}
	return { command: out, env }
}

// ── Allowlist ─────────────────────────────────────────────────────────────────

const REDIRECT = /<>|<&|<|>>|>\||>&|>/y
/** `${…}` forms whose text holds no quoting or nested expansion. */
const SIMPLE_EXPANSION = /\$\{(?:#?\w+|\w+(?::?[-+=?]|##?|%%?)[^'"\\$`{}\n]*)\}/y

function isAllowed(name: string, allowed: readonly string[]): boolean {
	if (/[*?[{]/.test(name) || name.split("/").includes("..")) return false
	return allowed.some((p) => name === p || name.startsWith(`${p}/`))
}

/**
 * Throws unless every simple command in `template` is in `allowed`. Understands
 * lists, pipes, quotes and redirects; whatever else could start a command —
 * or could be read differently by different shells — is refused.
 */
export function assertAllowedCommands(
	template: string,
	resolve: Resolve,
	allowed: readonly string[],
): void {
	const refuse = (what: string): never => {
		throw new Error(`CLI command uses ${what}, which BPMNKIT_CLI_ALLOWED does not permit.`)
	}

	/** The word being read; `null` between words. */
	let word: string | null = null
	/** The word is only digits so far, so a redirect after it takes it as its descriptor. */
	let bare = true
	/** The word depends on a shell expansion, so its text is unknown. */
	let dynamic = false
	let named = false
	let redirectTarget = false
	let quoted = false
	let i = 0

	const add = (text: string, literal = false): void => {
		word = (word ?? "") + text
		if (literal || !/^\d*$/.test(text)) bare = false
	}
	const endWord = (): void => {
		if (word === null) return
		if (redirectTarget) redirectTarget = false
		else if (!named) {
			named = true
			if (dynamic || !isAllowed(word, allowed)) {
				throw new Error(
					`CLI command "${word}" is not in the allowlist. Set BPMNKIT_CLI_ALLOWED to allow it.`,
				)
			}
		}
		word = null
		bare = true
		dynamic = false
	}

	while (i < template.length) {
		const char = template[i] as string

		const placeholder = stickyMatch(PLACEHOLDER, template, i)
		const value = placeholder ? resolve(placeholder[1] as string) : undefined
		if (placeholder && value !== undefined) {
			if (quoted || redirectTarget) add(value, true)
			else {
				// The shell splits an unquoted value into words, and drops an empty one.
				for (const c of value) {
					if (c === " " || c === "\t" || c === "\n") endWord()
					else add(c, true)
				}
			}
			i += placeholder[0].length
			continue
		}

		if (char === "\\") {
			const next = template[i + 1]
			if (next === "\n") {
				// Joined lines could form an operator; after a blank they cannot.
				if (!quoted && i > 0 && !/[ \t\n]/.test(template[i - 1] ?? "")) {
					refuse("a line continuation inside a word")
				}
				if (quoted && template[i - 1] === "$") refuse("a line continuation inside a word")
			} else add(next ?? "", true)
			i += 2
			continue
		}
		if (char === "`") refuse("command substitution")
		if (char === "$") {
			const next = template[i + 1] ?? ""
			if (next === "(") refuse("command substitution")
			if (next === "[" || (next === "'" && !quoted)) refuse(`$${next}`)
			if (next === "{") {
				const expansion = stickyMatch(SIMPLE_EXPANSION, template, i)
				if (!expansion) refuse("a nested parameter expansion")
				i += expansion?.[0].length ?? 0
			} else i++
			add("$", true)
			dynamic = true
			continue
		}
		if (char === '"') {
			quoted = !quoted
			add("", true)
			i++
			continue
		}
		if (quoted) {
			add(char, true)
			i++
			continue
		}
		if (char === "'") {
			const close = template.indexOf("'", i + 1)
			if (close === -1) refuse("an unterminated quote")
			const text = template.slice(i + 1, close)
			add(
				text.replace(/\{\{([\w.]+)\}\}/g, (match, key: string) => resolve(key) ?? match),
				true,
			)
			i = close + 1
			continue
		}
		if (char === "(" || char === ")") refuse("grouping or a subshell")
		if (template.startsWith("<<", i)) refuse("a here-document")
		const redirect = stickyMatch(REDIRECT, template, i)
		if (redirect) {
			if (word !== null && bare) word = null
			endWord()
			redirectTarget = true
			i += redirect[0].length
			continue
		}
		if (char === ";" || char === "|" || char === "&" || char === "\n") {
			endWord()
			named = false
			redirectTarget = false
			i++
			continue
		}
		if (char === " " || char === "\t") {
			endWord()
			i++
			continue
		}
		if (char === "#" && (i === 0 || /[ \t\n;|&]/.test(template[i - 1] ?? ""))) {
			const newline = template.indexOf("\n", i)
			i = newline === -1 ? template.length : newline
			continue
		}
		add(char)
		i++
	}
	if (quoted) refuse("an unterminated quote")
	endWord()
}
