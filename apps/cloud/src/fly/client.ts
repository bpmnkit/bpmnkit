import { type FlyApi, FlyApiError, type FlyMachine, type FlyVolume } from "./types.js"

export interface FlyClientOptions {
	token: string
	org: string
	fetch?: typeof fetch
	baseUrl?: string
	graphqlUrl?: string
	/** Injectable so tests do not wait on real backoff. */
	sleep?: (ms: number) => Promise<void>
}

const RETRIES = 2
const BACKOFF_MS = 250

const realSleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms))
const enc = encodeURIComponent

export function createFlyApi(opts: FlyClientOptions): FlyApi {
	// Bound so Workers do not throw "Illegal invocation" when called detached.
	const doFetch = opts.fetch ?? globalThis.fetch.bind(globalThis)
	const baseUrl = (opts.baseUrl ?? "https://api.machines.dev/v1").replace(/\/+$/, "")
	const graphqlUrl = opts.graphqlUrl ?? "https://api.fly.io/graphql"
	const sleep = opts.sleep ?? realSleep

	async function send(
		method: string,
		url: string,
		path: string,
		body?: unknown,
	): Promise<{ status: number; text: string }> {
		for (let attempt = 0; ; attempt++) {
			const res = await doFetch(url, {
				method,
				headers: {
					Authorization: `Bearer ${opts.token}`,
					...(body !== undefined ? { "Content-Type": "application/json" } : {}),
				},
				...(body !== undefined ? { body: JSON.stringify(body) } : {}),
			})
			const text = await res.text()
			const retryable = res.status === 429 || res.status >= 500
			if (retryable && attempt < RETRIES) {
				await sleep(BACKOFF_MS * 2 ** attempt)
				continue
			}
			if (res.status < 200 || res.status >= 300) {
				throw new FlyApiError(res.status, method, path, text)
			}
			return { status: res.status, text }
		}
	}

	const rest = async (method: string, path: string, body?: unknown) =>
		send(method, `${baseUrl}${path}`, path, body)

	const json = async <T>(method: string, path: string, body?: unknown): Promise<T> => {
		const { text } = await rest(method, path, body)
		return JSON.parse(text) as T
	}

	/** Runs `fn`, turning the listed statuses into success. */
	const tolerate = async (fn: () => Promise<unknown>, ok: (e: FlyApiError) => boolean) => {
		try {
			await fn()
		} catch (e) {
			if (!(e instanceof FlyApiError && ok(e))) throw e
		}
	}

	const m = (app: string) => `/apps/${enc(app)}/machines`

	return {
		createApp: (name) =>
			tolerate(
				() => rest("POST", "/apps", { app_name: name, org_slug: opts.org }),
				// Fly answers 422 "Name has already been taken" for an existing app.
				(e) => e.status === 409 || (e.status === 422 && /already|taken/i.test(e.body)),
			),

		deleteApp: (name) =>
			tolerate(
				() => rest("DELETE", `/apps/${enc(name)}`),
				(e) => e.status === 404,
			),

		async allocateFlycastIp(app) {
			const path = "graphql"
			const { text } = await send("POST", graphqlUrl, path, {
				query:
					"mutation($input: AllocateIPAddressInput!) { allocateIpAddress(input: $input) { ipAddress { address } } }",
				variables: { input: { appId: app, type: "private_v6" } },
			})
			const res = JSON.parse(text) as {
				data?: { allocateIpAddress?: { ipAddress?: { address?: string } } }
				errors?: { message?: string }[]
			}
			if (res.errors?.length) {
				throw new FlyApiError(
					200,
					"POST",
					path,
					res.errors.map((e) => e.message ?? "unknown error").join("; "),
				)
			}
			const addr = res.data?.allocateIpAddress?.ipAddress?.address
			if (!addr) throw new FlyApiError(200, "POST", path, "no address in GraphQL response")
			return addr
		},

		createVolume: (app, v) =>
			json<FlyVolume>("POST", `/apps/${enc(app)}/volumes`, {
				name: v.name,
				region: v.region,
				size_gb: v.sizeGb,
			}),

		async deleteVolume(app, id) {
			await rest("DELETE", `/apps/${enc(app)}/volumes/${enc(id)}`)
		},

		createMachine: (app, i) =>
			json<FlyMachine>("POST", m(app), {
				...(i.name ? { name: i.name } : {}),
				region: i.region,
				config: i.config,
			}),

		getMachine: (app, id) => json<FlyMachine>("GET", `${m(app)}/${enc(id)}`),

		updateMachine: (app, id, config) =>
			json<FlyMachine>("POST", `${m(app)}/${enc(id)}`, { config }),

		async startMachine(app, id) {
			await rest("POST", `${m(app)}/${enc(id)}/start`)
		},

		async stopMachine(app, id) {
			await rest("POST", `${m(app)}/${enc(id)}/stop`)
		},

		async destroyMachine(app, id, o) {
			await rest("DELETE", `${m(app)}/${enc(id)}${o?.force ? "?force=true" : ""}`)
		},

		async waitMachine(app, id, state, o) {
			const timeout = o?.timeoutSec ?? 60
			await rest("GET", `${m(app)}/${enc(id)}/wait?state=${state}&timeout=${timeout}`)
		},
	}
}
