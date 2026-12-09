export interface BulkResult {
	ok: string[]
	failed: string[]
}

/** Runs all in parallel; one failure never aborts the rest. */
export async function runBulk(
	ids: string[],
	fn: (id: string) => Promise<unknown>,
): Promise<BulkResult> {
	const settled = await Promise.allSettled(ids.map(fn))
	const res: BulkResult = { ok: [], failed: [] }
	settled.forEach((s, i) => {
		;(s.status === "fulfilled" ? res.ok : res.failed).push(ids[i] as string)
	})
	return res
}
