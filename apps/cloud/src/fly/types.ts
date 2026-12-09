export type FlyMachineState =
	| "created"
	| "starting"
	| "started"
	| "stopping"
	| "stopped"
	| "suspended"
	| "replacing"
	| "destroying"
	| "destroyed"

export interface FlyGuest {
	cpu_kind: "shared" | "performance"
	cpus: number
	memory_mb: number
}

export interface FlyMount {
	volume: string
	path: string
}

export interface FlyServicePort {
	port: number
	handlers?: string[]
	force_https?: boolean
}

export interface FlyServiceCheck {
	type?: "tcp" | "http"
	port?: number
	path?: string
	method?: string
	interval?: string
	timeout?: string
	grace_period?: string
}

export interface FlyService {
	protocol: "tcp" | "udp"
	internal_port: number
	ports?: FlyServicePort[]
	autostart?: boolean
	autostop?: boolean | "off" | "stop" | "suspend"
	min_machines_running?: number
	checks?: FlyServiceCheck[]
}

export interface FlyMachineCheck {
	type?: "tcp" | "http"
	port?: number
	path?: string
	method?: string
	interval?: string
	timeout?: string
	grace_period?: string
}

export interface FlyRestart {
	policy: "no" | "always" | "on-failure"
	max_retries?: number
}

/** Subset of Fly's machine config that this service sets. */
export interface FlyMachineConfig {
	image: string
	env?: Record<string, string>
	guest?: FlyGuest
	mounts?: FlyMount[]
	services?: FlyService[]
	checks?: Record<string, FlyMachineCheck>
	metadata?: Record<string, string>
	auto_destroy?: boolean
	restart?: FlyRestart
}

export interface FlyMachineCheckStatus {
	name: string
	status: string
	output?: string
}

export interface FlyMachine {
	id: string
	name: string
	state: FlyMachineState
	region: string
	config: FlyMachineConfig
	instance_id?: string
	checks?: FlyMachineCheckStatus[]
}

export interface FlyVolume {
	id: string
	name: string
	region: string
	size_gb: number
}

export interface CreateVolumeInput {
	name: string
	region: string
	sizeGb: number
}

export interface CreateMachineInput {
	name?: string
	region: string
	config: FlyMachineConfig
}

export type FlyWaitState = "started" | "stopped" | "destroyed"

export interface FlyApi {
	createApp(name: string): Promise<void>
	deleteApp(name: string): Promise<void>
	allocateFlycastIp(app: string): Promise<string>
	createVolume(app: string, input: CreateVolumeInput): Promise<FlyVolume>
	deleteVolume(app: string, id: string): Promise<void>
	createMachine(app: string, input: CreateMachineInput): Promise<FlyMachine>
	getMachine(app: string, id: string): Promise<FlyMachine>
	updateMachine(app: string, id: string, config: FlyMachineConfig): Promise<FlyMachine>
	startMachine(app: string, id: string): Promise<void>
	stopMachine(app: string, id: string): Promise<void>
	destroyMachine(app: string, id: string, opts?: { force?: boolean }): Promise<void>
	waitMachine(
		app: string,
		id: string,
		state: FlyWaitState,
		opts?: { timeoutSec?: number },
	): Promise<void>
}

export class FlyApiError extends Error {
	constructor(
		readonly status: number,
		readonly method: string,
		readonly path: string,
		readonly body: string,
	) {
		super(`Fly ${method} ${path} failed (${status}): ${body}`)
		this.name = "FlyApiError"
	}
}

const GUESTS: Record<string, FlyGuest> = {
	"shared-cpu-1x": { cpu_kind: "shared", cpus: 1, memory_mb: 256 },
	"shared-cpu-2x": { cpu_kind: "shared", cpus: 2, memory_mb: 512 },
	"performance-1x": { cpu_kind: "performance", cpus: 1, memory_mb: 2048 },
	"performance-2x": { cpu_kind: "performance", cpus: 2, memory_mb: 4096 },
	"performance-4x": { cpu_kind: "performance", cpus: 4, memory_mb: 8192 },
}

/** Maps a Fly preset name to an explicit guest, since the API takes numbers, not preset names. */
export function vmGuest(size: string): FlyGuest {
	const g = Object.hasOwn(GUESTS, size) ? GUESTS[size] : undefined
	if (!g) throw new Error(`Unknown Fly VM size: ${size}`)
	return { ...g }
}
