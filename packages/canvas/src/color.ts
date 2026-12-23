const PLAIN =
	/^(?:#[0-9a-f]{3,8}|[a-z]+|(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\([a-z0-9.,%+/ -]*\))$/i
const VAR = /^var\(\s*--[\w-]+\s*(?:,(.*))?\)$/i

/**
 * Whether a colour read from a diagram is only a colour. It goes into a `style`
 * string, where anything else would be more declarations or a resource to load.
 */
export function isPlainColor(value: string): boolean {
	const color = value.trim()
	if (color.length > 128) return false
	const fallback = VAR.exec(color)
	if (!fallback) return PLAIN.test(color)
	return fallback[1] === undefined || isPlainColor(fallback[1])
}
