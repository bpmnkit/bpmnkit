-- Control plane registry (doc/bpmn-to-rust/cloud.md §4). Times are epoch ms; JSON columns are text.

CREATE TABLE envs (
	name TEXT PRIMARY KEY,
	gateway_app TEXT,
	gateway_url TEXT,
	region TEXT NOT NULL DEFAULT 'fra',
	vm_size TEXT NOT NULL DEFAULT 'shared-cpu-1x',
	-- Bumped on every backend list change; the gateway's ETag.
	backends_version INTEGER NOT NULL DEFAULT 0,
	created_at INTEGER NOT NULL,
	updated_at INTEGER NOT NULL
);

INSERT INTO envs (name, created_at, updated_at) VALUES ('default', 0, 0);

CREATE TABLE builds (
	id TEXT PRIMARY KEY,
	status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'succeeded', 'failed')),
	profile TEXT NOT NULL CHECK (profile IN ('cloud', 'release')),
	source_hash TEXT NOT NULL,
	toolchain TEXT NOT NULL,
	artifact TEXT,
	definition_hash TEXT,
	process_ids TEXT NOT NULL DEFAULT '[]',
	job_types TEXT NOT NULL DEFAULT '[]',
	diagnostics TEXT NOT NULL DEFAULT '[]',
	-- Per-build upload token: SHA-256 hex, single use, cleared on upload.
	upload_token_hash TEXT,
	upload_token_expires_at INTEGER,
	created_by TEXT,
	created_at INTEGER NOT NULL,
	started_at INTEGER,
	duration_ms INTEGER
);

CREATE INDEX builds_dedupe ON builds (source_hash, toolchain, status);
CREATE INDEX builds_created ON builds (created_at);

CREATE TABLE deployments (
	id TEXT PRIMARY KEY,
	env TEXT NOT NULL REFERENCES envs (name),
	process_id TEXT NOT NULL,
	version INTEGER NOT NULL,
	partition_id INTEGER NOT NULL,
	build_id TEXT NOT NULL REFERENCES builds (id),
	artifact TEXT NOT NULL,
	definition_hash TEXT NOT NULL,
	status TEXT NOT NULL CHECK (status IN ('creating', 'active', 'draining', 'stopped', 'failed', 'destroyed')),
	fly_app TEXT,
	fly_machine_id TEXT,
	fly_volume_id TEXT,
	region TEXT,
	vm_size TEXT,
	machine_state TEXT,
	url TEXT,
	active_instances INTEGER NOT NULL DEFAULT 0,
	next_timer_at INTEGER,
	-- Per-deployment token the runner presents to GET /internal/artifacts/:sha256 (SHA-256 hex).
	artifact_token_hash TEXT,
	previous_id TEXT,
	error TEXT,
	created_at INTEGER NOT NULL,
	updated_at INTEGER NOT NULL,
	UNIQUE (env, partition_id)
);

CREATE INDEX deployments_env ON deployments (env, process_id, status);
CREATE INDEX deployments_artifact_token ON deployments (artifact_token_hash);

CREATE TABLE tokens (
	id TEXT PRIMARY KEY,
	name TEXT NOT NULL,
	-- SHA-256 hex of the full secret; the secret itself is never stored.
	hash TEXT NOT NULL UNIQUE,
	-- First characters of the secret, shown in listings.
	prefix TEXT NOT NULL,
	scopes TEXT NOT NULL,
	created_by TEXT,
	created_at INTEGER NOT NULL,
	last_used_at INTEGER,
	expires_at INTEGER,
	revoked_at INTEGER
);

-- Next partition id per environment. Destroyed partitions are never reused (ids stop at 4095: keys are signed 64-bit with 51 counter bits).
CREATE TABLE partition_seq (
	env TEXT PRIMARY KEY REFERENCES envs (name),
	next INTEGER NOT NULL DEFAULT 1
);
