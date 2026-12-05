#!/usr/bin/env node
// Local stand-in for Fly: Machines REST v1 + GraphQL allocateIpAddress (what apps/cloud/src/fly/client.ts
// calls) and a Flycast relay at /_flycast/<app>/*. A "machine" is a real `bpmnkit-runner` process with the
// machine config's env, so the runner downloads the artifact from the Worker and execs it. Never talks to
// the real Fly. Env: FAKE_FLY_PORT, FAKE_FLY_DIR, RUNNER_BIN.  Debug state: GET /_fake/state.
import { spawn } from "node:child_process"
import { createWriteStream, mkdirSync } from "node:fs"
import http from "node:http"
import net from "node:net"
import { join } from "node:path"

const PORT = Number(process.env.FAKE_FLY_PORT ?? 0)
const DIR = process.env.FAKE_FLY_DIR ?? "/tmp/fake-fly"
const RUNNER = process.env.RUNNER_BIN ?? "bpmnkit-runner"
mkdirSync(DIR, { recursive: true })

/** @type {Map<string,{port:number,volumes:Map<string,any>,machines:Map<string,any>}>} */
const apps = new Map()
let seq = 0
const id = (p) => `${p}${(++seq).toString(36).padStart(4, "0")}`

const freePort = () =>
	new Promise((res) => {
		const s = net.createServer().listen(0, "127.0.0.1", () => {
			const { port } = s.address()
			s.close(() => res(port))
		})
	})
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const log = (...a) => console.log("[fake-fly]", ...a)

function send(res, status, body) {
	const text = body === undefined ? "" : typeof body === "string" ? body : JSON.stringify(body)
	res.writeHead(status, {
		"content-type": typeof body === "string" ? "text/plain" : "application/json",
	})
	res.end(text)
}
const readBody = (req) =>
	new Promise((res) => {
		const c = []
		req.on("data", (d) => c.push(d)).on("end", () => res(Buffer.concat(c).toString()))
	})

const view = (a, m) => ({
	id: m.id,
	name: m.name,
	state: m.state,
	region: m.region,
	config: m.config,
	instance_id: m.instance,
})

function startProc(a, m) {
	if (m.proc) return
	const vol = m.config.mounts?.[0]?.volume
	const stateDir = join(DIR, vol ?? `${m.id}-state`)
	mkdirSync(stateDir, { recursive: true })
	const env = {
		PATH: process.env.PATH,
		...m.config.env,
		// One loopback port per app; the config says 8080, which is shared by every local "machine".
		PORT: String(a.port),
		BPMNKIT_STATE_DIR: stateDir,
	}
	const out = createWriteStream(join(DIR, `${m.app}.log`), { flags: "a" })
	const p = spawn(RUNNER, [], { env, stdio: ["ignore", "pipe", "pipe"] })
	p.stdout.pipe(out, { end: false })
	p.stderr.pipe(out, { end: false })
	m.proc = p
	m.state = "started"
	m.instance = id("inst")
	p.on("exit", (code, sig) => {
		out.write(`-- exited code=${code} sig=${sig}\n`)
		out.end()
		if (m.proc === p) {
			m.proc = null
			if (m.state !== "destroyed") m.state = "stopped"
		}
	})
	log(`start ${m.app}/${m.id} on :${a.port}`)
}

async function stopProc(m) {
	const p = m.proc
	if (!p) {
		if (m.state !== "destroyed") m.state = "stopped"
		return
	}
	m.state = "stopping"
	const done = new Promise((r) => p.once("exit", r))
	p.kill("SIGTERM")
	await Promise.race([done, sleep(5000).then(() => p.kill("SIGKILL"))])
	await done
	m.proc = null
	if (m.state !== "destroyed") m.state = "stopped"
	log(`stop ${m.app}/${m.id}`)
}

const waitState = async (m, want, timeoutSec) => {
	const end = Date.now() + timeoutSec * 1000
	while (Date.now() < end) {
		if (m.state === want) return true
		await sleep(50)
	}
	return false
}

const portOpen = (port) =>
	new Promise((res) => {
		const s = net.connect(port, "127.0.0.1")
		s.once("connect", () => {
			s.destroy()
			res(true)
		})
		s.once("error", () => res(false))
	})

async function handleRest(req, res, path, url) {
	const body = req.method === "GET" || req.method === "DELETE" ? "" : await readBody(req)
	const json = body ? JSON.parse(body) : {}
	if (/^\/v1\/apps$/.test(path) && req.method === "POST") {
		if (apps.has(json.app_name)) return send(res, 422, "Name has already been taken")
		apps.set(json.app_name, { port: await freePort(), volumes: new Map(), machines: new Map() })
		return send(res, 201, {})
	}
	const one = /^\/v1\/apps\/([^/]+)$/.exec(path)
	if (one && req.method === "DELETE") {
		const a = apps.get(one[1])
		if (!a) return send(res, 404, "not found")
		for (const mc of a.machines.values()) {
			mc.state = "destroyed"
			await stopProc(mc)
			mc.state = "destroyed"
		}
		apps.delete(one[1])
		return send(res, 200, {})
	}
	const m = /^\/v1\/apps\/([^/]+)\/(volumes|machines)(?:\/([^/]+))?(?:\/(start|stop|wait))?$/.exec(
		path,
	)
	if (!m) return send(res, 404, `no route ${req.method} ${path}`)
	const [, app, kind, rid, action] = m
	const a = apps.get(app)
	if (!a) return send(res, 404, "app not found")
	if (kind === "volumes") {
		if (!rid && req.method === "POST") {
			const v = { id: id("vol_"), name: json.name, region: json.region, size_gb: json.size_gb }
			a.volumes.set(v.id, v)
			return send(res, 200, v)
		}
		if (rid && req.method === "DELETE") {
			return a.volumes.delete(rid) ? send(res, 200, {}) : send(res, 404, "not found")
		}
		return send(res, 405, "bad volume request")
	}
	if (!rid && req.method === "POST") {
		const mc = {
			id: id("m"),
			name: json.name ?? id("name"),
			app,
			region: json.region ?? "fra",
			config: json.config,
			state: "created",
			proc: null,
		}
		a.machines.set(mc.id, mc)
		startProc(a, mc)
		return send(res, 200, view(a, mc))
	}
	const mc = a.machines.get(rid)
	if (!mc) return send(res, 404, "machine not found")
	if (!action && req.method === "GET") return send(res, 200, view(a, mc))
	if (!action && req.method === "POST") {
		// Fly restarts a running machine when its config changes.
		const wasRunning = !!mc.proc
		mc.config = json.config
		if (wasRunning) {
			await stopProc(mc)
			startProc(a, mc)
		}
		return send(res, 200, view(a, mc))
	}
	if (!action && req.method === "DELETE") {
		mc.state = "destroyed"
		await stopProc(mc)
		mc.state = "destroyed"
		a.machines.delete(rid)
		return send(res, 200, { ok: true })
	}
	if (action === "start" && req.method === "POST") {
		startProc(a, mc)
		return send(res, 200, {})
	}
	if (action === "stop" && req.method === "POST") {
		await stopProc(mc)
		return send(res, 200, {})
	}
	if (action === "wait" && req.method === "GET") {
		const want = url.searchParams.get("state") ?? "started"
		const ok = await waitState(mc, want, Number(url.searchParams.get("timeout") ?? 60))
		return ok ? send(res, 200, { ok: true }) : send(res, 408, "timeout")
	}
	return send(res, 405, "bad machine request")
}

/** `/_flycast/<app>/rest`: relay to the app's local port, starting a stopped machine first (Fly autostart). */
async function relay(req, res, app, rest) {
	const a = apps.get(app)
	if (!a) return send(res, 502, `no such app ${app}`)
	const mc = [...a.machines.values()][0]
	if (!mc) return send(res, 502, `no machine in ${app}`)
	if (mc.state === "stopped") startProc(a, mc)
	for (let i = 0; i < 150 && !(await portOpen(a.port)); i++) await sleep(100)
	const up = http.request(
		{
			host: "127.0.0.1",
			port: a.port,
			method: req.method,
			path: rest,
			headers: { ...req.headers, host: `127.0.0.1:${a.port}` },
		},
		(r) => {
			res.writeHead(r.statusCode ?? 502, r.headers)
			r.pipe(res)
		},
	)
	up.on("error", (e) => (res.headersSent ? res.destroy() : send(res, 502, `relay: ${e.message}`)))
	res.on("close", () => up.destroy())
	req.pipe(up)
}

const server = http.createServer(async (req, res) => {
	const url = new URL(req.url ?? "/", "http://x")
	try {
		const fl = /^\/_flycast\/([^/]+)(\/.*)?$/.exec(url.pathname)
		if (fl) return await relay(req, res, fl[1], `${fl[2] ?? "/"}${url.search}`)
		if (url.pathname === "/graphql" && req.method === "POST") {
			const q = JSON.parse(await readBody(req))
			const app = q.variables?.input?.appId
			if (!apps.has(app)) return send(res, 200, { errors: [{ message: `app ${app} not found` }] })
			return send(res, 200, { data: { allocateIpAddress: { ipAddress: { address: "fdaa::1" } } } })
		}
		if (url.pathname === "/_fake/state") {
			return send(
				res,
				200,
				[...apps].map(([name, a]) => ({
					app: name,
					port: a.port,
					machines: [...a.machines.values()].map((m) => ({
						id: m.id,
						state: m.state,
						env: m.config.env,
					})),
				})),
			)
		}
		await handleRest(req, res, url.pathname, url)
	} catch (e) {
		console.error("[fake-fly] error", e)
		if (!res.headersSent) send(res, 500, String(e?.message ?? e))
	}
})
server.listen(PORT, "127.0.0.1", () => console.log(`[fake-fly] listening ${server.address().port}`))
const bye = async () => {
	for (const a of apps.values()) for (const m of a.machines.values()) m.proc?.kill("SIGKILL")
	process.exit(0)
}
process.on("SIGTERM", bye)
process.on("SIGINT", bye)
