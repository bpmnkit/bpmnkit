/** SQL for `builds` and the deployment-token lookup used by artifact download. */

export type BuildStatus = "queued" | "running" | "succeeded" | "failed"
export type Profile = "cloud" | "release"

interface BuildRow {
	id: string
	status: BuildStatus
	profile: Profile
	source_hash: string
	artifact: string | null
	definition_hash: string | null
	process_ids: string
	job_types: string
	diagnostics: string
	created_at: number
	started_at: number | null
	duration_ms: number | null
}

export interface Build {
	id: string
	status: BuildStatus
	profile: Profile
	sourceHash: string
	artifact?: string
	definitionHash?: string
	processIds: string[]
	jobTypes: string[]
	diagnostics: unknown[]
	createdAt: number
	startedAt: number | null
	durationMs: number | null
}

const COLUMNS =
	"id, status, profile, source_hash, artifact, definition_hash, process_ids, job_types, diagnostics, created_at, started_at, duration_ms"

function toBuild(r: BuildRow): Build {
	return {
		id: r.id,
		status: r.status,
		profile: r.profile,
		sourceHash: r.source_hash,
		...(r.artifact === null ? {} : { artifact: r.artifact }),
		...(r.definition_hash === null ? {} : { definitionHash: r.definition_hash }),
		processIds: JSON.parse(r.process_ids),
		jobTypes: JSON.parse(r.job_types),
		diagnostics: JSON.parse(r.diagnostics),
		createdAt: r.created_at,
		startedAt: r.started_at,
		durationMs: r.duration_ms,
	}
}

export async function insertBuild(
	db: D1Database,
	b: {
		id: string
		profile: Profile
		sourceHash: string
		modelHash: string
		toolchain: string
		createdBy: string | null
		createdAt: number
	},
): Promise<void> {
	await db
		.prepare(
			"INSERT INTO builds (id, status, profile, source_hash, model_hash, toolchain, created_by, created_at) VALUES (?, 'queued', ?, ?, ?, ?, ?, ?)",
		)
		.bind(b.id, b.profile, b.sourceHash, b.modelHash, b.toolchain, b.createdBy, b.createdAt)
		.run()
}

export async function modelHashOf(db: D1Database, id: string): Promise<string | null> {
	const row = await db
		.prepare("SELECT model_hash AS h FROM builds WHERE id = ?")
		.bind(id)
		.first<{ h: string | null }>()
	return row?.h ?? null
}

export async function getBuild(db: D1Database, id: string): Promise<Build | null> {
	const row = await db
		.prepare(`SELECT ${COLUMNS} FROM builds WHERE id = ?`)
		.bind(id)
		.first<BuildRow>()
	return row === null ? null : toBuild(row)
}

export async function listBuilds(db: D1Database, limit: number): Promise<Build[]> {
	const { results } = await db
		.prepare(`SELECT ${COLUMNS} FROM builds ORDER BY created_at DESC, id DESC LIMIT ?`)
		.bind(limit)
		.all<BuildRow>()
	return results.map(toBuild)
}

/** An in-flight build older than this is presumed stuck and no longer blocks a rebuild. */
export const IN_FLIGHT_REUSE_MS = 30 * 60_000

/** A finished build wins over one still in flight; failed builds never dedupe (retry should rebuild). */
export async function findReusable(
	db: D1Database,
	sourceHash: string,
	toolchain: string,
	now: number,
): Promise<Build | null> {
	const row = await db
		.prepare(
			`SELECT ${COLUMNS} FROM builds WHERE source_hash = ? AND toolchain = ?
			 AND (status = 'succeeded' OR (status IN ('queued', 'running') AND created_at > ?))
			 ORDER BY (status = 'succeeded') DESC, created_at DESC LIMIT 1`,
		)
		.bind(sourceHash, toolchain, now - IN_FLIGHT_REUSE_MS)
		.first<BuildRow>()
	return row === null ? null : toBuild(row)
}

export async function markRunning(
	db: D1Database,
	id: string,
	startedAt: number,
	tokenHash: string,
	tokenExpiresAt: number,
): Promise<void> {
	await db
		.prepare(
			"UPDATE builds SET status = 'running', started_at = ?, upload_token_hash = ?, upload_token_expires_at = ? WHERE id = ?",
		)
		.bind(startedAt, tokenHash, tokenExpiresAt, id)
		.run()
}

export interface BuildResult {
	status: "succeeded" | "failed"
	artifact: string | null
	definitionHash: string | null
	processIds: unknown[]
	jobTypes: unknown[]
	diagnostics: unknown[]
	durationMs: number
}

/** Terminal write; also clears the upload token so a late upload cannot succeed. */
export async function finishBuild(db: D1Database, id: string, r: BuildResult): Promise<void> {
	await db
		.prepare(
			`UPDATE builds SET status = ?, artifact = ?, definition_hash = ?, process_ids = ?, job_types = ?, diagnostics = ?,
			 duration_ms = ?, upload_token_hash = NULL, upload_token_expires_at = NULL WHERE id = ?`,
		)
		.bind(
			r.status,
			r.artifact,
			r.definitionHash,
			JSON.stringify(r.processIds),
			JSON.stringify(r.jobTypes),
			JSON.stringify(r.diagnostics),
			r.durationMs,
			id,
		)
		.run()
}

export interface UploadAuth {
	status: BuildStatus
	tokenHash: string | null
	expiresAt: number | null
}

export async function getUploadAuth(db: D1Database, id: string): Promise<UploadAuth | null> {
	const row = await db
		.prepare("SELECT status, upload_token_hash, upload_token_expires_at FROM builds WHERE id = ?")
		.bind(id)
		.first<{
			status: BuildStatus
			upload_token_hash: string | null
			upload_token_expires_at: number | null
		}>()
	return row === null
		? null
		: {
				status: row.status,
				tokenHash: row.upload_token_hash,
				expiresAt: row.upload_token_expires_at,
			}
}

/** Atomically burns the token; false when someone else already did. */
/** Burns the upload token and records the SHA-256 of what the upload stores. */
export async function claimUploadToken(
	db: D1Database,
	id: string,
	tokenHash: string,
	sha256: string,
): Promise<boolean> {
	const res = await db
		.prepare(
			"UPDATE builds SET upload_token_hash = NULL, upload_token_expires_at = NULL, uploaded_artifact = ? WHERE id = ? AND upload_token_hash = ?",
		)
		.bind(sha256, id, tokenHash)
		.run()
	return (res.meta.changes ?? 0) > 0
}

export async function deploymentAllowsArtifact(
	db: D1Database,
	tokenHash: string,
	artifact: string,
): Promise<boolean> {
	const row = await db
		.prepare(
			"SELECT 1 AS ok FROM deployments WHERE artifact_token_hash = ? AND artifact = ? AND status != 'destroyed' LIMIT 1",
		)
		.bind(tokenHash, artifact)
		.first()
	return row !== null
}
