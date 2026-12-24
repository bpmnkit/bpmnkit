import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs"
import { homedir, platform } from "node:os"
import { join } from "node:path"
import type { CamundaClientInput } from "@bpmnkit/api"
import { listModelerProfiles } from "./modeler.js"

// ─── Types ────────────────────────────────────────────────────────────────────

export type ApiType = "c8" | "admin"

export interface Profile {
	name: string
	apiType: ApiType
	config: CamundaClientInput
	createdAt: string | null
	source?: "modeler"
	description?: string
	tags?: string[]
}

export interface AuditEntry {
	timestamp: string
	group: string
	command: string
	positional: string[]
	flags: Record<string, string | boolean | number>
	status: "ok" | "error"
	error?: string
}

export interface Settings {
	auditLogSize: number
}

const DEFAULT_AUDIT_LOG_SIZE = 15

interface ProfileMeta {
	createdAt: string
	apiType?: ApiType
	description?: string
	tags?: string[]
}

interface ConfigStore {
	profiles: Record<string, CamundaClientInput>
	active: string | null
	meta: Record<string, ProfileMeta>
	settings?: Partial<Settings>
	auditLog?: Record<string, AuditEntry[]>
}

// ─── Config directory ─────────────────────────────────────────────────────────

function configDirFor(app: string): string {
	const p = platform()
	if (p === "win32") return join(process.env.APPDATA ?? homedir(), app)
	if (p === "darwin") return join(homedir(), "Library", "Application Support", app)
	return join(process.env.XDG_CONFIG_HOME ?? join(homedir(), ".config"), app)
}

/**
 * The store lives in `bpmnkit`. A store that only exists under the old `casen` name is copied (never
 * moved, so the legacy CLI keeps working) and gets `migrated_from`. Same rule as the Rust
 * `bpmnkit-profiles` crate, so both CLIs and apps/vscode see one store. If the copy fails (for
 * example a read-only home) the old directory is used rather than hiding existing profiles.
 */
function configDir(): string {
	const next = configDirFor("bpmnkit")
	const old = configDirFor("casen")
	if (existsSync(join(next, "config.json")) || !existsSync(join(old, "config.json"))) return next
	try {
		mkdirSync(next, { recursive: true, mode: 0o700 })
		cpSync(old, next, { recursive: true })
		const file = join(next, "config.json")
		chmodSync(file, 0o600)
		const copied: unknown = JSON.parse(readFileSync(file, "utf8"))
		if (isRecord(copied)) {
			writeFileSync(file, JSON.stringify({ ...copied, migrated_from: old }, null, 2), {
				encoding: "utf8",
				mode: 0o600,
			})
		}
		return next
	} catch {
		return old
	}
}

function configFilePath(): string {
	return join(configDir(), "config.json")
}

// ─── Read / write ─────────────────────────────────────────────────────────────

function isRecord(value: unknown): value is Record<string, unknown> {
	return typeof value === "object" && value !== null && !Array.isArray(value)
}

/**
 * The entry under `name`. Own keys only: a profile may be called `constructor` or
 * `__proto__`, which a plain lookup resolves to members of `Object.prototype`.
 * Writes use `{ ...record, [name]: value }` for the same reason.
 */
function entry<T>(record: Record<string, T>, name: string): T | undefined {
	return Object.hasOwn(record, name) ? record[name] : undefined
}

/**
 * Reads the store. A missing file is an empty store; a file that cannot be read
 * as one throws, because treating it as empty would let the next save overwrite
 * every profile in it.
 */
function readStore(): ConfigStore {
	const path = configFilePath()
	let raw: string
	try {
		raw = readFileSync(path, "utf8")
	} catch (err) {
		if ((err as NodeJS.ErrnoException).code === "ENOENT") {
			return { profiles: {}, active: null, meta: {} }
		}
		throw err
	}
	let parsed: unknown
	try {
		parsed = JSON.parse(raw)
	} catch {
		// The parser's own message quotes the file, which holds client secrets.
		throw new Error(
			`The casen profile store ${path} is not valid JSON. Fix the file or move it aside; it was not changed.`,
		)
	}
	if (!isRecord(parsed)) {
		throw new Error(
			`The casen profile store ${path} does not contain a JSON object. Fix the file or move it aside; it was not changed.`,
		)
	}
	const store = parsed as Partial<ConfigStore>
	return {
		...store,
		profiles: isRecord(store.profiles) ? (store.profiles as ConfigStore["profiles"]) : {},
		active: typeof store.active === "string" ? store.active : null,
		meta: isRecord(store.meta) ? (store.meta as ConfigStore["meta"]) : {},
	}
}

function writeStore(store: ConfigStore): void {
	const dir = configDir()
	mkdirSync(dir, { recursive: true, mode: 0o700 })
	// The store holds client secrets and passwords: owner-only. `mode` applies
	// only when the file is created, so chmod tightens a store written earlier.
	writeFileSync(configFilePath(), JSON.stringify(store, null, 2), { encoding: "utf8", mode: 0o600 })
	chmodSync(configFilePath(), 0o600)
}

// ─── Public API ───────────────────────────────────────────────────────────────

export function listProfiles(): Profile[] {
	const store = readStore()
	const own: Profile[] = Object.entries(store.profiles).map(([name, config]) => ({
		name,
		apiType: entry(store.meta, name)?.apiType ?? "c8",
		config,
		createdAt: entry(store.meta, name)?.createdAt ?? null,
		description: entry(store.meta, name)?.description,
		tags: entry(store.meta, name)?.tags,
	}))

	// Merge Camunda Modeler connections; own profiles take precedence by name
	const ownNames = new Set(own.map((p) => p.name))
	const modeler = listModelerProfiles().filter((p) => !ownNames.has(p.name))

	return [...own, ...modeler]
}

export function getProfile(name: string): Profile | undefined {
	const store = readStore()
	const config = entry(store.profiles, name)
	if (!config) return undefined
	return {
		name,
		apiType: entry(store.meta, name)?.apiType ?? "c8",
		config,
		createdAt: entry(store.meta, name)?.createdAt ?? null,
		description: entry(store.meta, name)?.description,
		tags: entry(store.meta, name)?.tags,
	}
}

export function getActiveProfile(): Profile | undefined {
	const store = readStore()
	if (!store.active) return undefined
	return getProfile(store.active)
}

export function getActiveName(): string | null {
	return readStore().active
}

export function saveProfile(
	name: string,
	config: CamundaClientInput,
	apiType: ApiType = "c8",
	opts?: { description?: string; tags?: string[] },
): void {
	const store = readStore()
	store.profiles = { ...store.profiles, [name]: config }
	const meta = entry(store.meta, name) ?? { createdAt: new Date().toISOString(), apiType }
	meta.apiType = apiType
	if (opts?.description !== undefined) meta.description = opts.description || undefined
	if (opts?.tags !== undefined) meta.tags = opts.tags.length > 0 ? opts.tags : undefined
	store.meta = { ...store.meta, [name]: meta }
	// Auto-activate if this is the first profile
	if (store.active === null) store.active = name
	writeStore(store)
}

/** Update description and/or tags on an existing profile without touching its connection config. */
export function setProfileMeta(
	name: string,
	opts: { description?: string; tags?: string[] },
): boolean {
	const store = readStore()
	if (!Object.hasOwn(store.profiles, name)) return false
	const meta = entry(store.meta, name)
	if (!meta) return false
	if (opts.description !== undefined) meta.description = opts.description || undefined
	if (opts.tags !== undefined) meta.tags = opts.tags.length > 0 ? opts.tags : undefined
	writeStore(store)
	return true
}

export function deleteProfile(name: string): boolean {
	const store = readStore()
	if (!Object.hasOwn(store.profiles, name)) return false
	const { [name]: _removed, ...rest } = store.profiles
	store.profiles = rest
	const { [name]: _removedMeta, ...restMeta } = store.meta
	store.meta = restMeta
	if (store.active === name) {
		const remaining = Object.keys(store.profiles)
		store.active = remaining.length > 0 ? (remaining[0] ?? null) : null
	}
	writeStore(store)
	return true
}

export function useProfile(name: string): boolean {
	const store = readStore()
	if (!Object.hasOwn(store.profiles, name)) return false
	store.active = name
	writeStore(store)
	return true
}

export function getConfigFilePath(): string {
	return configFilePath()
}

// ─── Settings ─────────────────────────────────────────────────────────────────

export function getSettings(): Settings {
	const store = readStore()
	return { auditLogSize: store.settings?.auditLogSize ?? DEFAULT_AUDIT_LOG_SIZE }
}

export function saveSettings(settings: Partial<Settings>): void {
	const store = readStore()
	store.settings = { ...store.settings, ...settings }
	writeStore(store)
}

// ─── Audit log ────────────────────────────────────────────────────────────────

export function appendAuditEntry(profile: string, added: Omit<AuditEntry, "timestamp">): void {
	const store = readStore()
	const size = store.settings?.auditLogSize ?? DEFAULT_AUDIT_LOG_SIZE
	const log = store.auditLog ?? {}
	const existing = entry(log, profile) ?? []
	const updated = [...existing, { ...added, timestamp: new Date().toISOString() }]
	store.auditLog = { ...log, [profile]: updated.slice(-size) }
	writeStore(store)
}

export function getAuditLog(profile?: string): AuditEntry[] {
	const store = readStore()
	if (!store.auditLog) return []
	if (profile) return entry(store.auditLog, profile) ?? []
	return Object.values(store.auditLog)
		.flat()
		.sort((a, b) => a.timestamp.localeCompare(b.timestamp))
}

export function clearAuditLog(profile?: string): void {
	const store = readStore()
	if (!store.auditLog) return
	if (profile) {
		const { [profile]: _removed, ...rest } = store.auditLog
		store.auditLog = rest
	} else {
		store.auditLog = {}
	}
	writeStore(store)
}
