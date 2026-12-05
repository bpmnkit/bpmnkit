/** SQL for `deployments`, the partition counter and the backend-list version (`envs.backends_version`). */

export interface BackendRow {
	url: string
	partitionId: number
	draining: boolean
}

export type DeploymentStatus =
	| "creating"
	| "active"
	| "draining"
	| "stopped"
	| "failed"
	| "destroyed"

export interface DeploymentRow {
	id: string
	env: string
	process_id: string
	version: number
	partition_id: number
	build_id: string
	artifact: string
	definition_hash: string
	status: DeploymentStatus
	fly_app: string | null
	fly_machine_id: string | null
	fly_volume_id: string | null
	region: string | null
	vm_size: string | null
	machine_state: string | null
	url: string | null
	active_instances: number
	next_timer_at: number | null
	artifact_token_hash: string | null
	previous_id: string | null
	error: string | null
	created_at: number
	updated_at: number
}

export interface DeploymentView {
	id: string
	env: string
	processId: string
	version: number
	partitionId: number
	buildId: string
	status: DeploymentStatus
	machineState: string | null
	activeInstances: number
	nextTimerAt: number | null
	url: string | null
	createdAt: number
	error?: string
	previousId?: string
}

export function toDeploymentView(r: DeploymentRow): DeploymentView {
	return {
		id: r.id,
		env: r.env,
		processId: r.process_id,
		version: r.version,
		partitionId: r.partition_id,
		buildId: r.build_id,
		status: r.status,
		machineState: r.machine_state,
		activeInstances: r.active_instances,
		nextTimerAt: r.next_timer_at,
		url: r.url,
		createdAt: r.created_at,
		...(r.error === null ? {} : { error: r.error }),
		...(r.previous_id === null ? {} : { previousId: r.previous_id }),
	}
}

/** Columns a caller may change after insert; `id`, `env`, `partition_id` and `created_at` are fixed. */
export type DeploymentPatch = Partial<
	Omit<DeploymentRow, "id" | "env" | "partition_id" | "created_at" | "updated_at">
>

const PATCHABLE = new Set<string>([
	"process_id",
	"version",
	"build_id",
	"artifact",
	"definition_hash",
	"status",
	"fly_app",
	"fly_machine_id",
	"fly_volume_id",
	"region",
	"vm_size",
	"machine_state",
	"url",
	"active_instances",
	"next_timer_at",
	"artifact_token_hash",
	"previous_id",
	"error",
])

export type NewDeployment = Pick<
	DeploymentRow,
	| "id"
	| "env"
	| "process_id"
	| "version"
	| "partition_id"
	| "build_id"
	| "artifact"
	| "definition_hash"
	| "region"
	| "vm_size"
	| "created_at"
>

export async function insertDeployment(db: D1Database, d: NewDeployment): Promise<void> {
	await db
		.prepare(
			`INSERT INTO deployments (id, env, process_id, version, partition_id, build_id, artifact, definition_hash,
			 status, region, vm_size, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'creating', ?, ?, ?, ?)`,
		)
		.bind(
			d.id,
			d.env,
			d.process_id,
			d.version,
			d.partition_id,
			d.build_id,
			d.artifact,
			d.definition_hash,
			d.region,
			d.vm_size,
			d.created_at,
			d.created_at,
		)
		.run()
}

export function getDeployment(db: D1Database, id: string): Promise<DeploymentRow | null> {
	return db.prepare("SELECT * FROM deployments WHERE id = ?").bind(id).first<DeploymentRow>()
}

export async function listDeployments(db: D1Database, env: string): Promise<DeploymentRow[]> {
	return (
		await db
			.prepare("SELECT * FROM deployments WHERE env = ? ORDER BY created_at DESC, id DESC")
			.bind(env)
			.all<DeploymentRow>()
	).results
}

/** Newest first, so `[0]` is the deployment a new one replaces. */
export async function activeFor(
	db: D1Database,
	env: string,
	processId: string,
): Promise<DeploymentRow[]> {
	return (
		await db
			.prepare(
				"SELECT * FROM deployments WHERE env = ? AND process_id = ? AND status = 'active' ORDER BY version DESC",
			)
			.bind(env, processId)
			.all<DeploymentRow>()
	).results
}

export async function hasCreating(db: D1Database, env: string, processId: string) {
	const row = await db
		.prepare(
			"SELECT 1 AS ok FROM deployments WHERE env = ? AND process_id = ? AND status = 'creating' LIMIT 1",
		)
		.bind(env, processId)
		.first()
	return row !== null
}

/** Versions are per (env, process) and never reused, so failed and destroyed rows count. */
export async function nextVersion(db: D1Database, env: string, processId: string) {
	const row = await db
		.prepare("SELECT MAX(version) AS v FROM deployments WHERE env = ? AND process_id = ?")
		.bind(env, processId)
		.first<{ v: number | null }>()
	return (row?.v ?? 0) + 1
}

export async function activeIdsForEnv(db: D1Database, env: string): Promise<string[]> {
	const { results } = await db
		.prepare("SELECT id FROM deployments WHERE env = ? AND status IN ('active', 'draining')")
		.bind(env)
		.all<{ id: string }>()
	return results.map((r) => r.id)
}

/**
 * Zeebe keys are signed 64-bit with the partition id above 51 counter bits, so ids 1..4095 keep
 * keys positive (the gateway rejects negative ones).
 */
export const MAX_PARTITION = 4095

/** Allocates the next partition id of an environment; ids are never handed out twice. */
export async function nextPartition(db: D1Database, env: string): Promise<number> {
	await db.prepare("INSERT OR IGNORE INTO partition_seq (env, next) VALUES (?, 1)").bind(env).run()
	const row = await db
		.prepare("UPDATE partition_seq SET next = next + 1 WHERE env = ? RETURNING next - 1 AS id")
		.bind(env)
		.first<{ id: number }>()
	if (row === null) throw new Error(`no partition counter for ${env}`)
	if (row.id > MAX_PARTITION)
		throw new Error(`environment ${env} has used all ${MAX_PARTITION} partitions`)
	return row.id
}

export async function bumpBackendsVersion(db: D1Database, env: string): Promise<void> {
	await db
		.prepare("UPDATE envs SET backends_version = backends_version + 1 WHERE name = ?")
		.bind(env)
		.run()
}

/** What the gateway sees of a row: nothing, or `url` plus the draining flag. */
function backendOf(r: Pick<DeploymentRow, "status" | "url">): string | null {
	if ((r.status !== "active" && r.status !== "draining") || r.url === null) return null
	return `${r.url} ${r.status}`
}

/** Applies `patch`; bumps the env's backend-list version when the row's backend entry changed. */
export async function updateDeployment(
	db: D1Database,
	id: string,
	patch: DeploymentPatch,
	now: number,
): Promise<void> {
	const entries = Object.entries(patch).filter(([k, v]) => v !== undefined && PATCHABLE.has(k))
	const affectsList = "status" in patch || "url" in patch
	const before = affectsList ? await getDeployment(db, id) : null
	const sets = [...entries.map(([k]) => `${k} = ?`), "updated_at = ?"].join(", ")
	await db
		.prepare(`UPDATE deployments SET ${sets} WHERE id = ?`)
		.bind(...entries.map(([, v]) => v), now, id)
		.run()
	if (before === null) return
	const after = { ...before, ...patch }
	if (backendOf(before) !== backendOf(after)) await bumpBackendsVersion(db, before.env)
}

/** Backends the gateway should route to: active ones, plus draining ones that still finish their instances. */
export async function listBackends(db: D1Database, env: string): Promise<BackendRow[]> {
	const rows = await db
		.prepare(
			"SELECT url, partition_id, status FROM deployments WHERE env = ? AND status IN ('active', 'draining') AND url IS NOT NULL ORDER BY partition_id",
		)
		.bind(env)
		.all<{ url: string; partition_id: number; status: string }>()
	return rows.results.map((r) => ({
		url: r.url,
		partitionId: r.partition_id,
		draining: r.status === "draining",
	}))
}
