import { create } from "zustand"
import {
	type Build,
	type CloudApi,
	type Deployment,
	type LogLine,
	type MockWorkerHandle,
	cloudProfileName,
	createCloudApi,
	startMockWorker,
} from "../api/cloud.js"

const KEY = "bpmnkit-studio-cloud"

interface Persisted {
	endpoint: string
	token: string
	env: string
}

function load(): Persisted {
	try {
		const raw = localStorage.getItem(KEY)
		if (raw) return { endpoint: "", token: "", env: "default", ...JSON.parse(raw) }
	} catch {
		// storage unavailable
	}
	return { endpoint: "", token: "", env: "default" }
}

interface CloudState extends Persisted {
	builds: Record<string, Build>
	logs: Record<string, LogLine[]>
	deployments: Deployment[]
	/** build id shown in the drawer */
	activeBuildId: string | null
	error: string | null
	mockWorker: boolean
	configure(p: Partial<Persisted>): void
	build(input: { bpmn: string; dmn?: { name: string; xml: string }[] }): Promise<Build | null>
	openBuild(id: string | null): void
	deploy(buildId: string): Promise<void>
	refreshDeployments(): Promise<void>
	act(id: string, action: "rollback" | "stop" | "start" | "destroy"): Promise<void>
	setMockWorker(on: boolean, jobTypes?: string[]): void
}

/** Test seam: swap the API factory / worker starter. */
export const cloudDeps = {
	api: (c: Persisted): CloudApi => createCloudApi(c),
	worker: startMockWorker,
}

export const isCloudConfigured = (s: Pick<CloudState, "endpoint">): boolean => !!s.endpoint
export const selectCloudProfile = (s: Pick<CloudState, "env">): string => cloudProfileName(s.env)

let worker: MockWorkerHandle | undefined

export const useCloudStore = create<CloudState>()((set, get) => {
	const api = () => {
		const { endpoint, token, env } = get()
		return cloudDeps.api({ endpoint, token, env })
	}
	const fail = (e: unknown) => {
		set({ error: e instanceof Error ? e.message : String(e) })
	}
	const patchBuild = (id: string, p: Partial<Build>) =>
		set((s) => ({
			builds: { ...s.builds, [id]: { ...(s.builds[id] ?? { id, status: "queued" }), ...p } },
		}))

	async function follow(id: string): Promise<void> {
		let last: string | undefined
		// Reconnect with Last-Event-ID until a terminal status; bounded so a dead server cannot spin.
		for (let attempt = 0; attempt < 5; attempt++) {
			try {
				for await (const ev of api().streamBuild(id, last)) {
					if ("id" in ev && ev.id) last = ev.id
					if (ev.type === "log") {
						set((s) => ({ logs: { ...s.logs, [id]: [...(s.logs[id] ?? []), ev.log] } }))
					} else patchBuild(id, { status: ev.status })
				}
			} catch (e) {
				if (attempt === 4) return fail(e)
				continue
			}
			break
		}
		try {
			patchBuild(id, await api().getBuild(id))
		} catch (e) {
			fail(e)
		}
	}

	return {
		...load(),
		builds: {},
		logs: {},
		deployments: [],
		activeBuildId: null,
		error: null,
		mockWorker: false,

		configure(p) {
			set(p)
			const { endpoint, token, env } = get()
			try {
				localStorage.setItem(KEY, JSON.stringify({ endpoint, token, env }))
			} catch {
				// storage unavailable
			}
		},

		async build(input) {
			set({ error: null })
			try {
				const b = await api().createBuild({ ...input, profile: "cloud" })
				set((s) => ({
					builds: { ...s.builds, [b.id]: b },
					logs: { ...s.logs, [b.id]: [] },
					activeBuildId: b.id,
				}))
				if (b.status === "queued" || b.status === "running") void follow(b.id)
				return b
			} catch (e) {
				fail(e)
				return null
			}
		},

		openBuild: (id) => set({ activeBuildId: id }),

		async deploy(buildId) {
			set({ error: null })
			try {
				await api().deploy(buildId)
				await get().refreshDeployments()
			} catch (e) {
				fail(e)
			}
		},

		async refreshDeployments() {
			try {
				set({ deployments: await api().listDeployments() })
			} catch (e) {
				fail(e)
			}
		},

		async act(id, action) {
			set({ error: null })
			try {
				const a = api()
				if (action === "destroy") await a.destroy(id)
				else await a[action](id)
				await get().refreshDeployments()
			} catch (e) {
				fail(e)
			}
		},

		setMockWorker(on, jobTypes = []) {
			worker?.stop()
			worker = undefined
			if (on && jobTypes.length) {
				const { endpoint, token, env } = get()
				worker = cloudDeps.worker({ endpoint, token, env }, jobTypes)
			}
			set({ mockWorker: on && jobTypes.length > 0 })
		},
	}
})
