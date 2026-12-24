/** Truncate `text` to at most `maxLen` characters, appending "…" when shortened. */
export function truncate(text: string, maxLen: number): string {
	if (maxLen <= 0) return ""
	if (text.length <= maxLen) return text
	if (maxLen === 1) return "…"
	return `${text.slice(0, maxLen - 1)}…`
}

/** Pad `text` with trailing spaces so the result is exactly `width` characters wide. */
export function padEnd(text: string, width: number): string {
	if (text.length >= width) return text.slice(0, width)
	return text + " ".repeat(width - text.length)
}

// ESC, BEL, the 8-bit C1 controls and the rest of C0, apart from the characters the
// conformance outputs keep: tab, newline, CR, BS, FF, SOH, US and DEL.
// biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are what is removed
const CONTROL = /[\x00\x02-\x07\x0b\x0e-\x1e\x80-\x9f]/g

/**
 * A copy of a parsed document without the control characters terminals act on;
 * the text of a diagram must not move the cursor or set the clipboard.
 */
export function printable<T>(value: T): T {
	if (typeof value === "string") return value.replace(CONTROL, "") as T
	if (Array.isArray(value)) return value.map(printable) as T
	if (value === null || typeof value !== "object") return value
	return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, printable(item)])) as T
}
