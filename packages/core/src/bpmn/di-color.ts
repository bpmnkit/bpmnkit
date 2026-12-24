export const BIOC_NS = "http://bpmn.io/schema/bpmn/biocolor/1.0"
export const COLOR_NS = "http://www.omg.org/spec/BPMN/non-normative/color/1.0"

export interface DiColor {
	fill?: string
	stroke?: string
}

export function readDiColor(attrs: Record<string, string>): DiColor {
	return {
		fill: attrs["bioc:fill"] ?? attrs["color:background-color"] ?? undefined,
		stroke: attrs["bioc:stroke"] ?? attrs["color:border-color"] ?? undefined,
	}
}

export function writeDiColor(
	attrs: Record<string, string>,
	color: DiColor,
): Record<string, string> {
	// Build a new object, omitting existing color keys, then add new ones if set
	const r: Record<string, string> = {}
	const colorKeys = new Set([
		"bioc:fill",
		"color:background-color",
		"bioc:stroke",
		"color:border-color",
	])
	for (const [k, v] of Object.entries(attrs)) {
		if (!colorKeys.has(k)) r[k] = v
	}
	if (color.fill) {
		r["bioc:fill"] = color.fill
		r["color:background-color"] = color.fill
	}
	if (color.stroke) {
		r["bioc:stroke"] = color.stroke
		r["color:border-color"] = color.stroke
	}
	return r
}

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
