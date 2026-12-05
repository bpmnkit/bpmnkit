/**
 * Deployment operations shared by the routes (rollback, start, stop, delete) and the Waker
 * Durable Object (create, in-place swap, reaping). Nothing here reads a Request.
 */
import { getBuild } from "../db/builds.js"
import {
	type DeploymentRow,
	activeFor,
	getDeployment,
	nextVersion,
	updateDeployment,
} from "../db/deployments.js"
import { getEnvRow } from "../db/envs.js"
import type { Deps } from "../deps.js"
import type { Env } from "../env.js"
import {
	type FlyApi,
	FlyApiError,
	type FlyMachineConfig,
	createFlyApi,
	vmGuest,
} from "../fly/index.js"
import { HttpError } from "../http.js"
import { secret, sha256Hex } from "../ids.js"

export interface Ops {
	env: Env
	deps: Deps
	fly: FlyApi
}

export const RUNNER_PORT = 8080
const HEALTH_ATTEMPTS = 30
const HEALTH_INTERVAL_MS = 2_000
const FETCH_TIMEOUT_MS = 20_000

const realSleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms))
export const sleepOf = (deps: Deps) => deps.sleep ?? realSleep

/** The injected Fly client, else the real one; 503 when the Worker has no Fly token. */
export function flyOf(deps: Deps, env: Env): FlyApi {
	if (deps.fly) return deps.fly(env)
	if (!env.FLY_API_TOKEN) throw new HttpError(503, "Fly is not configured (FLY_API_TOKEN missing)")
	return createFlyApi({
		token: env.FLY_API_TOKEN,
		org: env.FLY_ORG ?? "personal",
		// Unset in production; the local end-to-end points both at a fake Fly.
		...(env.FLY_API_URL ? { baseUrl: env.FLY_API_URL } : {}),
		...(env.FLY_GRAPHQL_URL ? { graphqlUrl: env.FLY_GRAPHQL_URL } : {}),
	})
}

export const opsOf = (deps: Deps, env: Env): Ops => ({ env, deps, fly: flyOf(deps, env) })

/** Where a process app is reached: through its environment's gateway, never directly. */
export interface BackendTarget {
	/** The environment's public gateway URL. */
	gatewayUrl: string
	/** The process app's Fly app name. */
	app: string
}

/** Resolves the gateway of `envName`; throws when the environment has none (nothing can be reached). */
export async function backendTarget(
	db: D1Database,
	envName: string,
	app: string,
): Promise<BackendTarget> {
	const gatewayUrl = (await getEnvRow(db, envName))?.gateway_url
	if (!gatewayUrl) throw new Error(`environment ${envName} has no gateway`)
	return { gatewayUrl, app }
}

/**
 * A request to a process app via the gateway's token-protected pass-through. The Worker cannot
 * resolve Flycast addresses (they are private to Fly), so the gateway dials them for it.
 */
export function backendFetch(
	env: Env,
	target: BackendTarget,
	path: string,
	init: RequestInit = {},
): Promise<Response> {
	const url = `${target.gatewayUrl.replace(/\/+$/, "")}/_bpmnkit/backends/${target.app}${path}`
	const headers = new Headers(init.headers)
	if (env.GATEWAY_TOKEN) headers.set("authorization", `Bearer ${env.GATEWAY_TOKEN}`)
	const req = new Request(url, { ...init, headers, signal: AbortSignal.timeout(FETCH_TIMEOUT_MS) })
	return env.GATEWAY ? env.GATEWAY.fetch(req) : fetch(req)
}

const message = (err: unknown) => (err instanceof Error ? err.message : String(err))

/** Bounded retries: a freshly started machine needs a moment before its listener is up. */
export async function waitHealthy(ops: Ops, target: BackendTarget): Promise<void> {
	let last = "no attempt"
	for (let i = 0; i < HEALTH_ATTEMPTS; i++) {
		try {
			// The runtime serves `/actuator/health` (Camunda-compatible); there is no bare `/health`.
			const res = await backendFetch(ops.env, target, "/actuator/health")
			if (res.ok) return
			last = `HTTP ${res.status}`
		} catch (err) {
			last = message(err)
		}
		await sleepOf(ops.deps)(HEALTH_INTERVAL_MS)
	}
	throw new Error(`health check failed after ${HEALTH_ATTEMPTS} attempts: ${last}`)
}

/**
 * `bk-<env>-<process>-<partition>-<deployment>`, lowercase, at most 63 characters (a DNS label).
 * Fly app names are global: without the deployment suffix env `eu` + process `west-order` and env
 * `eu-west` + process `order`, or two installs, would share a name, and a later delete of one
 * would remove the other's app. The suffix is the random tail of the deployment's ULID.
 */
export function appName(
	env: string,
	processId: string,
	partition: number,
	deploymentId: string,
): string {
	const head = `bk-${env}-`
	const unique =
		deploymentId
			.toLowerCase()
			.replace(/[^a-z0-9]/g, "")
			.slice(-8) || "x"
	const tail = `-${partition}-${unique}`
	const room = Math.max(1, 63 - head.length - tail.length)
	const slug =
		processId
			.toLowerCase()
			.replace(/[^a-z0-9]+/g, "-")
			.replace(/^-+|-+$/g, "")
			.slice(0, room)
			.replace(/-+$/, "") || "p"
	return `${head}${slug}${tail}`
}

/**
 * The address the gateway dials for this app; stored as the deployment `url` and published via
 * /internal/backends. The Worker itself never fetches it. `template` (env `FLYCAST_URL_TEMPLATE`,
 * contains `{app}`) lets a local relay stand in for Flycast.
 */
export const flycastUrl = (app: string, template?: string) =>
	template
		? template.replaceAll("{app}", app).replace(/\/+$/, "")
		: `http://${app}.flycast:${RUNNER_PORT}`

function runnerConfig(
	ops: Ops,
	row: DeploymentRow,
	app: string,
	volume: string,
	token: string,
): FlyMachineConfig {
	return {
		image: ops.env.RUNNER_IMAGE,
		env: {
			PORT: String(RUNNER_PORT),
			BPMNKIT_STATE_DIR: "/state",
			// Part of every key the runtime mints; fixed for the life of the volume.
			BPMNKIT_PARTITION_ID: String(row.partition_id),
			ARTIFACT_SHA: row.artifact,
			ARTIFACT_URL: `${ops.env.PUBLIC_URL}/internal/artifacts/${row.artifact}`,
			ARTIFACT_TOKEN: token,
		},
		guest: vmGuest(row.vm_size ?? "shared-cpu-1x"),
		mounts: [{ volume, path: "/state" }],
		services: [
			{
				protocol: "tcp",
				internal_port: RUNNER_PORT,
				ports: [{ port: RUNNER_PORT, handlers: ["http"] }],
				autostart: true,
				autostop: "stop",
				min_machines_running: 0,
			},
		],
		checks: {
			meta: {
				type: "http",
				port: RUNNER_PORT,
				path: "/_bpmnkit/meta",
				method: "GET",
				interval: "15s",
				timeout: "3s",
				grace_period: "5s",
			},
		},
	}
}

/**
 * Destroys machine, volume and app, in that order. Anything already gone (404) counts as done;
 * the returned list holds the real failures (callers decide whether those matter).
 */
export async function destroyResources(ops: Ops, row: DeploymentRow): Promise<string[]> {
	const errors: string[] = []
	const step = async (what: string, fn: () => Promise<void>) => {
		try {
			await fn()
		} catch (err) {
			if (!(err instanceof FlyApiError && err.status === 404))
				errors.push(`${what}: ${message(err)}`)
		}
	}
	const { fly_app: app, fly_machine_id: machine, fly_volume_id: volume } = row
	if (app === null) return errors
	if (machine !== null) {
		await step("destroy machine", () => ops.fly.destroyMachine(app, machine, { force: true }))
		await step("wait machine destroyed", () => ops.fly.waitMachine(app, machine, "destroyed"))
	}
	if (volume !== null) await step("delete volume", () => ops.fly.deleteVolume(app, volume))
	await step("delete app", () => ops.fly.deleteApp(app))
	return errors
}

/** Makes `id` the serving deployment and drains whatever it replaces. Returns the replaced row's id. */
export async function activate(ops: Ops, id: string, url: string): Promise<string | null> {
	const db = ops.env.DB
	const row = await getDeployment(db, id)
	if (row === null) return null
	const replaced = (await activeFor(db, row.env, row.process_id)).filter((d) => d.id !== id)
	const now = () => ops.deps.now()
	await updateDeployment(
		db,
		id,
		{
			status: "active",
			machine_state: "started",
			url,
			previous_id: replaced[0]?.id ?? null,
			error: null,
		},
		now(),
	)
	for (const d of replaced) await updateDeployment(db, d.id, { status: "draining" }, now())
	return replaced[0]?.id ?? null
}

/** New partition: app, Flycast IP, volume, machine, health, then activate. Failure cleans up and marks `failed`. */
export async function deployNew(ops: Ops, id: string): Promise<void> {
	const db = ops.env.DB
	const row = await getDeployment(db, id)
	if (row === null || row.status !== "creating") return
	const patch = (p: Parameters<typeof updateDeployment>[2]) =>
		updateDeployment(db, id, p, ops.deps.now())
	const app = appName(row.env, row.process_id, row.partition_id, row.id)
	const region = row.region ?? "fra"
	let url: string
	try {
		// First, so an environment without a gateway fails before any Fly resource exists.
		const target = await backendTarget(db, row.env, app)
		// The raw token only ever lives in the machine's env; D1 keeps the hash the artifact route checks.
		const token = secret("bkd_")
		await patch({ artifact_token_hash: await sha256Hex(token), fly_app: app })
		await ops.fly.createApp(app)
		await ops.fly.allocateFlycastIp(app)
		const volume = await ops.fly.createVolume(app, { name: "state", region, sizeGb: 1 })
		await patch({ fly_volume_id: volume.id })
		const machine = await ops.fly.createMachine(app, {
			region,
			config: runnerConfig(ops, row, app, volume.id, token),
		})
		await patch({ fly_machine_id: machine.id, machine_state: machine.state })
		await ops.fly.waitMachine(app, machine.id, "started", { timeoutSec: 60 })
		url = flycastUrl(app, ops.env.FLYCAST_URL_TEMPLATE)
		await waitHealthy(ops, target)
	} catch (err) {
		const current = (await getDeployment(db, id)) ?? row
		const leftovers = await destroyResources(ops, current)
		if (leftovers.length > 0) console.error(`cleanup of ${app} incomplete`, leftovers)
		await patch({
			status: "failed",
			error: message(err),
			fly_app: null,
			fly_machine_id: null,
			fly_volume_id: null,
			machine_state: null,
			artifact_token_hash: null,
		})
		return
	}
	await activate(ops, id, url)
}

/** Same definition hash: only the artifact changes, so the machine, volume and partition stay. */
export async function deploySwap(ops: Ops, id: string, buildId: string): Promise<void> {
	const db = ops.env.DB
	const row = await getDeployment(db, id)
	const build = await getBuild(db, buildId)
	if (row === null || build?.artifact === undefined) return
	const { fly_app: app, fly_machine_id: machineId, url } = row
	if (row.status !== "active" || app === null || machineId === null || url === null) return
	let original: FlyMachineConfig | undefined
	try {
		original = (await ops.fly.getMachine(app, machineId)).config
		// The runner's token only fetches the artifact on the deployment row, so the row moves first
		// (and goes back on failure); `build_id` and `version` wait for the health check.
		await updateDeployment(db, id, { artifact: build.artifact }, ops.deps.now())
		const updated = await ops.fly.updateMachine(app, machineId, {
			...original,
			env: {
				...original.env,
				ARTIFACT_SHA: build.artifact,
				// The URL carries the sha; leaving the old one made the restarted runner fetch the old binary.
				ARTIFACT_URL: `${ops.env.PUBLIC_URL}/internal/artifacts/${build.artifact}`,
			},
		})
		if (updated.state !== "started") await ops.fly.startMachine(app, machineId)
		await ops.fly.waitMachine(app, machineId, "started", { timeoutSec: 60 })
		await waitHealthy(ops, await backendTarget(db, row.env, app))
		await updateDeployment(
			db,
			id,
			{
				build_id: build.id,
				artifact: build.artifact,
				version: await nextVersion(db, row.env, row.process_id),
				machine_state: "started",
				error: null,
			},
			ops.deps.now(),
		)
	} catch (err) {
		// Put the old artifact back so a restart does not pick up a binary that failed its health check.
		if (original) await ops.fly.updateMachine(app, machineId, original).catch(() => {})
		await updateDeployment(db, id, { artifact: row.artifact }, ops.deps.now())
		await updateDeployment(
			db,
			id,
			{ error: `swap to build ${buildId} failed: ${message(err)}` },
			ops.deps.now(),
		)
	}
}

/** Wakes the Wakers of an environment's serving deployments so they refresh `activeInstances`. */
export async function pokeWakers(env: Env, ids: string[]): Promise<void> {
	await Promise.all(
		ids.map((id) =>
			env.WAKER.get(env.WAKER.idFromName(id))
				.fetch("https://waker/poke", { method: "POST", body: JSON.stringify({ id }) })
				.catch((err) => console.error("waker poke failed", err)),
		),
	)
}
