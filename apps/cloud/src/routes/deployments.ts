import { type Build, getBuild, modelHashOf } from "../db/builds.js"
import {
	type DeploymentRow,
	activeFor,
	getDeployment,
	hasCreating,
	insertDeployment,
	listDeployments,
	nextPartition,
	nextVersion,
	toDeploymentView,
	updateDeployment,
} from "../db/deployments.js"
import { getEnvRow } from "../db/envs.js"
import {
	type Ops,
	backendTarget,
	destroyResources,
	flyOf,
	opsOf,
	sleepOf,
	waitHealthy,
} from "../deploy/ops.js"
import { vmGuest } from "../fly/index.js"
import { HttpError, json } from "../http.js"
import type { Ctx, Route } from "../router.js"

const ENV_NAME = /^[a-z0-9-]{1,32}$/
/** Statuses after which `/events` has nothing more to say about creation. */
const SETTLED = new Set(["active", "failed", "stopped", "destroyed"])
const EVENT_POLL_MS = 1_000
const EVENT_MAX_POLLS = 900

const waker = (c: Ctx, id: string) => c.env.WAKER.get(c.env.WAKER.idFromName(id))

async function require_(c: Ctx): Promise<DeploymentRow> {
	const id = c.params.id as string
	const row = await getDeployment(c.env.DB, id)
	if (row === null) throw new HttpError(404, `deployment ${id} not found`)
	return row
}

async function readBody(request: Request): Promise<Record<string, unknown>> {
	try {
		const body = await request.json()
		if (typeof body === "object" && body !== null && !Array.isArray(body)) {
			return body as Record<string, unknown>
		}
	} catch {}
	throw new HttpError(400, "expected a JSON object body")
}

function optString(body: Record<string, unknown>, key: string): string | undefined {
	const v = body[key]
	if (v === undefined) return undefined
	if (typeof v !== "string" || v === "")
		throw new HttpError(400, `${key} must be a non-empty string`)
	return v
}

/**
 * Deploys `build` to `envName`: in place when the active deployment of that process has the same
 * definition hash, otherwise as a new partition. The work runs in the deployment's Waker.
 */
async function startDeployment(
	c: Ctx,
	build: Build,
	envName: string,
	opts: { region?: string; vm?: string },
): Promise<Response> {
	const db = c.env.DB
	// First process only: a multi-process build is deployed as one runtime keyed by its first process id.
	const processId = build.processIds[0]
	if (
		build.status !== "succeeded" ||
		build.artifact === undefined ||
		build.definitionHash === undefined
	) {
		throw new HttpError(
			409,
			`build ${build.id} is ${build.status}, not a succeeded build with an artifact`,
		)
	}
	if (typeof processId !== "string") throw new HttpError(409, `build ${build.id} has no process`)
	const env = await getEnvRow(db, envName)
	if (env === null) throw new HttpError(404, `environment ${envName} not found`)
	if (await hasCreating(db, envName, processId)) {
		throw new HttpError(409, `a deployment of ${processId} is already being created in ${envName}`)
	}
	const current = (await activeFor(db, envName, processId))[0]
	if (current?.artifact === build.artifact) return json(toDeploymentView(current))

	// In place only for the same model (the source minus XML comments; e.g. a toolchain rebuild).
	// The definition hash covers structure, not behaviour: a renamed message, a changed condition,
	// timer or job type keeps it, yet resumed instances would wait on the old behaviour forever.
	// Any model change is a new version on a new partition ("versions do not migrate").
	const model = await modelHashOf(db, build.id)
	const sameModel =
		current !== undefined && model !== null && (await modelHashOf(db, current.build_id)) === model
	if (
		current !== undefined &&
		sameModel &&
		current.definition_hash === build.definitionHash &&
		current.fly_machine_id !== null
	) {
		await waker(c, current.id).fetch("https://waker/deploy", {
			method: "POST",
			body: JSON.stringify({ kind: "swap", id: current.id, buildId: build.id }),
		})
		return json({ id: current.id, status: current.status, inPlace: true }, { status: 202 })
	}

	const vm = opts.vm ?? env.vm_size
	try {
		vmGuest(vm)
	} catch {
		throw new HttpError(400, `unknown vm size ${vm}`)
	}
	const id = c.deps.id()
	const row = {
		id,
		env: envName,
		process_id: processId,
		version: await nextVersion(db, envName, processId),
		partition_id: await nextPartition(db, envName),
		build_id: build.id,
		artifact: build.artifact,
		definition_hash: build.definitionHash,
		region: opts.region ?? env.region,
		vm_size: vm,
		created_at: c.deps.now(),
	}
	try {
		await insertDeployment(db, row)
	} catch (err) {
		// A concurrent deploy that also passed `hasCreating` loses here (unique index, migration 0002).
		if (String(err).includes("UNIQUE")) {
			throw new HttpError(
				409,
				`a deployment of ${processId} is already being created in ${envName}`,
			)
		}
		throw err
	}
	try {
		await waker(c, id).fetch("https://waker/deploy", {
			method: "POST",
			body: JSON.stringify({ kind: "new", id }),
		})
	} catch (err) {
		await updateDeployment(
			db,
			id,
			{ status: "failed", error: "could not start the deploy job" },
			c.deps.now(),
		)
		throw err
	}
	return json(
		{ id, status: "creating" },
		{ status: 202, headers: { location: `/deployments/${id}` } },
	)
}

async function create(c: Ctx): Promise<Response> {
	flyOf(c.deps, c.env) // 503 before any row is written
	const body = await readBody(c.request)
	const buildId = optString(body, "buildId")
	if (buildId === undefined) throw new HttpError(400, "buildId is required")
	const envName = optString(body, "env") ?? "default"
	if (!ENV_NAME.test(envName)) throw new HttpError(400, "env must match [a-z0-9-]{1,32}")
	const build = await getBuild(c.env.DB, buildId)
	if (build === null) throw new HttpError(404, `build ${buildId} not found`)
	const region = optString(body, "region")
	const vm = optString(body, "vm")
	return startDeployment(c, build, envName, {
		...(region === undefined ? {} : { region }),
		...(vm === undefined ? {} : { vm }),
	})
}

async function list(c: Ctx): Promise<Response> {
	const env = c.url.searchParams.get("env") ?? "default"
	return json({ items: (await listDeployments(c.env.DB, env)).map(toDeploymentView) })
}

async function get(c: Ctx): Promise<Response> {
	return json(toDeploymentView(await require_(c)))
}

function events(c: Ctx): Response {
	const id = c.params.id as string
	const db = c.env.DB
	const sleep = sleepOf(c.deps)
	const enc = new TextEncoder()
	let cancelled = false
	const body = new ReadableStream<Uint8Array>({
		async start(controller) {
			let last = ""
			try {
				for (let i = 0; i < EVENT_MAX_POLLS && !cancelled; i++) {
					const row = await getDeployment(db, id)
					if (row === null) break
					const view = toDeploymentView(row)
					const text = JSON.stringify(view)
					if (text !== last) {
						last = text
						controller.enqueue(enc.encode(`event: status\ndata: ${text}\n\n`))
					}
					if (SETTLED.has(row.status)) break
					await sleep(EVENT_POLL_MS)
				}
			} finally {
				if (!cancelled) controller.close()
			}
		},
		cancel() {
			cancelled = true
		},
	})
	return new Response(body, {
		headers: { "content-type": "text/event-stream", "cache-control": "no-cache" },
	})
}

/** The state a stopped deployment returns to: serving if nothing else is, otherwise draining. */
async function servingState(ops: Ops, row: DeploymentRow): Promise<"active" | "draining"> {
	const others = (await activeFor(ops.env.DB, row.env, row.process_id)).filter(
		(d) => d.id !== row.id,
	)
	return others.length === 0 ? "active" : "draining"
}

async function bringUp(ops: Ops, row: DeploymentRow): Promise<void> {
	const { fly_app: app, fly_machine_id: machine } = row
	if (app === null || machine === null) {
		throw new HttpError(409, `deployment ${row.id} has no machine`)
	}
	try {
		const state = (await ops.fly.getMachine(app, machine)).state
		if (state !== "started") await ops.fly.startMachine(app, machine)
		await ops.fly.waitMachine(app, machine, "started", { timeoutSec: 60 })
		await waitHealthy(ops, await backendTarget(ops.env.DB, row.env, app))
	} catch (err) {
		throw new HttpError(
			502,
			`could not start ${row.id}: ${err instanceof Error ? err.message : err}`,
		)
	}
}

async function start(c: Ctx): Promise<Response> {
	const row = await require_(c)
	const ops = opsOf(c.deps, c.env)
	if (row.status === "active" || row.status === "draining") return json(toDeploymentView(row))
	if (row.status !== "stopped") throw new HttpError(409, `deployment is ${row.status}, not stopped`)
	await bringUp(ops, row)
	const status = await servingState(ops, row)
	await updateDeployment(c.env.DB, row.id, { status, machine_state: "started" }, c.deps.now())
	return json(toDeploymentView((await getDeployment(c.env.DB, row.id)) as DeploymentRow))
}

async function stop(c: Ctx): Promise<Response> {
	const row = await require_(c)
	const ops = opsOf(c.deps, c.env)
	if (row.status === "stopped") return json(toDeploymentView(row))
	const { fly_app: app, fly_machine_id: machine } = row
	if ((row.status !== "active" && row.status !== "draining") || app === null || machine === null) {
		throw new HttpError(409, `deployment is ${row.status}, cannot stop`)
	}
	try {
		await ops.fly.stopMachine(app, machine)
		await ops.fly.waitMachine(app, machine, "stopped", { timeoutSec: 60 })
	} catch (err) {
		throw new HttpError(
			502,
			`could not stop ${row.id}: ${err instanceof Error ? err.message : err}`,
		)
	}
	await updateDeployment(
		c.env.DB,
		row.id,
		{ status: "stopped", machine_state: "stopped" },
		c.deps.now(),
	)
	return json(toDeploymentView((await getDeployment(c.env.DB, row.id)) as DeploymentRow))
}

async function machineAlive(ops: Ops, row: DeploymentRow): Promise<boolean> {
	if (row.fly_app === null || row.fly_machine_id === null) return false
	try {
		return (await ops.fly.getMachine(row.fly_app, row.fly_machine_id)).state !== "destroyed"
	} catch {
		return false
	}
}

async function rollback(c: Ctx): Promise<Response> {
	const row = await require_(c)
	const ops = opsOf(c.deps, c.env)
	if (row.status !== "active") throw new HttpError(409, `deployment is ${row.status}, not active`)
	if (row.previous_id === null)
		throw new HttpError(409, `deployment ${row.id} has no previous deployment`)
	const prev = await getDeployment(c.env.DB, row.previous_id)
	if (prev === null) throw new HttpError(409, `previous deployment ${row.previous_id} is gone`)

	if (
		(prev.status === "draining" || prev.status === "stopped") &&
		(await machineAlive(ops, prev))
	) {
		await bringUp(ops, prev)
		const now = () => c.deps.now()
		// Activate first so the gateway never sees an environment without an active backend.
		await updateDeployment(
			c.env.DB,
			prev.id,
			{ status: "active", machine_state: "started", previous_id: row.id },
			now(),
		)
		await updateDeployment(c.env.DB, row.id, { status: "draining" }, now())
		await Promise.all([prev.id, row.id].map((id) => poke(c, id)))
		return json(toDeploymentView((await getDeployment(c.env.DB, prev.id)) as DeploymentRow))
	}

	const build = await getBuild(c.env.DB, prev.build_id)
	if (build === null)
		throw new HttpError(409, `build ${prev.build_id} of the previous deployment is gone`)
	return startDeployment(c, build, prev.env, {
		...(prev.region === null ? {} : { region: prev.region }),
		...(prev.vm_size === null ? {} : { vm: prev.vm_size }),
	})
}

const poke = (c: Ctx, id: string) =>
	waker(c, id)
		.fetch("https://waker/poke", { method: "POST", body: JSON.stringify({ id }) })
		.catch(() => {})

async function destroy(c: Ctx): Promise<Response> {
	const row = await require_(c)
	const ops = opsOf(c.deps, c.env)
	const force = c.url.searchParams.get("force") === "true"
	if (row.status === "destroyed") return json(toDeploymentView(row))
	if (row.status === "creating") throw new HttpError(409, "deployment is still being created")
	if (row.active_instances > 0 && !force) {
		throw new HttpError(
			409,
			`deployment has ${row.active_instances} active instances; pass force=true`,
			{
				activeInstances: row.active_instances,
			},
		)
	}
	const errors = await destroyResources(ops, row)
	if (errors.length > 0) throw new HttpError(502, "could not destroy all Fly resources", { errors })
	await updateDeployment(
		c.env.DB,
		row.id,
		{
			status: "destroyed",
			machine_state: "destroyed",
			artifact_token_hash: null,
			active_instances: 0,
			next_timer_at: null,
		},
		c.deps.now(),
	)
	return json(toDeploymentView((await getDeployment(c.env.DB, row.id)) as DeploymentRow))
}

const deploy = { scope: "deploy" } as const

export const deploymentRoutes: Route[] = [
	{ method: "POST", path: "/deployments", access: deploy, handler: create },
	{ method: "GET", path: "/deployments", access: deploy, handler: list },
	{ method: "GET", path: "/deployments/:id", access: deploy, handler: get },
	{ method: "GET", path: "/deployments/:id/events", access: deploy, handler: events },
	{ method: "POST", path: "/deployments/:id/rollback", access: deploy, handler: rollback },
	{ method: "POST", path: "/deployments/:id/stop", access: deploy, handler: stop },
	{ method: "POST", path: "/deployments/:id/start", access: deploy, handler: start },
	{ method: "DELETE", path: "/deployments/:id", access: deploy, handler: destroy },
]
