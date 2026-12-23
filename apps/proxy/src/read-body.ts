import type { IncomingMessage } from "node:http"

/**
 * Largest request body the proxy reads. Bodies are held in memory, so there has to be a
 * bound; this one leaves room for any deployment Camunda accepts by default (4 MB).
 */
export const MAX_BODY_BYTES = 16 * 1024 * 1024

export class BodyTooLargeError extends Error {
	constructor() {
		super(`Request body is larger than ${MAX_BODY_BYTES} bytes`)
		this.name = "BodyTooLargeError"
	}
}

/** The request body as text. Rejects with {@link BodyTooLargeError} past {@link MAX_BODY_BYTES}. */
export function readBody(req: IncomingMessage): Promise<string> {
	return new Promise((resolve, reject) => {
		let chunks: Buffer[] = []
		let size = 0
		const onData = (chunk: Buffer): void => {
			size += chunk.length
			if (size > MAX_BODY_BYTES) {
				chunks = []
				req.off("data", onData)
				// Discard the rest, so the client can finish sending and read the answer.
				req.resume()
				reject(new BodyTooLargeError())
				return
			}
			chunks.push(chunk)
		}
		req.on("data", onData)
		req.on("end", () => resolve(Buffer.concat(chunks).toString("utf8")))
		req.on("error", reject)
	})
}
