export interface BackendRow {
	url: string
	partitionId: number
	draining: boolean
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
