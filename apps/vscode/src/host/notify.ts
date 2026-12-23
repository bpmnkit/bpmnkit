/**
 * Text for a notification that carries anything the extension did not write:
 * file names, diagram content, webview messages, server responses.
 */

const MAX_LENGTH = 500

/**
 * One capped line in which `[label](target)` stays plain text; VS Code would
 * otherwise render it as a link.
 */
export function notificationText(text: string): string {
	const line = text
		.replace(/[\s\p{Cc}\p{Cf}]+/gu, " ")
		.trim()
		.replaceAll("](", "] (")
	return line.length > MAX_LENGTH ? `${line.slice(0, MAX_LENGTH - 1)}…` : line
}
