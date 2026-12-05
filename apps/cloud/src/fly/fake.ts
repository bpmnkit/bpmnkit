import {
	type CreateMachineInput,
	type CreateVolumeInput,
	type FlyApi,
	FlyApiError,
	type FlyMachine,
	type FlyMachineConfig,
	type FlyMachineState,
	type FlyVolume,
	type FlyWaitState,
} from "./types.js"

export interface FakeCall {
	method: keyof FlyApi
	args: unknown[]
}

/** In-memory Fly for tests and local dev; ids are deterministic (m1, vol1, fdaa::1). */
export class FakeFly implements FlyApi {
	readonly apps = new Set<string>()
	readonly volumes = new Map<string, FlyVolume & { app: string }>()
	readonly machines = new Map<string, FlyMachine & { app: string }>()
	readonly ips = new Map<string, string[]>()
	readonly calls: FakeCall[] = []
	/** Mutate the new machine (e.g. set state "created") so it never becomes started. */
	onCreateMachine?: (machine: FlyMachine) => void

	#failures: { method: keyof FlyApi; error: Error }[] = []
	#machineSeq = 0
	#volumeSeq = 0
	#ipSeq = 0

	failNext(method: keyof FlyApi, error?: Error): void {
		this.#failures.push({
			method,
			error: error ?? new FlyApiError(500, "POST", `/fake/${method}`, "injected failure"),
		})
	}

	setMachineState(id: string, state: FlyMachineState): void {
		this.#machine(id).state = state
	}

	callsTo(method: keyof FlyApi): FakeCall[] {
		return this.calls.filter((c) => c.method === method)
	}

	#enter(method: keyof FlyApi, args: unknown[]): void {
		this.calls.push({ method, args })
		const i = this.#failures.findIndex((f) => f.method === method)
		if (i >= 0) {
			const [f] = this.#failures.splice(i, 1)
			if (f) throw f.error
		}
	}

	#machine(id: string): FlyMachine & { app: string } {
		const mc = this.machines.get(id)
		if (!mc) throw new FlyApiError(404, "GET", `/machines/${id}`, "machine not found")
		return mc
	}

	async createApp(name: string): Promise<void> {
		this.#enter("createApp", [name])
		this.apps.add(name)
	}

	async deleteApp(name: string): Promise<void> {
		this.#enter("deleteApp", [name])
		this.apps.delete(name)
		this.ips.delete(name)
		for (const [id, v] of this.volumes) if (v.app === name) this.volumes.delete(id)
		for (const [id, mc] of this.machines) if (mc.app === name) this.machines.delete(id)
	}

	async allocateFlycastIp(app: string): Promise<string> {
		this.#enter("allocateFlycastIp", [app])
		const ip = `fdaa::${++this.#ipSeq}`
		this.ips.set(app, [...(this.ips.get(app) ?? []), ip])
		return ip
	}

	async createVolume(app: string, input: CreateVolumeInput): Promise<FlyVolume> {
		this.#enter("createVolume", [app, input])
		const vol: FlyVolume = {
			id: `vol${++this.#volumeSeq}`,
			name: input.name,
			region: input.region,
			size_gb: input.sizeGb,
		}
		this.volumes.set(vol.id, { ...vol, app })
		return vol
	}

	async deleteVolume(app: string, id: string): Promise<void> {
		this.#enter("deleteVolume", [app, id])
		if (!this.volumes.delete(id)) {
			throw new FlyApiError(404, "DELETE", `/volumes/${id}`, "volume not found")
		}
	}

	async createMachine(app: string, input: CreateMachineInput): Promise<FlyMachine> {
		this.#enter("createMachine", [app, input])
		const id = `m${++this.#machineSeq}`
		const machine: FlyMachine = {
			id,
			name: input.name ?? `machine-${id}`,
			state: "started",
			region: input.region,
			config: input.config,
			instance_id: `inst${this.#machineSeq}`,
		}
		this.onCreateMachine?.(machine)
		this.machines.set(id, { ...machine, app })
		return { ...machine }
	}

	async getMachine(app: string, id: string): Promise<FlyMachine> {
		this.#enter("getMachine", [app, id])
		return { ...this.#machine(id) }
	}

	async updateMachine(app: string, id: string, config: FlyMachineConfig): Promise<FlyMachine> {
		this.#enter("updateMachine", [app, id, config])
		const mc = this.#machine(id)
		mc.config = config
		return { ...mc }
	}

	async startMachine(app: string, id: string): Promise<void> {
		this.#enter("startMachine", [app, id])
		this.#machine(id).state = "started"
	}

	async stopMachine(app: string, id: string): Promise<void> {
		this.#enter("stopMachine", [app, id])
		this.#machine(id).state = "stopped"
	}

	async destroyMachine(app: string, id: string, opts?: { force?: boolean }): Promise<void> {
		this.#enter("destroyMachine", [app, id, opts])
		const mc = this.#machine(id)
		mc.state = "destroyed"
	}

	async waitMachine(
		app: string,
		id: string,
		state: FlyWaitState,
		opts?: { timeoutSec?: number },
	): Promise<void> {
		this.#enter("waitMachine", [app, id, state, opts])
		const mc = this.machines.get(id)
		if (mc?.state === state || (!mc && state === "destroyed")) return
		throw new FlyApiError(408, "GET", `/machines/${id}/wait`, `timeout waiting for ${state}`)
	}
}
