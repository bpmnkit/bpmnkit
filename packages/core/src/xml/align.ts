/**
 * The most cells the exact alignment's table may have. Above it, two long lists
 * are lined up without a table, which would otherwise outgrow memory.
 */
const MAX_TABLE = 16_000_000

/**
 * Lines up two sequences by longest common subsequence.
 *
 * Returns, for each index in `a`, the index in `b` it pairs with, or -1. An
 * alignment rather than a set of pairs, because reordered items have to come
 * out reordered: matching on keys alone would rewrite each item where it
 * stands and silently keep the old order.
 *
 * Two sequences too long for the table are lined up by {@link alignUnique},
 * which is as good wherever no key repeats.
 */
export function align(a: readonly string[], b: readonly string[]): number[] {
	const pairing = new Array<number>(a.length).fill(-1)
	// What both start with pairs up either way, so it stays out of the table
	let same = 0
	while (same < a.length && same < b.length && a[same] === b[same]) {
		pairing[same] = same
		same += 1
	}
	const rows = a.length - same
	const columns = b.length - same
	if (rows === 0 || columns === 0) return pairing
	if (rows * columns > MAX_TABLE) return alignUnique(a, b, same, pairing)

	const width = columns + 1
	const table = new Int32Array((rows + 1) * width)
	for (let i = rows - 1; i >= 0; i -= 1) {
		for (let j = columns - 1; j >= 0; j -= 1) {
			const cell = i * width + j
			table[cell] =
				a[same + i] === b[same + j]
					? (table[cell + width + 1] as number) + 1
					: Math.max(table[cell + width] as number, table[cell + 1] as number)
		}
	}

	let i = 0
	let j = 0
	while (i < rows && j < columns) {
		const cell = i * width + j
		if (a[same + i] === b[same + j]) {
			pairing[same + i] = same + j
			i += 1
			j += 1
		} else if ((table[cell + width] as number) >= (table[cell + 1] as number)) {
			i += 1
		} else {
			j += 1
		}
	}
	return pairing
}

/**
 * Pairs the nth item of a key in `a` with the nth in `b`, and keeps the longest
 * run of pairs that do not cross.
 */
function alignUnique(
	a: readonly string[],
	b: readonly string[],
	from: number,
	pairing: number[],
): number[] {
	const candidates = matchByKey(a.slice(from), b.slice(from))
	// The last pair of the best run of each length, and the pair each one follows
	const tails: number[] = []
	const previous = new Array<number>(candidates.length).fill(-1)
	for (const [i, j] of candidates.entries()) {
		if (j < 0) continue
		let low = 0
		let high = tails.length
		while (low < high) {
			const middle = (low + high) >> 1
			if ((candidates[tails[middle] as number] as number) < j) low = middle + 1
			else high = middle
		}
		previous[i] = tails[low - 1] ?? -1
		tails[low] = i
	}
	for (let i = tails.at(-1) ?? -1; i >= 0; i = previous[i] as number) {
		pairing[from + i] = from + (candidates[i] as number)
	}
	return pairing
}

/**
 * Pairs each item with the first unused item of the same key, whatever position
 * it holds.
 *
 * Where {@link align} produces the reordering the two sequences differ by, this
 * produces none: an item that moved is patched where it already stands.
 */
export function matchByKey(a: readonly string[], b: readonly string[]): number[] {
	// Last first, so that the first unused one is taken off the end
	const available = new Map<string, number[]>()
	for (let index = b.length - 1; index >= 0; index -= 1) {
		const key = b[index] as string
		const list = available.get(key)
		if (list === undefined) available.set(key, [index])
		else list.push(index)
	}
	return a.map((key) => available.get(key)?.pop() ?? -1)
}
