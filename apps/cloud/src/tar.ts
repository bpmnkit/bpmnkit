/** Minimal ustar writer/reader: regular files only, paths up to 100 bytes. Deterministic (mtime 0). */

export interface TarEntry {
	path: string
	data: Uint8Array
}

const BLOCK = 512
const enc = new TextEncoder()
const dec = new TextDecoder()

function field(header: Uint8Array, offset: number, length: number, value: string): void {
	header.set(enc.encode(value).subarray(0, length), offset)
}

function octal(value: number, digits: number): string {
	return value.toString(8).padStart(digits, "0")
}

export function writeTar(entries: readonly TarEntry[]): Uint8Array {
	const parts: Uint8Array[] = []
	for (const { path, data } of entries) {
		if (enc.encode(path).length > 100) throw new Error(`tar path too long: ${path}`)
		const header = new Uint8Array(BLOCK)
		field(header, 0, 100, path)
		field(header, 100, 8, `${octal(0o644, 7)}\0`)
		field(header, 108, 8, `${octal(0, 7)}\0`)
		field(header, 116, 8, `${octal(0, 7)}\0`)
		field(header, 124, 12, `${octal(data.length, 11)}\0`)
		field(header, 136, 12, `${octal(0, 11)}\0`)
		field(header, 148, 8, "        ")
		field(header, 156, 1, "0")
		field(header, 257, 6, "ustar\0")
		field(header, 263, 2, "00")
		let sum = 0
		for (const b of header) sum += b
		field(header, 148, 8, `${octal(sum, 6)}\0 `)
		parts.push(header, data, new Uint8Array((BLOCK - (data.length % BLOCK)) % BLOCK))
	}
	parts.push(new Uint8Array(BLOCK * 2))
	const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0))
	let at = 0
	for (const p of parts) {
		out.set(p, at)
		at += p.length
	}
	return out
}

export function readTar(bytes: Uint8Array): TarEntry[] {
	const entries: TarEntry[] = []
	let at = 0
	while (at + BLOCK <= bytes.length) {
		const header = bytes.subarray(at, at + BLOCK)
		if (header.every((b) => b === 0)) break
		const text = (offset: number, length: number) =>
			dec.decode(header.subarray(offset, offset + length)).replace(/\0.*$/s, "")
		const size = Number.parseInt(text(124, 12).trim() || "0", 8)
		const start = at + BLOCK
		if (text(156, 1) === "0" || text(156, 1) === "") {
			entries.push({ path: text(0, 100), data: bytes.slice(start, start + size) })
		}
		at = start + Math.ceil(size / BLOCK) * BLOCK
	}
	return entries
}
