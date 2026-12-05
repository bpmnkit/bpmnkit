// Job worker for both showcase apps. It is a stock C8 REST worker: the compiled apps serve
// /v2/jobs/activation, so nothing here knows they are not Camunda.
// WORKER_CLIENT lets run.sh point at the in-repo build instead of the npm package.
const { createWorkerClient } = await import(process.env.WORKER_CLIENT ?? "@bpmnkit/worker-client")

const address = process.env.ZEEBE_ADDRESS ?? "http://localhost:8080"
const client = createWorkerClient({ address, workerName: "showcase-worker" })
const ac = new AbortController()
for (const sig of ["SIGINT", "SIGTERM"]) process.on(sig, () => ac.abort())

/** Job type -> output variables. */
const handlers = {
	"charge-payment": (v) => ({ charged: true, chargeId: `ch-${v.orderId ?? "x"}` }),
	"send-receipt": () => ({ receiptSent: true }),
}

async function work(type, handler) {
	// A type may be unknown to the gateway until its backend is up (404): retry, do not crash.
	while (!ac.signal.aborted) {
		try {
			for await (const job of client.poll(type, { requestTimeout: 3000, signal: ac.signal })) {
				console.log(`[worker] ${type} job ${job.key} (instance ${job.processInstanceKey})`)
				await job.complete(handler(job.variables))
			}
		} catch (e) {
			console.log(`[worker] ${type}: ${e.message.slice(0, 120)}; retrying`)
			await new Promise((r) => setTimeout(r, 2000))
		}
	}
}

console.log(`[worker] polling ${address}`)
await Promise.all(Object.entries(handlers).map(([t, h]) => work(t, h)))
