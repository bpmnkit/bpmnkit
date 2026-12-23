import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { WorkerJob } from "../src/worker.js"
import { handle } from "../src/workers/cli.js"

function job(command: string, variables: Record<string, unknown> = {}): WorkerJob {
	return {
		jobKey: "k",
		type: "io.bpmnkit:cli:1",
		processInstanceKey: "pi",
		elementInstanceKey: "el",
		variables,
		customHeaders: { command, cwd: "/" },
	}
}

async function stdout(command: string, variables?: Record<string, unknown>): Promise<unknown> {
	return (await handle(job(command, variables))).stdout
}

beforeEach(() => {
	vi.stubEnv("BPMNKIT_CLI_ALLOWED", undefined)
	vi.stubEnv("CLI_TEST_SECRET", "s3cr3t; value")
})
afterEach(() => {
	vi.unstubAllEnvs()
	vi.restoreAllMocks()
})

describe("CLI worker placeholders", () => {
	const value = "a'b\"c; echo two $(echo three) `echo four` $HOME \\ & #"

	it("keeps variable values out of the shell text in every quoting context", async () => {
		for (const [template, expected] of [
			["printf %s {{v}}", value.replaceAll(" ", "")],
			['printf %s "{{v}}"', value],
			["printf %s '{{v}}'", value],
			["printf %s 'x{{v}}y'\"-{{v}}-\"", `x${value}y-${value}-`],
			["printf %s \"$(printf %s '{{v}}')\"", value],
			['printf %s "$(printf %s "{{v}}")" \'{{v}}\'', value + value],
			["printf %s \"`printf %s '{{v}}'`\"", value],
			["# it's a note\nprintf %s '{{v}}'", value],
			['printf %s "it\'s \\"{{v}}\\""', `it's "${value}"`],
			['printf %s "${{v}} \\{{v}}"', `$${value} \\${value}`],
			["cat <<EOF\nit's {{v}}\nEOF\nprintf %s '{{v}}'", `it's ${value}\n${value}`],
			["cat <<'EOF'\n$HOME `x` \\ {{v}}\nEOF", `$HOME \`x\` \\ ${value}\n`],
			["cat <<-\"EOF\" | cat\n\t{{v}}\n\tEOF\nprintf %s '{{v}}'", `${value}\n${value}`],
		] as const) {
			expect(await stdout(template, { v: value }), template).toBe(expected)
		}
	})

	it("splits an unquoted value into words", async () => {
		expect(await stdout("printf '[%s]' {{v}}", { v: "a b  c" })).toBe("[a][b][c]")
	})

	it("passes secrets through the environment and leaves unknown placeholders literal", async () => {
		expect(await stdout("printf %s '{{secrets.CLI_TEST_SECRET}}' {{nope}}")).toBe(
			"s3cr3t; value{{nope}}",
		)
	})

	it("does not interpolate a value again", async () => {
		expect(await stdout("printf %s '{{a}}'", { a: "{{b}}", b: "no" })).toBe("{{b}}")
	})

	it("takes only integers inside arithmetic", async () => {
		expect(await stdout("printf %s $(( ({{n}} + 1) * 2 ))'{{n}}'", { n: 4 })).toBe("104")
		await expect(handle(job("echo $(({{n}} + 1))", { n: "x[1]" }))).rejects.toThrow(/integer/)
	})

	it("logs the template and keeps secrets out of failures", async () => {
		const log = vi.spyOn(console, "log").mockImplementation(() => {})
		const command = "printf %s '{{secrets.CLI_TEST_SECRET}}' >&2; exit 3"
		await expect(handle(job(command))).rejects.toThrow(
			"Command exited with code 3: {{secrets.CLI_TEST_SECRET}}",
		)
		expect(log).toHaveBeenCalledWith(`[worker:cli] running: ${command}`)
	})
})

describe("BPMNKIT_CLI_ALLOWED", () => {
	beforeEach(() => {
		vi.stubEnv("BPMNKIT_CLI_ALLOWED", "echo, cat,printf,/usr/bin")
	})

	it("runs allowed commands with pipes, lists and redirects", async () => {
		for (const [template, expected] of [
			["echo a", "a\n"],
			["echo a | cat", "a\n"],
			["echo a && echo b || echo c; echo d", "a\nb\nd\n"],
			["echo a &\n wait_unused=1 >/dev/null", null],
			["echo 'x; id $(id) `id`' \"y; id\" z\\;id", "x; id $(id) `id` y; id z;id\n"],
			["echo a 2>&1 >/dev/null; >/dev/null echo b; echo c >| /dev/null", ""],
			["echo a \\\n  b # ; id", "a b\n"],
			["{{c}} x", "x\n"],
			["{{c}} 'x{{arg}}' \"$HOME_UNSET${HOME_UNSET:-d}\"", "x; id | id d\n"],
			["/usr/bin/printf %s ok;", "ok"],
		] as const) {
			const run = handle(job(template, { c: "echo", arg: "; id | id" }))
			if (expected === null) await expect(run, template).rejects.toThrow(/allowlist/)
			else expect((await run).stdout, template).toBe(expected)
		}
	})

	it("refuses anything that would start another command", async () => {
		const vars = { c: "id", empty: "", two: "f echo", args: "echo x" }
		for (const template of [
			"id",
			"echo a; id",
			"echo a;id",
			"echo a | id",
			"echo a || id",
			"echo a && id",
			"echo a & id",
			"echo a\nid",
			"echo a &>/dev/null id",
			"echo $(id)",
			'echo "$(id)"',
			"echo `id`",
			'echo "`id`"',
			"echo <(id)",
			"(id)",
			"{ id; }",
			"if echo; then id; fi",
			"! id",
			"echo() { id; }",
			"FOO=1 id",
			"PATH=/x echo",
			">/dev/null id",
			"2>/dev/null id",
			"> {{two}} id",
			"> {{empty}} id",
			"{{c}} x",
			"{{empty}} id",
			"{{empty}}# ; id",
			"$X id",
			"i\\d",
			"echo a $\\\n(id)",
			"echo a;i\\\nd",
			"echo $'a\\''; id; '",
			"echo ${X:-$(id)}",
			"echo ${X@P}",
			'echo "${X#\'"\'}" ; id ; "\'"',
			"cat <<EOF\n$(id)\nEOF",
			"/usr/bin/../../bin/id",
			"/usr/bin/i?",
			"echo 'a",
		]) {
			await expect(handle(job(template, vars)), template).rejects.toThrow(
				/allowlist|BPMNKIT_CLI_ALLOWED/,
			)
		}
	})
})
