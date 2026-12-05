/**
 * A D1 stand-in on Node's built-in SQLite running the real migrations (copied from
 * apps/drop/tests/d1.ts). Implements only `prepare().bind().first()/all()/run()`, `batch()`, `exec()`.
 */
import { readFileSync, readdirSync } from "node:fs"
import { join } from "node:path"
import { DatabaseSync } from "node:sqlite"

type Row = Record<string, unknown>

function normalise(row: Row | undefined): Row | null {
	// node:sqlite returns null-prototype objects; tests compare against literals.
	return row ? { ...row } : null
}

/** Applies every migration in `migrations/`, in filename order, to a fresh database. */
export function migratedDb(): D1Database {
	const db = new DatabaseSync(":memory:")
	db.exec("PRAGMA foreign_keys = ON")
	const dir = join(import.meta.dirname, "..", "..", "migrations")
	for (const file of readdirSync(dir).sort()) {
		if (file.endsWith(".sql")) db.exec(readFileSync(join(dir, file), "utf8"))
	}
	return wrap(db)
}

/** Counts the statements that actually changed something — see {@link writeCount}. */
const WRITES = Symbol.for("bpmnkit.test.d1.writes")

/**
 * How many rows-changing statements a database has run.
 *
 * The autosave's whole design is a claim about write *rate* — one save per
 * thirty seconds, at most two milestone writes an hour — and a row count cannot
 * tell a single insert from an insert followed by a hundred updates. This can.
 */
export function writeCount(db: D1Database): number {
	return (db as unknown as Record<symbol, number>)[WRITES] ?? 0
}

function wrap(db: DatabaseSync): D1Database {
	const counter = { n: 0 }
	const count = (sql: string) => {
		if (/^\s*(INSERT|UPDATE|DELETE)/i.test(sql)) counter.n += 1
	}

	function prepare(sql: string): D1PreparedStatement {
		let params: unknown[] = []
		const stmt: D1PreparedStatement = {
			bind(...args: unknown[]) {
				params = args
				return stmt
			},
			async first<T>(column?: string) {
				const row = normalise(db.prepare(sql).get(...(params as never[])) as Row | undefined)
				if (row === null) return null
				return (column === undefined ? row : row[column]) as T
			},
			async all<T>() {
				const results = (db.prepare(sql).all(...(params as never[])) as Row[]).map(
					(r) => ({ ...r }) as T,
				)
				return { results, success: true, meta: {} } as D1Result<T>
			},
			async run<T>() {
				count(sql)
				const info = db.prepare(sql).run(...(params as never[]))
				return {
					results: [] as T[],
					success: true,
					meta: { changes: Number(info.changes) },
				} as unknown as D1Result<T>
			},
			raw: async () => [],
		} as unknown as D1PreparedStatement
		return stmt
	}

	return {
		get [WRITES]() {
			return counter.n
		},
		prepare,
		async batch<T>(statements: D1PreparedStatement[]) {
			// D1 runs a batch as one transaction; so does this, so a half-applied
			// prune can never be what a test observes.
			db.exec("BEGIN")
			try {
				const out: D1Result<T>[] = []
				for (const s of statements) out.push(await s.run<T>())
				db.exec("COMMIT")
				return out
			} catch (err) {
				db.exec("ROLLBACK")
				throw err
			}
		},
		async exec(sql: string) {
			db.exec(sql)
			return { count: 0, duration: 0 }
		},
		dump: async () => new ArrayBuffer(0),
		withSession: () => {
			throw new Error("not implemented")
		},
	} as unknown as D1Database
}
