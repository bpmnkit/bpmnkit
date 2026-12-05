export interface EnvRow {
	name: string
	gateway_app: string | null
	gateway_url: string | null
	region: string
	vm_size: string
	backends_version: number
}

export interface EnvView {
	name: string
	region: string
	vmSize: string
	gatewayApp: string | null
	gatewayUrl: string | null
	backendsVersion: number
}

export function toEnvView(r: EnvRow): EnvView {
	return {
		name: r.name,
		region: r.region,
		vmSize: r.vm_size,
		gatewayApp: r.gateway_app,
		gatewayUrl: r.gateway_url,
		backendsVersion: r.backends_version,
	}
}

export function getEnvRow(db: D1Database, name: string): Promise<EnvRow | null> {
	return db.prepare("SELECT * FROM envs WHERE name = ?").bind(name).first<EnvRow>()
}

export async function listEnvRows(db: D1Database): Promise<EnvRow[]> {
	return (await db.prepare("SELECT * FROM envs ORDER BY name").all<EnvRow>()).results
}

export async function insertEnv(db: D1Database, r: EnvRow, now: number): Promise<void> {
	await db
		.prepare(
			"INSERT INTO envs (name, gateway_app, gateway_url, region, vm_size, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
		)
		.bind(r.name, r.gateway_app, r.gateway_url, r.region, r.vm_size, now, now)
		.run()
}

export async function updateEnv(db: D1Database, r: EnvRow, now: number): Promise<void> {
	await db
		.prepare(
			"UPDATE envs SET gateway_app = ?, gateway_url = ?, region = ?, vm_size = ?, updated_at = ? WHERE name = ?",
		)
		.bind(r.gateway_app, r.gateway_url, r.region, r.vm_size, now, r.name)
		.run()
}
