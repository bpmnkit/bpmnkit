//! Edge polylines (design §8.3): through the dummy nodes and ports of every container an edge
//! crosses. Rows are crossed straight, so only the gaps between rows hold slanted segments and no
//! segment enters a node box. Rounded bends are drawn by the SVG.

use std::collections::BTreeMap;

use crate::compound::{Boxed, Class, Ctx, LABEL_CLEAR};
use crate::geometry::{EdgePath, LabelBox, NodeBox};
use crate::text::{edge_label_size, pill_label};

/// Size of a self loop beside its node.
const LOOP: i32 = 24;

/// Spreads the attachment points of the edges that end at one node side evenly along that side,
/// ordered by where the other end sits, so arrowheads do not stack.
pub(crate) fn spread(b: &mut Boxed) {
    // (item, side) → [(other end, edge, chain, position)]
    type Ends = Vec<(i32, usize, usize, usize)>;
    let mut groups: BTreeMap<(usize, u8), Ends> = BTreeMap::new();
    for (ci, ch) in b.chains.iter().enumerate() {
        let last = ch.items.len() - 1;
        for (pos, side, other) in [(0, 1u8, 1), (last, 0u8, last - 1)] {
            if ch.spread[pos] {
                groups.entry((ch.items[pos], side)).or_default().push((
                    ch.at[other],
                    ch.edge,
                    ci,
                    pos,
                ));
            }
        }
    }
    for ((it, _), mut list) in groups {
        list.sort_unstable();
        let n = list.len() as i32;
        let (start, w) = (b.cross[it], b.items[it].size.0);
        for (k, &(_, _, ci, pos)) in list.iter().enumerate() {
            b.chains[ci].at[pos] = start + w * (k as i32 + 1) / (n + 1);
        }
    }
}

pub(crate) fn paths(
    ctx: &Ctx,
    boxed: &[Option<Boxed>],
    origin: &[(i32, i32)],
    nodes: &[NodeBox],
) -> Vec<EdgePath> {
    ctx.g
        .edges
        .iter()
        .enumerate()
        .map(|(e, edge)| {
            let label = pill_label(edge).map(|l| edge_label_size(l, edge.count));
            let (points, label) = match ctx.classes[e] {
                Class::Invalid => (Vec::new(), None),
                Class::Loop(v) => self_loop(&nodes[v], label),
                Class::Nested { outer, inner } => {
                    let from_inner = ctx.ends[e].0 == inner;
                    nested(ctx, &nodes[outer], &nodes[inner], from_inner, label)
                }
                Class::Layered { lca, .. } => layered(ctx, boxed, origin, e, lca, label),
            };
            EdgePath {
                id: edge.id.clone(),
                points: simplify(points),
                label,
            }
        })
        .collect()
}

type Pts = Vec<(i32, i32)>;

fn layered(
    ctx: &Ctx,
    boxed: &[Option<Boxed>],
    origin: &[(i32, i32)],
    e: usize,
    lca: usize,
    label: Option<(i32, i32)>,
) -> (Pts, Option<LabelBox>) {
    let (f, t) = ctx.ends[e];
    let rev = ctx.reversed[e];
    let (top, bottom) = if rev { (t, f) } else { (f, t) };
    let below = |x: usize| -> Vec<usize> {
        ctx.tree
            .up(x)
            .into_iter()
            .take_while(|&c| c != lca)
            .collect()
    };
    let mut seq = below(top);
    seq.push(lca);
    seq.extend(below(bottom).into_iter().rev());

    let axes = ctx.axes;
    let mut pts = Vec::new();
    let mut label_box = None;
    for c in seq {
        let Some(b) = boxed[c].as_ref() else { continue };
        let Some(&ci) = b.chain_of.get(&e) else {
            continue;
        };
        let ch = &b.chains[ci];
        let o = origin[c];
        let abs = |p: (i32, i32)| {
            let (x, y) = axes.swap(p);
            (x + o.0, y + o.1)
        };
        for k in 0..ch.items.len() - 1 {
            let (i, j) = (ch.items[k], ch.items[k + 1]);
            let q = (ch.at[k], b.rows[b.items[i].layer].1);
            let r = (ch.at[k + 1], b.rows[b.items[j].layer].0);
            pts.push(abs((ch.at[k], b.rank_end(i))));
            pts.push(abs(q));
            pts.push(abs(r));
            pts.push(abs((ch.at[k + 1], b.rank_start(j))));
            if let (Some(size), Some(&g)) = (label, b.label_gap.get(&e)) {
                if c == lca && b.items[i].layer == g && r.1 > q.1 {
                    let (lc, lr) = axes.swap(size);
                    let m = label_row(ctx, b, e, g, (q.1, r.1), lr);
                    let at = q.0 + (r.0 - q.0) * (m - q.1) / (r.1 - q.1);
                    let start = (at - lc / 2).min(b.size.0 - lc).max(0);
                    let (x, y) = abs((start, m - lr / 2));
                    label_box = Some(LabelBox {
                        x,
                        y,
                        w: size.0,
                        h: size.1,
                    });
                }
            }
        }
    }
    if rev {
        pts.reverse();
    }
    (pts, label_box)
}

/// Centre row (layer axis) of edge `e`'s label inside gap `g` spanning `span`. Alone it sits in
/// the middle; with others in the same gap they stack in edge order, so no two labels overlap.
fn label_row(ctx: &Ctx, b: &Boxed, e: usize, g: usize, span: (i32, i32), own: i32) -> i32 {
    let mates: Vec<(usize, i32)> = b
        .label_gap
        .iter()
        .filter(|&(_, &l)| l == g)
        .filter_map(|(&o, _)| {
            // Same text rule as `compound`, which reserves the gap: count-only pills stack too.
            let text = pill_label(&ctx.g.edges[o])?;
            Some((
                o,
                ctx.axes.swap(edge_label_size(text, ctx.g.edges[o].count)).1,
            ))
        })
        .collect();
    if mates.len() < 2 {
        return (span.0 + span.1) / 2;
    }
    let total: i32 =
        mates.iter().map(|m| m.1).sum::<i32>() + (mates.len() as i32 - 1) * LABEL_CLEAR;
    let mut top = span.0 + (span.1 - span.0 - total) / 2;
    for (o, h) in mates {
        if o == e {
            return top + own / 2;
        }
        top += h + LABEL_CLEAR;
    }
    (span.0 + span.1) / 2
}

/// An edge between a container and one of its descendants: from the container's start border
/// straight to the descendant.
fn nested(
    ctx: &Ctx,
    outer: &NodeBox,
    inner: &NodeBox,
    from_inner: bool,
    label: Option<(i32, i32)>,
) -> (Pts, Option<LabelBox>) {
    let axes = ctx.axes;
    let o = axes.swap((outer.x, outer.y));
    let i = axes.swap((inner.x, inner.y));
    let at = i.0 + axes.swap((inner.w, inner.h)).0 / 2;
    let mut pts = vec![axes.swap((at, o.1)), axes.swap((at, i.1))];
    if from_inner {
        pts.reverse();
    }
    let label = label.map(|(w, h)| {
        let (mx, my) = ((pts[0].0 + pts[1].0) / 2, (pts[0].1 + pts[1].1) / 2);
        LabelBox {
            x: (mx - w / 2).max(0),
            y: (my - h / 2).max(0),
            w,
            h,
        }
    });
    (pts, label)
}

fn self_loop(n: &NodeBox, label: Option<(i32, i32)>) -> (Pts, Option<LabelBox>) {
    let x = n.x + n.w;
    let (ya, yb) = (n.y + n.h / 3, n.y + 2 * n.h / 3);
    let pts = vec![(x, ya), (x + LOOP, ya), (x + LOOP, yb), (x, yb)];
    let label = label.map(|(w, h)| LabelBox {
        x: x + LOOP,
        y: (ya + yb) / 2 - h / 2,
        w,
        h,
    });
    (pts, label)
}

/// Drops repeated points and points in the middle of a straight run.
fn simplify(pts: Pts) -> Pts {
    let mut out: Pts = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last() == Some(&p) {
            continue;
        }
        if out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let (d1, d2) = ((b.0 - a.0, b.1 - a.1), (p.0 - b.0, p.1 - b.1));
            let crossp = i64::from(d1.0) * i64::from(d2.1) - i64::from(d1.1) * i64::from(d2.0);
            let dot = i64::from(d1.0) * i64::from(d2.0) + i64::from(d1.1) * i64::from(d2.1);
            if crossp == 0 && dot >= 0 {
                out.pop();
            }
        }
        out.push(p);
    }
    if out.len() == 1 {
        out.push(out[0]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::simplify;

    #[test]
    fn simplify_drops_duplicates_and_straight_runs() {
        assert_eq!(
            simplify(vec![(0, 0), (0, 0), (0, 5), (0, 10), (5, 20), (5, 20)]),
            vec![(0, 0), (0, 10), (5, 20)]
        );
        assert_eq!(simplify(vec![(3, 3), (3, 3)]), vec![(3, 3), (3, 3)]);
    }
}
