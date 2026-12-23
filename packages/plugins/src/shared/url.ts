/** Resolves relative URLs for the protocol check only; the result is never used as a link. */
const BASE = "https://relative.invalid/"

/**
 * Parses `value` as the browser would, so that stray whitespace and control
 * characters cannot disguise the scheme. Returns `null` when it is not a URL.
 */
export function parseUrl(value: string): URL | null {
	try {
		return new URL(value, BASE)
	} catch {
		return null
	}
}

/** True for http and https URLs, including relative ones. */
export function isWebUrl(value: string): boolean {
	const protocol = parseUrl(value)?.protocol
	return protocol === "http:" || protocol === "https:"
}
