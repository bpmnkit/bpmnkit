/** In-memory Durable Object runtime: storage, alarms and a namespace that keeps one instance per name. */

export class FakeDurableObjectState {
	readonly data = new Map<string, unknown>()
	alarmAt: number | null = null

	readonly storage = {
		get: async <T>(key: string): Promise<T | undefined> => this.data.get(key) as T | undefined,
		put: async (key: string, value: unknown) => {
			this.data.set(key, structuredClone(value))
		},
		delete: async (key: string) => this.data.delete(key),
		list: async <T>(opts: { prefix?: string } = {}): Promise<Map<string, T>> => {
			const keys = [...this.data.keys()].filter((k) => k.startsWith(opts.prefix ?? "")).sort()
			return new Map(keys.map((k) => [k, this.data.get(k) as T]))
		},
		setAlarm: async (at: number | Date) => {
			this.alarmAt = at instanceof Date ? at.getTime() : at
		},
		getAlarm: async () => this.alarmAt,
		deleteAlarm: async () => {
			this.alarmAt = null
		},
	}

	async blockConcurrencyWhile<T>(fn: () => Promise<T>): Promise<T> {
		return fn()
	}

	waitUntil(_promise: Promise<unknown>): void {}
}

type Instance = { fetch(r: Request): Promise<Response>; alarm?(): Promise<void> }

export class FakeNamespace {
	private readonly instances = new Map<string, { state: FakeDurableObjectState; obj: Instance }>()

	constructor(private readonly factory: (state: FakeDurableObjectState) => Instance) {}

	private instance(name: string) {
		let entry = this.instances.get(name)
		if (entry === undefined) {
			const state = new FakeDurableObjectState()
			entry = { state, obj: this.factory(state) }
			this.instances.set(name, entry)
		}
		return entry
	}

	idFromName(name: string): DurableObjectId {
		return { name, toString: () => name } as unknown as DurableObjectId
	}

	get(id: DurableObjectId): DurableObjectStub {
		const name = id.toString()
		return {
			fetch: (input: RequestInfo | URL, init?: RequestInit) =>
				this.instance(name).obj.fetch(new Request(input, init)),
		} as unknown as DurableObjectStub
	}

	/** Runs every pending alarm (which may schedule more) until none is left. */
	async runAlarms(): Promise<void> {
		for (;;) {
			const due = [...this.instances.values()].filter((e) => e.state.alarmAt !== null)
			if (due.length === 0) return
			for (const e of due) {
				e.state.alarmAt = null
				await e.obj.alarm?.()
			}
		}
	}

	/** Runs the alarms pending right now once each; alarms they set stay pending. Returns how many ran. */
	async runAlarmsOnce(): Promise<number> {
		const due = [...this.instances.values()].filter((e) => e.state.alarmAt !== null)
		for (const e of due) {
			e.state.alarmAt = null
			await e.obj.alarm?.()
		}
		return due.length
	}

	/** The pending alarm (epoch ms) of a named instance, if any. */
	alarmOf(name: string): number | null {
		return this.instances.get(name)?.state.alarmAt ?? null
	}

	/** Drops the instance and its storage, as if the DO had been evicted and its data expired. */
	forget(name: string): void {
		this.instances.delete(name)
	}

	asBinding(): DurableObjectNamespace {
		return this as unknown as DurableObjectNamespace
	}
}

/** A service-binding stand-in whose `fetch` calls `handler`. */
export function stubBuilder(handler: (request: Request) => Response | Promise<Response>): Fetcher {
	return {
		fetch: async (input: RequestInfo | URL, init?: RequestInit) =>
			handler(new Request(input, init)),
	} as unknown as Fetcher
}
