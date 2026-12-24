/** How long a call the proxy makes to a cluster may take, its body included. */
export const CLUSTER_TIMEOUT_MS = 30_000

/** A deployment uploads and parses its models, so it gets longer. */
export const DEPLOY_TIMEOUT_MS = 60_000

/**
 * `fetch` for the proxy's own cluster calls. A cluster that accepts a connection and never
 * answers would otherwise hold a worker, a trigger or a chat request for good.
 */
export function clusterFetch(
	url: string,
	init: RequestInit = {},
	timeoutMs = CLUSTER_TIMEOUT_MS,
): Promise<Response> {
	return fetch(url, { ...init, signal: AbortSignal.timeout(timeoutMs) })
}
