// Compose `check` service: acts as a C8 REST client through the gateway and exits 0 only when
// both processes complete. Plain fetch on purpose: this is what any C8 client sends.
const base = process.env.GATEWAY ?? "http://localhost:8080"
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

async function call(method, path, body) {
	const res = await fetch(base + path, {
		method,
		headers: { "content-type": "application/json" },
		body: body === undefined ? undefined : JSON.stringify(body),
	})
	const text = await res.text()
	if (!res.ok) throw new Error(`${method} ${path} -> ${res.status} ${text}`)
	return text ? JSON.parse(text) : {}
}

/** Retries until `fn` returns a value; the gateway learns its backends on a 10 s refresh. */
async function until(what, fn, tries = 150) {
	let last
	for (let i = 0; i < tries; i++) {
		try {
			const v = await fn()
			if (v) return v
		} catch (e) {
			last = e
		}
		await sleep(400)
	}
	throw new Error(`timed out: ${what}${last ? ` (${last.message})` : ""}`)
}

async function state(key) {
	return (await call("GET", `/v2/process-instances/${key}`)).state
}

await until("gateway health", () => fetch(`${base}/actuator/health`).then((r) => r.ok))

// payment: one service task, completed by the worker.
const pay = await until("create payment", () =>
	call("POST", "/v2/process-instances", { processDefinitionId: "payment" }),
)
await until("payment COMPLETED", async () => (await state(pay.processInstanceKey)) === "COMPLETED")
console.log(`payment ${pay.processInstanceKey} COMPLETED`)

// order: job -> message -> user task. Unique id: state volumes outlive runs, and an older
// instance waiting on the same correlation key would take the message.
const orderId = `o-${Date.now()}`
const order = await until("create order", () =>
	call("POST", "/v2/process-instances", {
		processDefinitionId: "order",
		variables: { orderId },
	}),
)
const key = order.processInstanceKey
await call("POST", "/v2/messages/publication", {
	name: "payment-confirmed",
	correlationKey: orderId,
	timeToLive: 60000,
})
const task = await until("user task", async () => {
	const { items = [] } = await call("POST", "/v2/user-tasks/search", {})
	return items.find((t) => String(t.processInstanceKey) === String(key))
})
await call("POST", `/v2/user-tasks/${task.userTaskKey}/completion`, {
	variables: { approved: true },
})
await until("order COMPLETED", async () => (await state(key)) === "COMPLETED")
console.log(`order ${key} COMPLETED`)
