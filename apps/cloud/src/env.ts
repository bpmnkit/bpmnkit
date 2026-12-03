/** Bindings, vars and secrets (wrangler.jsonc). */
export interface Env {
	DB: D1Database
	/** sources/<buildId>.tar, artifacts/<sha256>, logs/<buildId>.ndjson */
	BUCKET: R2Bucket
	/** One BuildSession per build (idFromName(buildId)). */
	BUILD_SESSION: DurableObjectNamespace
	/** Service binding to the builder; tests inject a stub. Absent = `fetch(BUILDER_URL)`. */
	BUILDER?: Fetcher
	/** Service binding to the environment's gateway; tests inject a stub. Absent = global `fetch` to `envs.gateway_url`. */
	GATEWAY?: Fetcher
	BUILDER_URL: string
	/** Sent as `x-bpmnkit-builder-token` when set (builder-side shared secret). */
	BUILDER_TOKEN?: string
	/** Public origin of this Worker (upload URLs handed to the builder). */
	PUBLIC_URL: string
	/** The one origin CORS allows (studio). */
	CORS_ORIGIN: string
	/** Builder image lock hash; part of the build dedupe key. */
	TOOLCHAIN: string
	/** Cloudflare Access team domain (`<team>.cloudflareaccess.com`); empty = Access off. */
	ACCESS_TEAM_DOMAIN?: string
	ACCESS_AUD?: string
	/** Admin bearer, for bootstrapping the first API token. */
	BOOTSTRAP_TOKEN?: string

	// Phase 13 (deployments, Fly, gateway, waker) declares its bindings here.
	WAKER?: DurableObjectNamespace
	FLY_API_TOKEN?: string
	FLY_ORG?: string
	GATEWAY_TOKEN?: string
}
