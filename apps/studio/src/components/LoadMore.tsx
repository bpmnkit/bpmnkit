import { PAGE_SIZE } from "../lib/list-state.js"

/** Shown only when the server has more rows than currently loaded. */
export function LoadMore(props: {
	loaded: number
	total?: number
	limit: number
	onMore: (n: number) => void
}) {
	const more = props.total !== undefined ? props.loaded < props.total : props.loaded >= props.limit
	if (!more) return null
	return (
		<div className="mt-3 flex items-center gap-3">
			<button
				type="button"
				className="ds-seg-btn"
				onClick={() => props.onMore(props.limit + PAGE_SIZE)}
			>
				Load more
			</button>
			{props.total !== undefined && (
				<span className="ds-datum text-muted text-xs">
					{props.loaded} of {props.total}
				</span>
			)}
		</div>
	)
}
