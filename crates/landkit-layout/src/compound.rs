//! Bottom-up compound layout (design §8.1): each container is laid out alone, then becomes one
//! fixed-size node of its parent. An edge that crosses container borders is ranked in the lowest
//! common container and gets a port on every border it crosses, so it enters a container through
//! its border and never through a sibling box.

use std::collections::BTreeMap;

use landkit_core::{Direction, ViewGraph};

use crate::geometry::{leaf_size, Layout, NodeBox, MARGIN, PAD, RANK_GAP, TITLE_BAND};
use crate::layered::{self, Link};
use crate::route;
use crate::text::{edge_label_size, pill_label};

/// Clearance between an edge label and the rows above and below it.
pub(crate) const LABEL_CLEAR: i32 = 16;

/// Lays out one view: integer boxes and polylines in `ViewGraph` order (design §8).
pub fn layout(g: &ViewGraph) -> Layout {
    let axes = Axes(g.direction);
    let n = g.nodes.len();
    let mut index = BTreeMap::new();
    for (i, node) in g.nodes.iter().enumerate() {
        index.entry(node.id.as_str()).or_insert(i);
    }
    let tree = Tree::new(g, &index);
    let mut ends = vec![(0, 0); g.edges.len()];
    let classes: Vec<Class> = g
        .edges
        .iter()
        .enumerate()
        .map(
            |(e, edge)| match (index.get(edge.from.as_str()), index.get(edge.to.as_str())) {
                (Some(&f), Some(&t)) => {
                    ends[e] = (f, t);
                    classify(&tree, f, t)
                }
                _ => Class::Invalid,
            },
        )
        .collect();

    // Ranks depend on structure only, so every container is ranked before any is sized: the side
    // of a port (start or end border) follows from the ranks in the lowest common container.
    let mut local = vec![0usize; n];
    for kids in &tree.kids {
        for (k, &m) in kids.iter().enumerate() {
            local[m] = k;
        }
    }
    let mut rank_of = vec![0usize; n];
    let mut reversed = vec![false; g.edges.len()];
    for (c, members) in tree.kids.iter().enumerate() {
        if members.is_empty() {
            continue;
        }
        let mut ids = Vec::new();
        let mut pairs = Vec::new();
        for (e, class) in classes.iter().enumerate() {
            if let Class::Layered { lca, a, b } = *class {
                if lca == c {
                    ids.push(e);
                    pairs.push((local[a], local[b]));
                }
            }
        }
        let (ranks, rev) = layered::rank(members.len(), &pairs);
        for (k, &m) in members.iter().enumerate() {
            rank_of[m] = ranks[k];
        }
        for (k, &e) in ids.iter().enumerate() {
            reversed[e] = rev[k];
        }
    }

    let ctx = Ctx {
        g,
        tree: &tree,
        classes: &classes,
        ends: &ends,
        reversed: &reversed,
        rank_of: &rank_of,
        axes,
    };
    let mut boxed: Vec<Option<Boxed>> = (0..=n).map(|_| None).collect();
    let mut size: Vec<(i32, i32)> = g.nodes.iter().map(|v| leaf_size(v.kind)).collect();
    // A child always has a larger index than its parent, so reverse index order is bottom-up.
    for c in (0..n).rev().chain([n]) {
        if tree.kids[c].is_empty() {
            continue;
        }
        let mut b = build(&ctx, c, &size, &boxed);
        route::spread(&mut b);
        if c < n {
            size[c] = axes.swap(b.size);
        }
        boxed[c] = Some(b);
    }

    let mut origin = vec![(0, 0); n + 1];
    let mut nodes = Vec::with_capacity(n);
    for (i, node) in g.nodes.iter().enumerate() {
        let h = tree.holder(i);
        let (x, y) = match &boxed[h] {
            Some(b) => {
                let it = b.member_item[&i];
                axes.swap((b.cross[it], b.rank[it]))
            }
            None => (MARGIN, MARGIN),
        };
        origin[i] = (origin[h].0 + x, origin[h].1 + y);
        nodes.push(NodeBox {
            id: node.id.clone(),
            x: origin[i].0,
            y: origin[i].1,
            w: size[i].0,
            h: size[i].1,
        });
    }
    let (mut width, mut height) = boxed[n]
        .as_ref()
        .map_or((2 * MARGIN, 2 * MARGIN), |b| axes.swap(b.size));
    let edges = route::paths(&ctx, &boxed, &origin, &nodes);
    // Self loops and their labels may reach past the margin.
    for e in &edges {
        for &(x, y) in &e.points {
            width = width.max(x + MARGIN);
            height = height.max(y + MARGIN);
        }
        if let Some(l) = e.label {
            width = width.max(l.x + l.w + MARGIN);
            height = height.max(l.y + l.h + MARGIN);
        }
    }
    Layout {
        width,
        height,
        nodes,
        edges,
    }
}

/// Read-only inputs shared by the container and routing passes.
pub(crate) struct Ctx<'a> {
    pub g: &'a ViewGraph,
    pub tree: &'a Tree,
    pub classes: &'a [Class],
    /// `(from, to)` node indices; meaningless for `Class::Invalid`.
    pub ends: &'a [(usize, usize)],
    pub reversed: &'a [bool],
    pub rank_of: &'a [usize],
    pub axes: Axes,
}

/// Maps real `(x, y)` / `(w, h)` to `(cross, rank)` and back: the flow runs along the rank axis.
#[derive(Clone, Copy)]
pub(crate) struct Axes(pub Direction);

impl Axes {
    pub fn swap(self, p: (i32, i32)) -> (i32, i32) {
        match self.0 {
            Direction::Down => p,
            Direction::Right => (p.1, p.0),
        }
    }

    /// Padding `(cross start, cross end, rank start, rank end)`; the title band is always on top.
    fn pads(self, root: bool) -> (i32, i32, i32, i32) {
        if root {
            return (MARGIN, MARGIN, MARGIN, MARGIN);
        }
        match self.0 {
            Direction::Down => (PAD, PAD, TITLE_BAND, PAD),
            Direction::Right => (TITLE_BAND, PAD, PAD, PAD),
        }
    }
}

/// Containment: index `n` is the root container.
pub(crate) struct Tree {
    pub n: usize,
    pub parent: Vec<Option<usize>>,
    pub kids: Vec<Vec<usize>>,
}

impl Tree {
    fn new(g: &ViewGraph, index: &BTreeMap<&str, usize>) -> Tree {
        let n = g.nodes.len();
        let mut parent = vec![None; n];
        let mut kids = vec![Vec::new(); n + 1];
        for (i, node) in g.nodes.iter().enumerate() {
            // Parents come first in a view graph; anything else is treated as top level.
            let p = node
                .parent
                .as_deref()
                .and_then(|p| index.get(p).copied())
                .filter(|&p| p < i);
            parent[i] = p;
            kids[p.unwrap_or(n)].push(i);
        }
        Tree { n, parent, kids }
    }

    pub fn holder(&self, i: usize) -> usize {
        self.parent[i].unwrap_or(self.n)
    }

    /// Strict ancestors of node `i`, innermost first, ending with the root.
    pub fn up(&self, i: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut c = i;
        loop {
            let h = self.holder(c);
            out.push(h);
            if h == self.n {
                return out;
            }
            c = h;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    /// An endpoint is not a node of the view.
    Invalid,
    Loop(usize),
    /// `outer` contains `inner`; one of them is `from`.
    Nested {
        outer: usize,
        inner: usize,
    },
    /// Ranked in container `lca` between its members `a` (holds `from`) and `b` (holds `to`).
    Layered {
        lca: usize,
        a: usize,
        b: usize,
    },
}

fn classify(tree: &Tree, f: usize, t: usize) -> Class {
    if f == t {
        return Class::Loop(f);
    }
    let uf = tree.up(f);
    let ut = tree.up(t);
    if uf.contains(&t) {
        return Class::Nested { outer: t, inner: f };
    }
    if ut.contains(&f) {
        return Class::Nested { outer: f, inner: t };
    }
    let lca = uf
        .iter()
        .copied()
        .find(|c| ut.contains(c))
        .unwrap_or(tree.n);
    let toward = |x: usize, up: &[usize]| match up.iter().position(|&c| c == lca) {
        Some(0) | None => x,
        Some(k) => up[k - 1],
    };
    Class::Layered {
        lca,
        a: toward(f, &uf),
        b: toward(t, &ut),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ItemKind {
    Member(usize),
    Dummy,
    Port,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Item {
    pub kind: ItemKind,
    /// 0 = start-border ports, 1..=R = member ranks, R + 1 = end-border ports.
    pub layer: usize,
    /// `(cross, rank)`.
    pub size: (i32, i32),
}

/// The part of one edge inside one container, from the start side to the end side.
pub(crate) struct Chain {
    pub edge: usize,
    pub items: Vec<usize>,
    /// Box-local cross coordinate where the edge attaches to each item.
    pub at: Vec<i32>,
    /// The attachment may move along the node border (the edge ends at that node).
    pub spread: Vec<bool>,
}

/// One laid-out container, in box-local abstract coordinates.
pub(crate) struct Boxed {
    pub items: Vec<Item>,
    pub cross: Vec<i32>,
    pub rank: Vec<i32>,
    /// Rank interval of every layer; port layers are zero-width at the border.
    pub rows: Vec<(i32, i32)>,
    pub chains: Vec<Chain>,
    pub chain_of: BTreeMap<usize, usize>,
    /// Edge → cross offset of its port from the box start.
    pub ports: BTreeMap<usize, i32>,
    pub member_item: BTreeMap<usize, usize>,
    /// Edge → layer `g`: its label sits in the gap between layers `g` and `g + 1`.
    pub label_gap: BTreeMap<usize, usize>,
    /// `(cross, rank)`.
    pub size: (i32, i32),
}

impl Boxed {
    pub fn rank_start(&self, it: usize) -> i32 {
        match self.items[it].kind {
            ItemKind::Member(_) => self.rank[it],
            _ => self.rows[self.items[it].layer].0,
        }
    }

    pub fn rank_end(&self, it: usize) -> i32 {
        let item = &self.items[it];
        match item.kind {
            ItemKind::Member(_) => self.rank[it] + item.size.1,
            ItemKind::Dummy => self.rows[item.layer].1,
            ItemKind::Port => self.rows[item.layer].0,
        }
    }
}

fn add(items: &mut Vec<Item>, layers: &mut [Vec<usize>], kind: ItemKind, layer: usize) -> usize {
    items.push(Item {
        kind,
        layer,
        size: (0, 0),
    });
    layers[layer].push(items.len() - 1);
    items.len() - 1
}

fn build(ctx: &Ctx, c: usize, size: &[(i32, i32)], boxed: &[Option<Boxed>]) -> Boxed {
    let Ctx {
        g,
        tree,
        classes,
        ends,
        reversed,
        rank_of,
        axes,
    } = *ctx;
    let members = &tree.kids[c];
    let ranks = members.iter().map(|&m| rank_of[m]).max().unwrap_or(0) + 1;
    let mut items: Vec<Item> = Vec::new();
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); ranks + 2];
    let mut member_item = BTreeMap::new();
    for &m in members {
        let it = add(&mut items, &mut layers, ItemKind::Member(m), rank_of[m] + 1);
        items[it].size = axes.swap(size[m]);
        member_item.insert(m, it);
    }

    let mut chains: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut label_gap = BTreeMap::new();
    for (e, class) in classes.iter().enumerate() {
        let Class::Layered { lca, a, b } = *class else {
            continue;
        };
        let rev = reversed[e];
        if lca == c {
            let (u, v) = if rev { (b, a) } else { (a, b) };
            let (lu, lv) = (rank_of[u] + 1, rank_of[v] + 1);
            let mut ch = vec![member_item[&u]];
            for l in lu + 1..lv {
                ch.push(add(&mut items, &mut layers, ItemKind::Dummy, l));
            }
            ch.push(member_item[&v]);
            if pill_label(&g.edges[e]).is_some() {
                label_gap.insert(e, lu + (lv - lu - 1) / 2);
            }
            chains.push((e, ch));
            continue;
        }
        // `c` may lie strictly between an endpoint and `lca`: the edge crosses c's border.
        let (f, t) = ends[e];
        for (end, port_at_end) in [(f, !rev), (t, rev)] {
            let up = tree.up(end);
            let Some(k) = up.iter().position(|&x| x == c) else {
                continue;
            };
            if up.iter().position(|&x| x == lca).is_none_or(|l| l <= k) {
                continue;
            }
            let x = if k == 0 { end } else { up[k - 1] };
            let lx = rank_of[x] + 1;
            let xi = member_item[&x];
            let ch = if port_at_end {
                let mut ch = vec![xi];
                for l in lx + 1..=ranks {
                    ch.push(add(&mut items, &mut layers, ItemKind::Dummy, l));
                }
                ch.push(add(&mut items, &mut layers, ItemKind::Port, ranks + 1));
                ch
            } else {
                let mut ch = vec![add(&mut items, &mut layers, ItemKind::Port, 0)];
                for l in 1..lx {
                    ch.push(add(&mut items, &mut layers, ItemKind::Dummy, l));
                }
                ch.push(xi);
                ch
            };
            chains.push((e, ch));
        }
    }

    // Attachment offset from the item start, and whether it may spread along the border.
    let attach = |it: usize, e: usize| -> (i32, bool) {
        match items[it].kind {
            ItemKind::Member(m) => match boxed[m].as_ref().and_then(|b| b.ports.get(&e)) {
                Some(&p) => (p, false),
                None => (items[it].size.0 / 2, true),
            },
            _ => (0, false),
        }
    };
    let mut links = Vec::new();
    for (e, ch) in &chains {
        for w in ch.windows(2) {
            links.push(Link {
                up: w[0],
                down: w[1],
                up_at: attach(w[0], *e).0,
                down_at: attach(w[1], *e).0,
            });
        }
    }
    layered::order(&mut layers, items.len(), &links);
    let cross_size: Vec<i32> = items.iter().map(|i| i.size.0).collect();
    let member: Vec<bool> = items
        .iter()
        .map(|i| matches!(i.kind, ItemKind::Member(_)))
        .collect();
    let left = layered::assign(&layers, &cross_size, &member, &links);

    let (cs, ce, rs, re) = axes.pads(c == tree.n);
    let mut ext = vec![0; ranks + 2];
    for it in &items {
        ext[it.layer] = ext[it.layer].max(it.size.1);
    }
    let mut gap = vec![RANK_GAP; ranks + 1];
    // Labels sharing a gap stack one above the other (see `route::layered`), so the gap must hold
    // all of them.
    let mut stacked: BTreeMap<usize, (i32, i32)> = BTreeMap::new();
    for (&e, &l) in &label_gap {
        if let Some(text) = pill_label(&g.edges[e]) {
            let h = axes.swap(edge_label_size(text, g.edges[e].count)).1;
            let s = stacked.entry(l).or_insert((0, 0));
            s.0 += h;
            s.1 += 1;
        }
    }
    for (l, (heights, n)) in stacked {
        let need = heights + (n - 1) * LABEL_CLEAR + 2 * LABEL_CLEAR;
        gap[l] = gap[l].max(need);
    }
    let mut rows = vec![(0, 0); ranks + 2];
    let mut r = rs;
    for l in 1..=ranks {
        rows[l] = (r, r + ext[l]);
        r = rows[l].1 + gap[l];
    }
    let rank_total = rows[ranks].1 + re;
    rows[ranks + 1] = (rank_total, rank_total);
    let content = items
        .iter()
        .zip(&left)
        .map(|(it, &x)| x + it.size.0)
        .max()
        .unwrap_or(0);

    let cross: Vec<i32> = left.iter().map(|&x| cs + x).collect();
    let rank: Vec<i32> = items
        .iter()
        .map(|it| match it.kind {
            ItemKind::Member(_) => rows[it.layer].0 + (ext[it.layer] - it.size.1) / 2,
            _ => rows[it.layer].0,
        })
        .collect();
    let mut ports = BTreeMap::new();
    let mut chain_of = BTreeMap::new();
    let mut done = Vec::with_capacity(chains.len());
    for (ci, (e, ch)) in chains.into_iter().enumerate() {
        for &it in &ch {
            if items[it].kind == ItemKind::Port {
                ports.insert(e, cross[it]);
            }
        }
        let (at, spread) = ch
            .iter()
            .map(|&it| {
                let (off, s) = attach(it, e);
                (cross[it] + off, s)
            })
            .unzip();
        chain_of.insert(e, ci);
        done.push(Chain {
            edge: e,
            items: ch,
            at,
            spread,
        });
    }
    Boxed {
        items,
        cross,
        rank,
        rows,
        chains: done,
        chain_of,
        ports,
        member_item,
        label_gap,
        size: (cs + content + ce, rank_total),
    }
}
