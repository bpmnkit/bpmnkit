import { describe, expect, it } from "vitest"
import { MAX_PARTITION, insertDeployment, nextPartition } from "../src/db/deployments.js"
import { migratedDb } from "./helpers/d1.js"

const row = (id: string, partition: number) => ({
	id,
	env: "default",
	process_id: "p",
	version: partition,
	partition_id: partition,
	build_id: "b",
	artifact: "a",
	definition_hash: "h",
	region: "ams",
	vm_size: "shared-cpu-1x",
	created_at: 0,
})

describe("deployments table", () => {
	it("holds at most one creating deployment per process, so concurrent deploys cannot both insert", async () => {
		const db = migratedDb()
		await db
			.prepare(
				"INSERT INTO builds (id, status, profile, source_hash, toolchain, created_at) VALUES ('b', 'succeeded', 'cloud', 's', 't', 0)",
			)
			.run()
		await insertDeployment(db, row("d1", 1))
		await expect(insertDeployment(db, row("d2", 2))).rejects.toThrow(/UNIQUE/)
		await db.prepare("UPDATE deployments SET status = 'active' WHERE id = 'd1'").run()
		await insertDeployment(db, row("d3", 3))
	})

	it("stops handing out partitions where keys would turn negative", async () => {
		const db = migratedDb()
		await nextPartition(db, "default")
		await db
			.prepare("UPDATE partition_seq SET next = ? WHERE env = 'default'")
			.bind(MAX_PARTITION)
			.run()
		expect(await nextPartition(db, "default")).toBe(MAX_PARTITION)
		await expect(nextPartition(db, "default")).rejects.toThrow(/partitions/)
	})
})
