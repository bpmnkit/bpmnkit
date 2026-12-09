/**
 * One Waker per deployment. It runs the deploy state machine from an alarm (so it outlives the
 * request that asked for it), then keeps the deployment's `activeInstances` / `nextTimerAt` fresh:
 * the alarm fires at the next timer (the meta request wakes an auto-stopped machine just in time),
 * polls while instances are active, and stops the machine of a drained deployment.
 */
import { getDeployment, updateDeployment } from "../db/deployments.js"
import {
	type Ops,
	backendFetch,
	backendTarget,
	deployNew,
	deploySwap,
	opsOf,
	pokeWakers,
} from "../deploy/ops.js"
import { type Deps, defaultDeps } from "../deps.js"
import type { Env } from "../env.js"

export const POLL_MS = 60_000
/** Never schedule closer than this; an overdue timer must not spin the alarm. */
export const MIN_DELAY_MS = 1_000
/** At most one refresh per this interval, however many pokes arrive. */
export const POKE_MIN_MS = 5_000
export const BACKOFF_BASE_MS = 5_000
export const BACKOFF_MAX_MS = 300_000
/** A draining backend may still receive starts until the gateway applies the new list. */
export const DRAIN_GRACE_MS = 30_000

type Job = { kind: "new"; id: string } | { kind: "swap"; id: string; buildId: string }

interface Meta {
	activeInstances: number
	nextTimerAt: number | null
}

const message = (err: unknown) => (err instanceof Error ? err.message : String(err))

function parseMeta(value: unknown): Meta {
	const m = value as { activeInstances?: unknown; nextTimerAt?: unknown } | null
	if (
		typeof m?.activeInstances !== "number" ||
		(m.nextTimerAt !== null && typeof m.nextTimerAt !== "number")
	) {
		throw new Error("unexpected /_bpmnkit/meta body")
	}
	return { activeInstances: m.activeInstances, nextTimerAt: m.nextTimerAt }
}

export class Waker implements DurableObject {
	constructor(
		private readonly state: DurableObjectState,
		private readonly env: Env,
		private readonly deps: Deps = defaultDeps(null),
	) {}

	async fetch(request: Request): Promise<Response> {
		const path = new URL(request.url).pathname
		if (request.method !== "POST") return new Response("not found", { status: 404 })
		if (path === "/deploy") {
			const job = (await request.json()) as Job
			await this.state.storage.put("deploymentId", job.id)
			await this.state.storage.put("job", job)
			await this.state.storage.setAlarm(this.deps.now())
			return Response.json({ id: job.id, status: "creating" }, { status: 202 })
		}
		if (path === "/poke") {
			const { id } = (await request.json()) as { id: string }
			await this.state.storage.put("deploymentId", id)
			const last = (await this.state.storage.get<number>("lastRefresh")) ?? 0
			const at = Math.max(this.deps.now(), last + POKE_MIN_MS)
			const pending = await this.state.storage.getAlarm()
			if (pending === null || pending > at) await this.state.storage.setAlarm(at)
			return new Response(null, { status: 204 })
		}
		return new Response("not found", { status: 404 })
	}

	async alarm(): Promise<void> {
		const id = await this.state.storage.get<string>("deploymentId")
		if (id === undefined) return
		const job = await this.state.storage.get<Job>("job")
		if (job !== undefined) {
			await this.state.storage.delete("job")
			await this.runJob(job)
		}
		await this.refresh(id)
	}

	private async runJob(job: Job): Promise<void> {
		try {
			const ops = opsOf(this.deps, this.env)
			if (job.kind === "swap") return await deploySwap(ops, job.id, job.buildId)
			await deployNew(ops, job.id)
			// The replaced deployment is draining now; its Waker reaps it once it is idle.
			const row = await getDeployment(this.env.DB, job.id)
			if (row?.status === "active" && row.previous_id !== null) {
				await pokeWakers(this.env, [row.previous_id])
			}
		} catch (err) {
			console.error("deploy job crashed", err)
			await updateDeployment(
				this.env.DB,
				job.id,
				{ status: "failed", error: message(err) },
				this.deps.now(),
			).catch(() => {})
		}
	}

	/** Reads meta, stores it, reaps a drained deployment, and schedules the next alarm. */
	private async refresh(id: string): Promise<void> {
		const { storage } = this.state
		const row = await getDeployment(this.env.DB, id)
		if (
			row === null ||
			(row.status !== "active" && row.status !== "draining") ||
			row.url === null
		) {
			return
		}
		const now = this.deps.now()
		let meta: Meta
		try {
			if (row.fly_app === null) throw new Error("deployment has no Fly app")
			const target = await backendTarget(this.env.DB, row.env, row.fly_app)
			const res = await backendFetch(this.env, target, "/_bpmnkit/meta")
			if (!res.ok) throw new Error(`meta returned HTTP ${res.status}`)
			meta = parseMeta(await res.json())
		} catch (err) {
			return this.backoff(err)
		}
		await storage.put("failures", 0)
		await storage.put("lastRefresh", now)
		await updateDeployment(
			this.env.DB,
			id,
			{ active_instances: meta.activeInstances, next_timer_at: meta.nextTimerAt },
			now,
		)

		const draining = row.status === "draining"
		const candidates: number[] = []
		if (draining) {
			const since = (await storage.get<number>("drainingSince")) ?? now
			await storage.put("drainingSince", since)
			if (meta.activeInstances === 0) {
				if (now - since >= DRAIN_GRACE_MS) return this.reap(opsOf(this.deps, this.env), id)
				candidates.push(since + DRAIN_GRACE_MS)
			}
		} else {
			await storage.delete("drainingSince")
		}
		const timer = meta.nextTimerAt === null ? null : Math.max(meta.nextTimerAt, now + MIN_DELAY_MS)
		const poll = meta.activeInstances > 0 ? now + POLL_MS : null
		if (draining) candidates.push(...[timer, poll].filter((t): t is number => t !== null))
		else if ((timer ?? poll) !== null) candidates.push((timer ?? poll) as number)
		if (candidates.length === 0) await storage.deleteAlarm()
		else await storage.setAlarm(Math.min(...candidates))
	}

	/** Stops (does not destroy) the machine: rollback can still bring it back with its state volume. */
	private async reap(ops: Ops, id: string): Promise<void> {
		try {
			const row = await getDeployment(this.env.DB, id)
			if (row?.status !== "draining" || row.fly_app === null || row.fly_machine_id === null) return
			await ops.fly.stopMachine(row.fly_app, row.fly_machine_id)
			await ops.fly.waitMachine(row.fly_app, row.fly_machine_id, "stopped", { timeoutSec: 60 })
			await updateDeployment(
				this.env.DB,
				id,
				{ status: "stopped", machine_state: "stopped" },
				this.deps.now(),
			)
			await this.state.storage.deleteAlarm()
		} catch (err) {
			await this.backoff(err)
		}
	}

	private async backoff(err: unknown): Promise<void> {
		const failures = ((await this.state.storage.get<number>("failures")) ?? 0) + 1
		await this.state.storage.put("failures", failures)
		console.error(`waker: attempt ${failures} failed: ${message(err)}`)
		const delay = Math.min(BACKOFF_MAX_MS, BACKOFF_BASE_MS * 2 ** (failures - 1))
		await this.state.storage.setAlarm(this.deps.now() + delay)
	}
}
