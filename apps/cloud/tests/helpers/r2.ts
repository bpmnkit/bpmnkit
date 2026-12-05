/** In-memory R2 with the slice the Worker uses: put/get/head/delete. */
export class FakeR2 {
	readonly objects = new Map<string, { body: Uint8Array; contentType?: string }>()

	async put(
		key: string,
		value: string | ArrayBuffer | ArrayBufferView | ReadableStream,
		opts?: R2PutOptions,
	) {
		const body = await toBytes(value)
		const meta = opts?.httpMetadata
		const contentType =
			meta instanceof Headers ? (meta.get("content-type") ?? undefined) : meta?.contentType
		this.objects.set(key, { body, contentType })
		return { key, size: body.byteLength } as unknown as R2Object
	}

	async get(key: string) {
		const o = this.objects.get(key)
		if (!o) return null
		const body = o.body
		return {
			key,
			size: body.byteLength,
			httpMetadata: { contentType: o.contentType },
			body: new Response(body).body,
			arrayBuffer: async () => body.slice().buffer,
			text: async () => new TextDecoder().decode(body),
		} as unknown as R2ObjectBody
	}

	async head(key: string) {
		const o = this.objects.get(key)
		return o ? ({ key, size: o.body.byteLength } as unknown as R2Object) : null
	}

	async delete(key: string | string[]) {
		for (const k of Array.isArray(key) ? key : [key]) this.objects.delete(k)
	}

	asBinding(): R2Bucket {
		return this as unknown as R2Bucket
	}
}

async function toBytes(
	value: string | ArrayBuffer | ArrayBufferView | ReadableStream,
): Promise<Uint8Array> {
	if (typeof value === "string") return new TextEncoder().encode(value)
	if (value instanceof ArrayBuffer) return new Uint8Array(value.slice(0))
	if (ArrayBuffer.isView(value)) {
		return new Uint8Array(value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength))
	}
	return new Uint8Array(await new Response(value).arrayBuffer())
}
