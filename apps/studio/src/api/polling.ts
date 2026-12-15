const TERMINAL = new Set(["COMPLETED", "CANCELED", "TERMINATED"])

/** Poll interval that stops while the tab is hidden or once `done(data)` holds. */
export function pollInterval<T>(
	ms: number,
	done?: (data: T | undefined) => boolean,
	hidden: () => boolean = () => typeof document !== "undefined" && document.hidden,
): (query: { state: { data: T | undefined } }) => number | false {
	return (q) => (hidden() || done?.(q.state.data) ? false : ms)
}

export const isTerminalInstance = (i: { state: string } | undefined): boolean =>
	i !== undefined && TERMINAL.has(i.state)
