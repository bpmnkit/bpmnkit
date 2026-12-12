//! Layered layout of one container (design §8.2): cycle breaking, longest-path ranks, barycentre
//! crossing reduction and median coordinates. Integers only; source order breaks every tie.

use std::collections::VecDeque;

use crate::geometry::NODE_GAP;

/// Gap between two items when neither is a real node (dummies, ports).
pub(crate) const MINOR_GAP: i32 = 16;
/// Fixed number of crossing-reduction sweeps (alternating down and up).
const ORDER_SWEEPS: usize = 8;
/// Down + up coordinate rounds before the final two-sided pass.
const COORD_ROUNDS: usize = 4;

/// Ranks of `n` nodes for `edges` (local indices). Cycles are broken by a DFS in source order: an
/// edge that closes a cycle is reversed. Returns `(rank, reversed)`; `rank[a] != rank[b]` for every
/// edge with `a != b`.
pub(crate) fn rank(n: usize, edges: &[(usize, usize)]) -> (Vec<usize>, Vec<bool>) {
    let mut out: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (k, &(a, b)) in edges.iter().enumerate() {
        if a != b {
            out[a].push((b, k));
        }
    }
    let mut reversed = vec![false; edges.len()];
    let mut state = vec![0u8; n]; // 0 new, 1 on the stack, 2 done
    for s in 0..n {
        if state[s] != 0 {
            continue;
        }
        state[s] = 1;
        let mut stack = vec![(s, 0usize)];
        while let Some(top) = stack.last_mut() {
            let (v, i) = *top;
            if i < out[v].len() {
                top.1 += 1;
                let (w, k) = out[v][i];
                match state[w] {
                    0 => {
                        state[w] = 1;
                        stack.push((w, 0));
                    }
                    1 => reversed[k] = true,
                    _ => {}
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }

    let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for (k, &(a, b)) in edges.iter().enumerate() {
        if a == b {
            continue;
        }
        let (u, v) = if reversed[k] { (b, a) } else { (a, b) };
        succ[u].push(v);
        indeg[v] += 1;
    }
    let mut ranks = vec![0usize; n];
    let mut queue: VecDeque<usize> = (0..n).filter(|&v| indeg[v] == 0).collect();
    while let Some(v) = queue.pop_front() {
        for &w in &succ[v] {
            ranks[w] = ranks[w].max(ranks[v] + 1);
            indeg[w] -= 1;
            if indeg[w] == 0 {
                queue.push_back(w);
            }
        }
    }
    (ranks, reversed)
}

/// One segment of an edge chain between adjacent layers. `*_at`: cross offset of the attachment
/// point from the item's start (a port of a laid-out container, or the centre).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Link {
    pub up: usize,
    pub down: usize,
    pub up_at: i32,
    pub down_at: i32,
}

/// Scale of an order position against an attachment offset, so that ports of one container
/// order the edges attached to it: key = position * SCALE + offset.
const SCALE: i64 = 1 << 24;

/// Barycentre crossing reduction over `layers` (item ids, initial order = source order). Keeps the
/// ordering with the fewest crossings seen; the first one wins a tie.
pub(crate) fn order(layers: &mut [Vec<usize>], n_items: usize, links: &[Link]) {
    // (neighbour, its attachment offset)
    let mut up_nb: Vec<Vec<(usize, i32)>> = vec![Vec::new(); n_items];
    let mut down_nb: Vec<Vec<(usize, i32)>> = vec![Vec::new(); n_items];
    for l in links {
        up_nb[l.down].push((l.up, l.up_at));
        down_nb[l.up].push((l.down, l.down_at));
    }
    let mut pos = vec![0usize; n_items];
    set_pos(layers, &mut pos);
    let mut best = crossings(layers, links, &pos);
    let mut best_layers = layers.to_vec();
    for sweep in 0..ORDER_SWEEPS {
        if best == 0 {
            break;
        }
        if sweep % 2 == 0 {
            for layer in layers.iter_mut().skip(1) {
                reorder(layer, &up_nb, &mut pos);
            }
        } else {
            let last = layers.len().saturating_sub(1);
            for layer in layers[..last].iter_mut().rev() {
                reorder(layer, &down_nb, &mut pos);
            }
        }
        let c = crossings(layers, links, &pos);
        if c < best {
            best = c;
            best_layers = layers.to_vec();
        }
    }
    layers.clone_from_slice(&best_layers);
}

fn set_pos(layers: &[Vec<usize>], pos: &mut [usize]) {
    for layer in layers {
        for (i, &it) in layer.iter().enumerate() {
            pos[it] = i;
        }
    }
}

fn key(pos: usize, at: i32) -> i64 {
    pos as i64 * SCALE + i64::from(at)
}

fn reorder(layer: &mut [usize], nb: &[Vec<(usize, i32)>], pos: &mut [usize]) {
    // Barycentre as a fraction (sum, count); an item without neighbours keeps its position.
    let mut keyed: Vec<(i128, i128, usize, usize)> = layer
        .iter()
        .map(|&it| {
            let (s, c) = if nb[it].is_empty() {
                (key(pos[it], 0), 1)
            } else {
                let s: i64 = nb[it].iter().map(|&(n, at)| key(pos[n], at)).sum();
                (s, nb[it].len() as i64)
            };
            (i128::from(s), i128::from(c), pos[it], it)
        })
        .collect();
    keyed.sort_by(|a, b| (a.0 * b.1).cmp(&(b.0 * a.1)).then(a.2.cmp(&b.2)));
    for (i, k) in keyed.iter().enumerate() {
        layer[i] = k.3;
        pos[k.3] = i;
    }
}

/// Number of link crossings between adjacent layers for the order given by `pos`; links that
/// share an end cross when their attachment offsets are inverted.
pub(crate) fn crossings(layers: &[Vec<usize>], links: &[Link], pos: &[usize]) -> usize {
    let mut layer_of = vec![usize::MAX; pos.len()];
    for (l, layer) in layers.iter().enumerate() {
        for &it in layer {
            layer_of[it] = l;
        }
    }
    let mut by_layer: Vec<Vec<(i64, i64)>> = vec![Vec::new(); layers.len()];
    for l in links {
        by_layer[layer_of[l.up]].push((key(pos[l.up], l.up_at), key(pos[l.down], l.down_at)));
    }
    let mut total = 0;
    for pairs in &mut by_layer {
        pairs.sort_unstable();
        let mut lower: Vec<i64> = pairs.iter().map(|p| p.1).collect();
        total += inversions(&mut lower);
    }
    total
}

/// Strict inversions (`i < j`, `v[i] > v[j]`) by merge sort; sorts `v`.
fn inversions(v: &mut [i64]) -> usize {
    if v.len() < 2 {
        return 0;
    }
    let mid = v.len() / 2;
    let mut n = inversions(&mut v[..mid]) + inversions(&mut v[mid..]);
    let mut merged = Vec::with_capacity(v.len());
    let (mut i, mut j) = (0, mid);
    while i < mid && j < v.len() {
        if v[j] < v[i] {
            n += mid - i;
            merged.push(v[j]);
            j += 1;
        } else {
            merged.push(v[i]);
            i += 1;
        }
    }
    merged.extend_from_slice(&v[i..mid]);
    merged.extend_from_slice(&v[j..]);
    v.copy_from_slice(&merged);
    n
}

/// `(neighbour, my attachment, neighbour attachment)`.
type Attach = (usize, i32, i32);

/// Cross-axis start of every item: each sweep moves items to the median of their neighbours'
/// attachment points, then the layer is fitted to those wishes in order with minimum gaps
/// (least squares, pool-adjacent-violators). Normalised so the smallest start is 0.
pub(crate) fn assign(
    layers: &[Vec<usize>],
    size: &[i32],
    member: &[bool],
    links: &[Link],
) -> Vec<i32> {
    let n = size.len();
    let mut up: Vec<Vec<Attach>> = vec![Vec::new(); n];
    let mut down: Vec<Vec<Attach>> = vec![Vec::new(); n];
    for l in links {
        up[l.down].push((l.up, l.down_at, l.up_at));
        down[l.up].push((l.down, l.up_at, l.down_at));
    }
    let gap = |a: usize, b: usize| match (member[a], member[b]) {
        (true, true) => NODE_GAP,
        (false, false) => MINOR_GAP,
        _ => NODE_GAP / 2,
    };
    let mut left = vec![0i32; n];
    for layer in layers {
        for w in layer.windows(2) {
            left[w[1]] = left[w[0]] + size[w[0]] + gap(w[0], w[1]);
        }
    }
    let place = |layer: &[usize], left: &mut Vec<i32>, sides: &[&Vec<Vec<Attach>>]| {
        if layer.is_empty() {
            return;
        }
        let desired: Vec<i32> = layer
            .iter()
            .map(|&it| {
                let mut wish: Vec<i32> = sides
                    .iter()
                    .flat_map(|s| s[it].iter())
                    .map(|&(nb, mine, theirs)| left[nb] + theirs - mine)
                    .collect();
                median(&mut wish).unwrap_or(left[it])
            })
            .collect();
        let sep: Vec<i32> = layer
            .windows(2)
            .map(|w| size[w[0]] + gap(w[0], w[1]))
            .collect();
        for (&it, x) in layer.iter().zip(pava(&desired, &sep)) {
            left[it] = x;
        }
    };
    for _ in 0..COORD_ROUNDS {
        for layer in layers.iter().skip(1) {
            place(layer, &mut left, &[&up]);
        }
        for layer in layers[..layers.len().saturating_sub(1)].iter().rev() {
            place(layer, &mut left, &[&down]);
        }
    }
    for layer in layers {
        place(layer, &mut left, &[&up, &down]);
    }
    if let Some(min) = left.iter().copied().min() {
        for x in &mut left {
            *x -= min;
        }
    }
    left
}

fn median(v: &mut [i32]) -> Option<i32> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let k = v.len() / 2;
    Some(if v.len() % 2 == 1 {
        v[k]
    } else {
        (v[k - 1] + v[k]).div_euclid(2)
    })
}

/// Positions closest (least squares) to `desired` with `p[i+1] - p[i] >= sep[i]`.
fn pava(desired: &[i32], sep: &[i32]) -> Vec<i32> {
    let n = desired.len();
    let mut offset = vec![0i64; n];
    for i in 1..n {
        offset[i] = offset[i - 1] + i64::from(sep[i - 1]);
    }
    let mut blocks: Vec<(i64, i64)> = Vec::with_capacity(n);
    for i in 0..n {
        blocks.push((i64::from(desired[i]) - offset[i], 1));
        while blocks.len() >= 2 {
            let (s2, c2) = blocks[blocks.len() - 1];
            let (s1, c1) = blocks[blocks.len() - 2];
            if s1 * c2 > s2 * c1 {
                blocks.pop();
                let last = blocks.len() - 1;
                blocks[last] = (s1 + s2, c1 + c2);
            } else {
                break;
            }
        }
    }
    let mut out = Vec::with_capacity(n);
    for (sum, count) in blocks {
        let v = sum.div_euclid(count);
        for _ in 0..count {
            let i = out.len();
            out.push((v + offset[i]) as i32);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_chain_and_cycle() {
        let (r, rev) = rank(3, &[(0, 1), (1, 2), (0, 2)]);
        assert_eq!(r, vec![0, 1, 2]);
        assert_eq!(rev, vec![false; 3]);
        let (r, rev) = rank(3, &[(0, 1), (1, 2), (2, 0)]);
        assert_eq!(r, vec![0, 1, 2]);
        assert_eq!(rev, vec![false, false, true]);
    }

    #[test]
    fn pava_keeps_gaps() {
        assert_eq!(pava(&[0, 0, 0], &[10, 10]), vec![-10, 0, 10]);
        assert_eq!(pava(&[0, 100], &[10]), vec![0, 100]);
        assert_eq!(pava(&[5], &[]), vec![5]);
    }

    #[test]
    fn crossings_counts_inversions() {
        let layers = vec![vec![0, 1], vec![2, 3]];
        let l = |up, down| Link {
            up,
            down,
            up_at: 0,
            down_at: 0,
        };
        let pos = vec![0, 1, 0, 1];
        assert_eq!(crossings(&layers, &[l(0, 3), l(1, 2)], &pos), 1);
        assert_eq!(crossings(&layers, &[l(0, 2), l(1, 3)], &pos), 0);
        let mut ls = layers.clone();
        order(&mut ls, 4, &[l(0, 3), l(1, 2)]);
        let mut pos = vec![0; 4];
        set_pos(&ls, &mut pos);
        assert_eq!(crossings(&ls, &[l(0, 3), l(1, 2)], &pos), 0);
    }
}
